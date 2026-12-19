//! Each durable host report has its own identity and indexed queue position.
//! Legacy snapshots are streamed once; normal arrivals are never hash-deduped.
use super::{HostEvent, Node};
use crate::records::{self, Source};
use fastctx_storage::{Priority, rusqlite::OptionalExtension};
use fastctx_types::layout::ConversationDir;
use std::{
    io::{self, BufRead},
    path::Path,
};

fn family(thread: &str) -> String {
    format!("host-reports/{}", crate::speech::fixed_id("thread", &[thread]))
}
fn scope(node: &Node, thread: &str) -> io::Result<ConversationDir> {
    let id = node
        .residents
        .resident_of_thread(thread)
        .ok_or_else(|| io::Error::other("the host thread has no conversation"))?;
    Ok(node.world.conversation(&id))
}
pub(crate) fn prepare(node: &Node, thread: &str) -> io::Result<(ConversationDir, String)> {
    let directory = scope(node, thread)?;
    let family = family(thread);
    let current = directory.books().join("host-reports.json");
    let legacy =
        node.world.path().join("codex-reports").join(format!("{}.json", crate::speech::fixed_id("thread", &[thread])));
    let (thread, log) = (thread.to_string(), node.log.clone());
    records::ensure_each(&directory, &family, move |push| {
        let first = if fastctx_platform::disk::exists(&legacy)? || crate::record_migration::files::was_seen(&legacy)? {
            0
        } else {
            1
        };
        for (index, path) in [legacy.clone(), current.clone()].into_iter().enumerate() {
            crate::record_migration::file(&path, push, |push| {
                if records::legacy::field::<String>(&path, "thread")?.as_deref() != Some(&thread) {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "legacy reports belong to another thread"));
                }
                let mut ordinal = 0u64;
                records::legacy::array::<Box<serde_json::value::RawValue>>(&path, Some("events"), &mut |event| {
                    records::legacy::raw::validate::<HostEvent>(&event)?;
                    ordinal += 1;
                    push(
                        Source::new(
                            format!("legacy-{index}-{ordinal:020}"),
                            path.clone(),
                            event.get().as_bytes().to_vec(),
                        )?
                        .content_key(index != first)?,
                    )
                })
            })?;
        }
        for (index, path) in [current.with_extension("jsonl"), legacy.with_extension("jsonl")].into_iter().enumerate() {
            crate::record_migration::file(&path, push, |push| {
                let mut reader = io::BufReader::new(fastctx_platform::disk::open(&path)?);
                let mut line = Vec::new();
                let mut ordinal = 0u64;
                loop {
                    line.clear();
                    if reader.read_until(b'\n', &mut line)? == 0 {
                        break;
                    }
                    let _event: HostEvent = match serde_json::from_slice(&line) {
                        Ok(event) => event,
                        Err(_) if line.last() != Some(&b'\n') => {
                            log.line(format_args!(
                                "an interrupted host report remains preserved at {}",
                                path.display()
                            ));
                            break;
                        }
                        Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
                    };
                    ordinal += 1;
                    push(
                        Source::new(format!("legacy-journal-{index}-{ordinal:020}"), path.clone(), line.clone())?
                            .content_key(true)?,
                    )?;
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    Ok((directory, family))
}
/// Appends an ordered, bounded prefix in one durable transaction. Retried
/// identities keep their original positions, including after an unknown commit.
pub(super) fn append(node: &Node, thread: &str, reports: Vec<(String, Vec<u8>)>) -> io::Result<Vec<u64>> {
    let (directory, family) = prepare(node, thread)?;
    let bytes = reports.iter().map(|(_, body)| body.len()).sum::<usize>() + reports.len().saturating_sub(1) * 128;
    records::write_at(&directory, Priority::Interactive, bytes, move |rows| append_in(rows, &family, reports))
}

fn append_in(
    rows: &records::Rows<'_>,
    family: &str,
    reports: Vec<(String, Vec<u8>)>,
) -> fastctx_storage::Result<Vec<u64>> {
    let mut positions = Vec::with_capacity(reports.len());
    for (key, body) in reports {
        if let Some(prior) = rows.get_raw(family, &key)? {
            if prior != body {
                return Err(fastctx_storage::Error::new("host report identity changed"));
            }
        } else {
            rows.put_raw(family, &key, &body)?;
        }
        positions.push(
            rows.connection()
                .prepare_cached(
                    "SELECT position FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3",
                )?
                .query_row((rows.conversation(), family, key), |row| row.get::<_, i64>(0))? as u64,
        );
    }
    Ok(positions)
}

pub(super) fn latest(node: &Node, thread: &str) -> io::Result<u64> {
    let (directory, family) = prepare(node, thread)?;
    records::read(&directory, |rows| {
        Ok(rows
            .connection()
            .query_row(
                "SELECT max(position) FROM conversation_records WHERE conversation=?1 AND family=?2",
                (rows.conversation(), family),
                |row| row.get::<_, Option<i64>>(0),
            )?
            .unwrap_or(0) as u64)
    })
}
pub(super) fn first(node: &Node, thread: &str) -> io::Result<Option<(u64, HostEvent)>> {
    let (directory, family) = prepare(node, thread)?;
    records::read(&directory, |rows| {
        let row=rows.connection().query_row("SELECT position,body FROM conversation_records INDEXED BY conversation_records_order WHERE conversation=?1 AND family=?2 ORDER BY position LIMIT 1",(rows.conversation(),family),|row|Ok((row.get::<_,i64>(0)?,row.get::<_,Vec<u8>>(1)?))).optional()?;
        row.map(|(position, body)| records::decode(&body).map(|event| (position as u64, event))).transpose()
    })
}
pub(crate) struct Receipt {
    family: String,
    position: u64,
}

impl Receipt {
    pub(super) fn new(thread: &str, position: u64) -> Self {
        Self { family: family(thread), position }
    }

    fn remove(self, rows: &records::Rows<'_>) -> fastctx_storage::Result<()> {
        rows.connection().execute(
            "DELETE FROM conversation_records WHERE conversation=?1 AND family=?2 AND position=?3",
            (rows.conversation(), self.family, self.position as i64),
        )?;
        Ok(())
    }

    /// Transfer the report from its inbox to history in one durable
    /// commit. If either write fails, the original remains replayable.
    pub(crate) fn record(
        self,
        directory: &ConversationDir,
        key: &str,
        event: &fastctx_types::session::SessionEvent,
    ) -> io::Result<bool> {
        crate::session_record::prepare(directory)?;
        let key = crate::speech::fixed_id("event", &[key]);
        let entry = crate::session_record::Prepared::new(key.as_str(), event)?;
        records::write_at(directory, Priority::Interactive, 128 + entry.bytes(), move |rows| {
            let added = entry.append(rows.connection(), rows.conversation())?;
            self.remove(rows)?;
            Ok(added)
        })
    }
}

pub(super) fn acknowledge(node: &Node, thread: &str, position: u64) -> io::Result<()> {
    let directory = scope(node, thread)?;
    let receipt = Receipt::new(thread, position);
    records::write_at(&directory, Priority::Interactive, 128, move |rows| receipt.remove(rows))
}

pub(crate) fn pending(directory: &ConversationDir) -> io::Result<bool> {
    records::read(directory, |rows| {
        Ok(rows.connection().query_row("SELECT 1 FROM conversation_records WHERE conversation=?1 AND family>='host-reports/' AND family<'host-reports0' LIMIT 1",[rows.conversation()],|row|row.get::<_,i64>(0)).optional()?.is_some())
    })
}
pub(super) fn discard_legacy(node: &Node) -> io::Result<()> {
    let root = node.world.path().join("codex-reports");
    for path in crate::retention::entries(&root)? {
        if !path.extension().is_some_and(|ext| ext == "json" || ext == "jsonl") {
            continue;
        }
        if claimed_legacy(node, &path) {
            continue;
        }
        crate::record_migration::archive::damaged(
            node.world.path(),
            "@node",
            "host-reports",
            &path,
            "no conversation owns these legacy reports; they were not imported",
        )?;
    }
    Ok(())
}
/// Whether a conversation owns the legacy reports at `path`. While some
/// conversation's records could not be read, any may be its, and all are
/// left where they are.
pub(crate) fn claimed_legacy(node: &Node, path: &Path) -> bool {
    !node.residents.all_read()
        || node.residents.everyone().filter_map(|resident| resident.about.session).any(|thread| {
            path.file_stem().and_then(|s| s.to_str()) == Some(crate::speech::fixed_id("thread", &[&thread]).as_str())
        })
}

pub(super) fn pending_thread(node: &Node, thread: &str) -> io::Result<bool> {
    first(node, thread).map(|row| row.is_some())
}
pub(super) fn delete(directory: &ConversationDir, thread: &str) -> io::Result<()> {
    let family = family(thread);
    loop {
        let family = family.clone();
        let count = records::write_at(directory, Priority::Background, 4096, move |rows| {
            Ok(rows.connection().execute("DELETE FROM conversation_records WHERE conversation=?1 AND position IN (SELECT position FROM conversation_records WHERE conversation=?1 AND family=?2 LIMIT 64)",(rows.conversation(),family))?)
        })?;
        if count == 0 {
            return Ok(());
        }
    }
}
