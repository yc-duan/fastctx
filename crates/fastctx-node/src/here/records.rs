//! Remote running jobs and unconfirmed whole answers share an 8 MiB / 16,384-row
//! budget per conversation, with 64 KiB per row. Pending routes cannot be folded
//! or expired; confirmation deletes them. Legacy excess may drain but cannot grow.
//! Command text here is a 4 KiB display summary; its full script stays at its executor.
use super::Elsewhere;
use crate::records::{self, Source};
use fastctx_storage::{Error, Priority, rusqlite::OptionalExtension};
use fastctx_types::layout::ConversationDir;
use serde::{Deserialize, Serialize};
use std::io::{self, Read};

pub(super) const RUNNING: &str = "remote-running";
pub(super) const DISPATCHED: &str = "remote-whole-answers";
const COUNTS: &str = "remote-route-budget";
const ROWS: u64 = 16_384;
const BYTES: u64 = 8 * 1024 * 1024;
const ROW_BYTES: usize = 64 * 1024;
const SOURCE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default, Serialize, Deserialize)]
struct Budget {
    rows: u64,
    bytes: u64,
}

pub(super) fn summarize(command: &str) -> String {
    if command.len() <= 4096 {
        return command.to_string();
    }
    fastctx_platform::readings::counter("node.remote_routes.summaries_clipped").add(1);
    let mut end = 3900;
    while !command.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} … (full command remains on the executor)", &command[..end])
}

pub(crate) fn prepare(directory: &ConversationDir) -> io::Result<()> {
    budget(directory).map(drop)
}

fn budget(directory: &ConversationDir) -> io::Result<Budget> {
    let folder = directory.elsewhere();
    records::ensure_each(directory, RUNNING, move |push| {
        let entries = match fastctx_platform::disk::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            crate::record_migration::file(&path, push, |push| {
                let mut bytes = Vec::new();
                fastctx_platform::disk::open(&path)?.take(SOURCE_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > SOURCE_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "legacy remote job exceeds 64 MiB; source preserved",
                    ));
                }
                let mut value: Elsewhere = serde_json::from_slice(&bytes)?;
                value.command = summarize(&value.command);
                let body = encode(&value)?;
                let key = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .ok_or_else(|| crate::record_migration::errors::invalid("remote job identity is not UTF-8"))?;
                if key != super::elsewhere_key(&value.machine.name, &value.job) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "remote job file identity differs from its body",
                    ));
                }
                push(Source::new(key.into(), path.clone(), body)?)
            })?;
        }
        Ok(())
    })?;
    if let Some(budget) = records::read(directory, |rows| rows.get(COUNTS, "current"))? {
        return Ok(budget);
    }
    let budget = records::read_background(directory, |rows| {
        let (count, bytes) = rows.connection().query_row(
            "SELECT count(*),coalesce(sum(length(body)),0) FROM conversation_records WHERE conversation=?1 AND family IN (?2,?3)",
            (rows.conversation(), RUNNING, DISPATCHED), |row| Ok((row.get::<_,i64>(0)?, row.get::<_,i64>(1)?))
        )?;
        Ok(Budget { rows: count as u64, bytes: bytes as u64 })
    })?;
    records::write_at(directory, Priority::Background, 64, move |rows| {
        if let Some(current) = rows.get(COUNTS, "current")? {
            return Ok(current);
        }
        rows.put(COUNTS, "current", &budget)?;
        Ok(budget)
    })
}

fn full() -> io::Error {
    fastctx_platform::readings::counter("node.remote_routes.at_capacity").add(1);
    io::Error::new(
        io::ErrorKind::StorageFull,
        "this conversation's remote completion records are full; pending confirmations must finish first",
    )
}

pub(super) fn available(directory: &ConversationDir) -> io::Result<()> {
    let budget = budget(directory)?;
    if budget.rows >= ROWS || budget.bytes >= BYTES { Err(full()) } else { Ok(()) }
}

fn encode(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > ROW_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "remote completion record exceeds 64 KiB"));
    }
    Ok(bytes)
}

pub(super) fn put(
    directory: &ConversationDir,
    family: &'static str,
    key: String,
    value: &impl Serialize,
    receipt: Option<crate::run_receipts::Pair>,
) -> io::Result<()> {
    let body = encode(value)?;
    prepare(directory)?;
    let bytes = body.len() + key.len() + 128 + receipt.as_ref().map_or(0, |r| r.bytes);
    records::write_at(directory, Priority::Interactive, bytes, move |rows| {
        if let Some(receipt) = receipt {
            receipt.install(rows)?;
        }
        let old: Option<i64> = rows
            .connection()
            .query_row(
                "SELECT length(body) FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3",
                (rows.conversation(), family, &key),
                |row| row.get(0),
            )
            .optional()?;
        let prior = rows.get::<Budget>(COUNTS, "current")?.unwrap_or_default();
        let next = Budget {
            rows: prior
                .rows
                .checked_add(u64::from(old.is_none()))
                .ok_or_else(|| Error::new("remote route count exhausted"))?,
            bytes: prior
                .bytes
                .saturating_sub(old.unwrap_or(0) as u64)
                .checked_add(body.len() as u64)
                .ok_or_else(|| Error::new("remote route bytes exhausted"))?,
        };
        // The other machine already holds the job, so its route is kept even past
        // the budget; admission (`available`) refuses new dispatches meanwhile.
        if (next.rows > ROWS && next.rows > prior.rows) || (next.bytes > BYTES && next.bytes > prior.bytes) {
            fastctx_platform::readings::counter("node.remote_routes.over_budget").add(1);
        }
        rows.put_raw(family, &key, &body)?;
        rows.delete("remote-route-retries", &key)?;
        rows.put(COUNTS, "current", &next)
    })
}

