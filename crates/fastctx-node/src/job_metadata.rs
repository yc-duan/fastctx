//! Node-owned job metadata is scoped to the full job incarnation. Supervisor
//! records and byte streams remain files; a reused short job ID inherits nothing.
//! The count of a job's frames is kept by its record's path, one row for each
//! job, as long as its conversation is.

pub(crate) mod legacy;
pub(crate) mod owed;
mod registration;

use crate::records::{self, Rows, Source};
use fastctx_storage::{Priority, Result};
use fastctx_types::{layout::ConversationDir, run::JobRecord};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    io,
    path::{Path, PathBuf},
};

/// A conversation's owed jobs by their record's path: each owed marker
/// comes and goes with its entry in one transaction, so the jobs a
/// conversation waits on are found without opening every job's record.
const OWED: &str = "owed-jobs";
/// Set for a job directory, by its path, once the owed list was made from
/// the records there, as an earlier version kept markers without it.
const OWED_COMPLETE: &str = "owed-jobs-complete";

#[derive(Clone)]
pub(crate) struct Job {
    directory: ConversationDir,
    prefix: String,
    record: PathBuf,
    sequence_key: String,
}

pub(crate) fn incarnation(family: &str, key: &str, record: &JobRecord) -> io::Result<String> {
    let identity = serde_json::to_vec(&(family, key, record.started_at, &record.owner))?;
    Ok(format!("jobs/{:x}/", Sha256::digest(identity)))
}

fn sequence_key(family: &str, key: &str) -> io::Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(&(family, key))?)))
}

/// A guest's files expire after collection. Its sequence remains with the
/// conversation and identifies paths that still occur in archived answers.
pub(crate) fn previously_used(path: &Path) -> io::Result<bool> {
    let (directory, family, key, _) = crate::record_database::item(path)?;
    let id = sequence_key(&family, &key)?;
    records::read(&directory, |rows| rows.exists("job-sequences", &id))
}

impl Job {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        Self::of(path, &fastctx_hands::run::record::read(path)?)
    }
    pub(crate) fn of(path: &Path, record: &JobRecord) -> io::Result<Self> {
        let (directory, family, key, _) = crate::record_database::item(path)?;
        let sequence_key = sequence_key(&family, &key)?;
        let prefix = incarnation(&family, &key, record)?;
        Ok(Self { directory, prefix, record: path.to_path_buf(), sequence_key })
    }
    /// A wait's local suppression and its obligation to forward the receipt
    /// survive together, even if an earlier completion already left the outbox.
    pub(crate) fn record_wait(&self, receipt: &Path, notice: &fastctx_types::NoticeId) -> io::Result<()> {
        let (directory, source, key) = records::items::prepare(receipt)?;
        if directory.path() != self.directory.path() {
            return Err(io::Error::other("wait receipt and job belong to different conversations"));
        }
        self.scalar("wait-taken")?;
        self.scalar("owed")?;
        let (owed, listed) = (self.family("owed"), self.record.to_string_lossy().into_owned());
        let id = notice.to_string();
        fastctx_storage::waited(|| {
            self.change("wait-taken", listed.len() * 2 + id.len() + 256, move |rows, family| {
                rows.put_raw(family, "value", id.as_bytes())?;
                if !rows.exists(&owed, "value")? {
                    rows.put_raw(&owed, "value", b"")?;
                }
                rows.put(OWED, &listed, &listed)?;
                records::items::write_in(rows, &source, &key, b"")
            })
        })
    }
    /// Claim the pre-encoded sequence range only if another attempt has
    /// not consumed any of its numbers. A gap requires fresh allocation.
    pub(crate) fn advance(&self, rows: &Rows<'_>, after: u64, through: u64) -> Result<bool> {
        if rows.get::<u64>("job-sequences", &self.sequence_key)?.unwrap_or(0) > after {
            return Ok(false);
        }
        rows.put("job-sequences", &self.sequence_key, &through)?;
        Ok(true)
    }
    pub(crate) fn next_sequence(&self, minimum: u64) -> io::Result<u64> {
        let key = self.sequence_key.clone();
        records::write_at(&self.directory, Priority::Normal, 64, move |rows| {
            let prior = rows.get::<u64>("job-sequences", &key)?.unwrap_or(0).max(minimum);
            let next =
                prior.checked_add(1).ok_or_else(|| fastctx_storage::Error::new("job facts sequence exhausted"))?;
            rows.put("job-sequences", &key, &next)?;
            Ok(next)
        })
    }
    pub(crate) fn stage(&self, bytes: Vec<u8>) -> io::Result<crate::record_payloads::Staged> {
        let (database, scope) = records::locate(&self.directory)?;
        crate::record_payloads::stage(&database, &scope, bytes, Priority::Normal).map_err(io::Error::other)
    }
    pub(crate) fn family(&self, kind: &str) -> String {
        format!("{}{kind}", self.prefix)
    }
    pub(crate) fn prepare(
        &self,
        kind: &str,
        source: impl FnOnce(&mut dyn FnMut(Source) -> io::Result<()>) -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        records::ensure_each(&self.directory, &self.family(kind), source)
    }
    pub(crate) fn prepare_file(
        &self,
        kind: &str,
        path: PathBuf,
        source: impl FnMut(&Path, &mut dyn FnMut(Source) -> io::Result<()>) -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        records::ensure_file(&self.directory, &self.family(kind), path, source)
    }
    pub(crate) fn scalar(&self, kind: &str) -> io::Result<()> {
        let path = self.record.with_extension(kind);
        records::ensure_file(&self.directory, &self.family(kind), path, |path, push| {
            let bytes = fastctx_platform::disk::read(path)?;
            legacy::validate(path.extension().and_then(|kind| kind.to_str()).unwrap_or(""), &bytes)?;
            push(Source::new("value".into(), path.to_path_buf(), bytes)?)
        })
    }
    pub(crate) fn read<T>(&self, kind: &str, action: impl FnOnce(&Rows<'_>, &str) -> Result<T>) -> io::Result<T> {
        records::read(&self.directory, |rows| action(rows, &self.family(kind)))
    }
    pub(crate) fn change<T: Send + 'static>(
        &self,
        kind: &str,
        bytes: usize,
        action: impl FnOnce(&Rows<'_>, &str) -> Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let family = self.family(kind);
        records::write_at(&self.directory, Priority::Normal, bytes, move |rows| action(rows, &family))
    }
    pub(crate) fn get<T: DeserializeOwned>(&self, kind: &str) -> io::Result<Option<T>> {
        self.scalar(kind)?;
        self.read(kind, |rows, family| rows.get(family, "value"))
    }
    pub(crate) fn raw(&self, kind: &str) -> io::Result<Option<Vec<u8>>> {
        self.scalar(kind)?;
        self.read(kind, |rows, family| rows.get_raw(family, "value"))
    }
    pub(crate) fn put(&self, kind: &str, value: &impl Serialize) -> io::Result<()> {
        self.put_raw(kind, &serde_json::to_vec(value)?)
    }
    /// This job's entry in its conversation's owed list, when `kind` is
    /// the owed marker.
    fn listed(&self, kind: &str) -> Option<String> {
        (kind == "owed").then(|| self.record.to_string_lossy().into_owned())
    }
    pub(crate) fn put_raw(&self, kind: &str, bytes: &[u8]) -> io::Result<()> {
        self.scalar(kind)?;
        let bytes = bytes.to_vec();
        let listed = self.listed(kind);
        self.change(kind, bytes.len(), move |rows, family| {
            rows.put_raw(family, "value", &bytes)?;
            if let Some(path) = &listed {
                rows.put(OWED, path, path)?;
            }
            Ok(())
        })
    }
    pub(crate) fn create(&self, kind: &str, bytes: &[u8]) -> io::Result<bool> {
        self.scalar(kind)?;
        let bytes = bytes.to_vec();
        let listed = self.listed(kind);
        self.change(kind, bytes.len(), move |rows, family| {
            if rows.get_raw(family, "value")?.is_some() {
                return Ok(false);
            }
            rows.put_raw(family, "value", &bytes)?;
            if let Some(path) = &listed {
                rows.put(OWED, path, path)?;
            }
            Ok(true)
        })
    }
    pub(crate) fn delete(&self, kind: &str) -> io::Result<()> {
        self.scalar(kind)?;
        let listed = self.listed(kind);
        self.change(kind, 64, move |rows, family| {
            rows.delete(family, "value")?;
            if let Some(path) = &listed {
                rows.delete(OWED, path)?;
            }
            Ok(())
        })
    }
    pub(crate) fn page<T: DeserializeOwned>(&self, kind: &str, cursor: &mut u64) -> io::Result<Vec<T>> {
        let page = self.read(kind, |rows, family| rows.page(family, *cursor, 128))?;
        if let Some((last, _)) = page.last() {
            *cursor = *last;
        }
        Ok(page.into_iter().map(|(_, value)| value).collect())
    }
    pub(crate) fn all<T: DeserializeOwned>(&self, kind: &str) -> io::Result<Vec<T>> {
        let mut result = Vec::new();
        let mut cursor = 0;
        loop {
            let page = self.page(kind, &mut cursor)?;
            if page.is_empty() {
                break;
            }
            result.extend(page);
        }
        Ok(result)
    }
    pub(crate) fn version(&self, kind: &str) -> io::Result<u64> {
        use fastctx_storage::rusqlite::OptionalExtension;
        self.read(kind, |rows, family| {
            Ok(rows
                .connection()
                .query_row(
                    "SELECT version FROM conversation_record_versions WHERE conversation=?1 AND family=?2",
                    (rows.conversation(), family),
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .unwrap_or(0) as u64)
        })
    }
    /// Called while artifact deletion owns the job's collection claim, before
    /// deleting the supervisor record. Small transactions keep unrelated writers moving.
    pub(crate) fn delete_all(&self) -> io::Result<()> {
        crate::run_facts::delete_step_view(self)?;
        loop {
            let prefix = self.prefix.clone();
            let count = records::write_at(&self.directory, Priority::Background, 4096, move |rows| {
                let mut query = rows.connection().prepare_cached("SELECT family,identity FROM record_payload_roots WHERE conversation=?1 AND family>=?2 AND family<?3 LIMIT 16")?;
                let keys = query
                    .query_map((rows.conversation(), &prefix, format!("{prefix}\u{10ffff}")), |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                for (family, key) in &keys {
                    crate::record_payloads::link(rows.connection(), rows.conversation(), family, key, None)?;
                }
                Ok(keys.len())
            })?;
            if count == 0 {
                break;
            }
        }
        loop {
            let prefix = self.prefix.clone();
            let count = records::write_at(&self.directory, Priority::Background, 4096, move |rows| {
                Ok(rows.connection().execute("DELETE FROM conversation_records WHERE conversation=?1 AND position IN (SELECT position FROM conversation_records WHERE conversation=?1 AND family>=?2 AND family<?3 LIMIT 64)",(rows.conversation(),&prefix,format!("{prefix}\u{10ffff}")))?)
            })?;
            if count == 0 {
                break;
            }
        }
        let prefix = self.prefix.clone();
        let record = self.record.to_string_lossy().into_owned();
        records::write_at(&self.directory, Priority::Background, 256, move |rows| {
            rows.delete(OWED, &record)?;
            for table in ["conversation_record_imports", "conversation_record_versions"] {
                rows.connection().execute(
                    &format!("DELETE FROM {table} WHERE conversation=?1 AND family>=?2 AND family<?3"),
                    (rows.conversation(), &prefix, format!("{prefix}\u{10ffff}")),
                )?;
            }
            Ok(())
        })?;
        let (_, conversation) = records::locate(&self.directory)?;
        crate::record_migration::scheduler::forget(
            &crate::record_migration::world(&self.directory)?,
            &conversation,
            &self.prefix,
        );
        Ok(())
    }
}

/// The records the owed list names in the job directory `jobs`; none until
/// the list is complete for it. An entry may outlive its marker (one owed
/// while the list was being made, and paid meanwhile), so each is still
/// checked against its marker by the reader.
fn owed_listed(jobs: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    let (directory, ..) = crate::record_database::item(&jobs.join("listed.json"))?;
    let at = jobs.to_string_lossy().into_owned();
    records::read(&directory, |rows| {
        if !rows.exists(OWED_COMPLETE, &at)? {
            return Ok(None);
        }
        let paths: Vec<String> = rows.all(OWED)?;
        Ok(Some(paths.into_iter().map(PathBuf::from).filter(|path| path.parent() == Some(jobs)).collect()))
    })
}

/// Lists `owed`, the records with an owed marker found in the job
/// directory `jobs`, and marks the list complete for it.
fn complete_owed(jobs: &Path, owed: &[PathBuf]) -> io::Result<()> {
    let (directory, ..) = crate::record_database::item(&jobs.join("listed.json"))?;
    let at = jobs.to_string_lossy().into_owned();
    let owed: Vec<String> = owed.iter().map(|path| path.to_string_lossy().into_owned()).collect();
    let bytes = owed.iter().map(|path| path.len() * 2 + 64).sum::<usize>() + at.len() + 64;
    records::write_at(&directory, Priority::Normal, bytes, move |rows| {
        for path in &owed {
            rows.put(OWED, path, path)?;
        }
        rows.put_raw(OWED_COMPLETE, &at, b"1")
    })
}

pub(crate) fn get<T: DeserializeOwned>(marker: &Path) -> io::Result<Option<T>> {
    Job::open(&marker.with_extension("json"))?
        .get(marker.extension().and_then(|s| s.to_str()).ok_or_else(|| io::Error::other("job metadata kind missing"))?)
}
pub(crate) fn raw(marker: &Path) -> io::Result<Option<Vec<u8>>> {
    Job::open(&marker.with_extension("json"))?
        .raw(marker.extension().and_then(|s| s.to_str()).ok_or_else(|| io::Error::other("job metadata kind missing"))?)
}
pub(crate) fn exists(marker: &Path) -> io::Result<bool> {
    raw(marker).map(|bytes| bytes.is_some())
}
impl Job {
    /// Treat the earliest host delivery time as final. A duplicate may
    /// strengthen shown_whole but cannot shorten another job's retention.
    pub(crate) fn confirm_delivery(
        &self,
        mut receipt: fastctx_types::run::JobDelivery,
    ) -> io::Result<fastctx_types::run::JobDelivery> {
        self.scalar("owed")?;
        self.scalar("delivered")?;
        let owed = self.family("owed");
        let listed = self.record.to_string_lossy().into_owned();
        let bytes = fastctx_types::json_size(&receipt)? + listed.len() + 512;
        let (confirmed, committed) = fastctx_storage::waited(|| {
            self.change("delivered", bytes, move |rows, family| {
                let before = rows.connection().total_changes();
                if let Some(kept) = rows.get::<fastctx_types::run::JobDelivery>(family, "value")? {
                    receipt.at = kept.at;
                    receipt.shown_whole |= kept.shown_whole;
                }
                rows.put(family, "value", &receipt)?;
                rows.delete(&owed, "value")?;
                rows.delete(OWED, &listed)?;
                Ok((receipt, rows.connection().total_changes() != before))
            })
        })?;
        // A no-op cannot carry earlier relaxed writes to disk. In
        // particular, a child's confirmation may still need its barrier.
        if !committed {
            records::settle(&self.directory)?;
        }
        Ok(confirmed)
    }
}

pub(crate) fn put(marker: &Path, value: &impl Serialize) -> io::Result<()> {
    put_raw(marker, &serde_json::to_vec(value)?)
}
pub(crate) fn put_raw(marker: &Path, bytes: &[u8]) -> io::Result<()> {
    Job::open(&marker.with_extension("json"))?.put_raw(
        marker.extension().and_then(|s| s.to_str()).ok_or_else(|| io::Error::other("job metadata kind missing"))?,
        bytes,
    )
}
pub(crate) fn delete(marker: &Path) -> io::Result<()> {
    Job::open(&marker.with_extension("json"))?.delete(
        marker.extension().and_then(|s| s.to_str()).ok_or_else(|| io::Error::other("job metadata kind missing"))?,
    )
}

pub(crate) fn read(marker: &Path) -> io::Result<Vec<u8>> {
    raw(marker)?.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "job metadata is absent"))
}
pub(crate) fn text(marker: &Path) -> io::Result<String> {
    String::from_utf8(read(marker)?).map_err(io::Error::other)
}
pub(crate) fn create(marker: &Path, bytes: &[u8]) -> io::Result<()> {
    let kind =
        marker.extension().and_then(|s| s.to_str()).ok_or_else(|| io::Error::other("job metadata kind missing"))?;
    if Job::open(&marker.with_extension("json"))?.create(kind, bytes)? {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "job metadata already exists"))
    }
}