pub(super) fn delete(directory: &ConversationDir, family: &'static str, key: &str) -> io::Result<bool> {
    prepare(directory)?;
    let key = key.to_owned();
    records::write_at(directory, Priority::Interactive, 128 + key.len(), move |rows| {
        delete_in(rows, family, &key, None)
    })
}

/// Check the stored destination again inside the transaction which enqueues
/// that completion. A duplicate may already have retired its route.
pub(crate) fn retire_dispatch(
    rows: &records::Rows<'_>,
    key: &str,
    machine: &fastctx_types::MachineName,
    delivery: &fastctx_types::run::JobDelivery,
    hub: &Option<fastctx_types::HubName>,
) -> fastctx_storage::Result<bool> {
    let Some(stored) = rows.get::<super::Dispatch>(DISPATCHED, key)? else { return Ok(false) };
    if stored.machine != *machine
        || stored.job != delivery.job
        || stored.output != delivery.output
        || &stored.to.hub != hub
    {
        return Err(Error::new("the completion route changed before confirmation"));
    }
    delete_in(rows, DISPATCHED, key, None)
}

/// A stale retirement sweep cannot consume a completion already claimed
/// by its receipt or a different job that reused its key.
pub(crate) fn retire(rows: &records::Rows<'_>, key: &str, expected: &[u8]) -> fastctx_storage::Result<bool> {
    delete_in(rows, RUNNING, key, Some(expected))
}

fn delete_in(
    rows: &records::Rows<'_>,
    family: &str,
    key: &str,
    expected: Option<&[u8]>,
) -> fastctx_storage::Result<bool> {
    let bytes: Option<i64> = rows.connection().query_row("SELECT length(body) FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3 AND (?4 IS NULL OR body=?4)", (rows.conversation(), family, key, expected), |row| row.get(0)).optional()?;
    let Some(bytes) = bytes else { return Ok(false) };
    // The budget only admits new routes; a count behind its rows, as one
    // taken while an import was still adding them, never holds back a removal.
    let mut budget = rows.get::<Budget>(COUNTS, "current")?.unwrap_or_default();
    budget.rows = budget.rows.saturating_sub(1);
    budget.bytes = budget.bytes.saturating_sub(bytes as u64);
    rows.delete(family, key)?;
    rows.delete("remote-route-retries", key)?;
    rows.put(COUNTS, "current", &budget)?;
    Ok(true)
}

/// Admission keeps the routes near their budget; the few past it, kept for jobs
/// the other machine already held, are still listed.
pub(super) fn running(directory: &ConversationDir) -> io::Result<Vec<Elsewhere>> {
    prepare(directory)?;
    records::read(directory, |rows| rows.all(RUNNING))
}

pub(super) fn has_pending(directory: &ConversationDir) -> io::Result<bool> {
    prepare(directory)?;
    records::read(directory, |rows| {
        Ok(rows.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM conversation_records WHERE conversation=?1 AND family IN (?2,?3))",
            (rows.conversation(), RUNNING, DISPATCHED),
            |row| row.get(0),
        )?)
    })
}

pub(super) fn page(directory: &ConversationDir, after: &str) -> io::Result<Vec<(String, Elsewhere)>> {
    prepare(directory)?;
    records::read_background(directory, |rows| rows.key_page(RUNNING, after, 128))
}

pub(super) fn dispatches(directory: &ConversationDir, prefix: &str) -> io::Result<Vec<(String, super::Dispatch)>> {
    prepare(directory)?;
    let end = format!("{prefix}~");
    records::read(directory, |rows| {
        let mut query = rows.connection().prepare_cached("SELECT identity,body FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity>=?3 AND identity<?4 ORDER BY identity LIMIT 2")?;
        query
            .query_map((rows.conversation(), DISPATCHED, prefix, &end), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
            })?
            .map(|row| {
                let (key, body) = row?;
                Ok((key, records::decode(&body)?))
            })
            .collect()
    })
}

pub(super) fn dispatched_job(
    directory: &ConversationDir,
    job: &fastctx_types::JobId,
) -> io::Result<Vec<super::Dispatch>> {
    prepare(directory)?;
    records::read(directory, |rows| {
        let mut query = rows.connection().prepare_cached("SELECT body FROM conversation_records WHERE conversation=?1 AND family=?2 AND json_extract(body,'$.job')=?3 LIMIT 2")?;
        query
            .query_map((rows.conversation(), DISPATCHED, job.as_str()), |row| row.get::<_, Vec<u8>>(0))?
            .map(|row| records::decode(&row?))
            .collect()
    })
}

pub(super) fn retry(directory: &ConversationDir, key: &str, reason: &str) -> io::Result<bool> {
    prepare(directory)?;
    let mut end = reason.len().min(3900);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    let reason =
        if end < reason.len() { format!("{} … (diagnostic shortened)", &reason[..end]) } else { reason.to_string() };
    let key = key.to_string();
    records::write_at(directory, Priority::Background, reason.len() + 64, move |rows| {
        if !rows.exists(RUNNING, &key)? {
            return Ok(false);
        }
        if rows.get::<String>("remote-route-retries", &key)?.as_ref() == Some(&reason) {
            return Ok(false);
        }
        rows.put("remote-route-retries", &key, &reason)?;
        Ok(true)
    })
}
