//! Bounded, indexed records shared by conversation-local state machines.
//! Families choose their own retention; deleting a conversation deletes every
//! family. Readers page by key, and a writer can change several families atomically.

#[cfg(feature = "storage-drill")]
pub(crate) mod drill;
mod item_legacy;
pub(crate) mod items;
pub(crate) mod legacy;
pub(crate) mod maps;
pub(crate) mod metadata;
mod metadata_legacy;
mod migration;
pub(crate) mod positions;
pub(crate) use migration::proofs::SCHEMA as MIGRATION_PROOF_SCHEMA;
pub(crate) use migration::{Source, ensure_each, ensure_file, ensure_step};

use fastctx_storage::{
    Database, Error, Priority, Result,
    rusqlite::{Connection, OptionalExtension, params},
};
use fastctx_types::layout::ConversationDir;
use serde::{Serialize, de::DeserializeOwned};
use std::io;

/// The records a conversation's families keep. Every row is its
/// conversation's and goes with it (`conversation_store::purge`); a family
/// removes what it is done with itself (a report applied, a control
/// answered, a job's metadata let go), a row past its `expires` goes
/// (`obligations::collect`), and a conversation's dirty mark, positions,
/// versions and imports are a row for it, or for each of its families.
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS context_projection_dirty(conversation TEXT PRIMARY KEY) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS conversation_records (
    position INTEGER NOT NULL,
    conversation TEXT NOT NULL, family TEXT NOT NULL, identity TEXT NOT NULL,
    body BLOB NOT NULL, modified TEXT NOT NULL, expires INTEGER, arrival BLOB, category TEXT,
    PRIMARY KEY(conversation,position), UNIQUE(conversation,family,identity)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS conversation_record_positions (
    conversation TEXT NOT NULL, stream TEXT NOT NULL, position INTEGER NOT NULL,
    PRIMARY KEY(conversation,stream)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS conversation_records_queue ON conversation_records(conversation,family,category,arrival,identity);
CREATE INDEX IF NOT EXISTS conversation_records_category ON conversation_records(conversation,family,category,identity);
CREATE INDEX IF NOT EXISTS conversation_records_order ON conversation_records(conversation,family,position);
CREATE INDEX IF NOT EXISTS conversation_records_arrival ON conversation_records(conversation,family,arrival,identity);
CREATE INDEX IF NOT EXISTS conversation_records_action ON conversation_records(conversation,json_extract(body,'$.hand'),json_extract(body,'$.result'),position) WHERE family='actions';
CREATE INDEX IF NOT EXISTS conversation_records_message ON conversation_records(conversation,json_extract(body,'$.kind'),json_extract(body,'$.turn')) WHERE family='messages';
CREATE UNIQUE INDEX IF NOT EXISTS conversation_timer_id ON conversation_records(identity) WHERE family='timers';
CREATE INDEX IF NOT EXISTS conversation_timers_due ON conversation_records(arrival,identity) WHERE family='timers';
CREATE INDEX IF NOT EXISTS conversation_timers_owner ON conversation_records(category,identity) WHERE family='timers';
CREATE INDEX IF NOT EXISTS conversation_output_due ON conversation_records(arrival,identity) WHERE family='collect-output';
CREATE UNIQUE INDEX IF NOT EXISTS conversation_control_request_id ON conversation_records(identity) WHERE family='control-requests';
CREATE INDEX IF NOT EXISTS conversation_records_expiry ON conversation_records(expires) WHERE expires IS NOT NULL;
CREATE TABLE IF NOT EXISTS conversation_record_links (
    conversation TEXT NOT NULL,family TEXT NOT NULL,member TEXT NOT NULL,identity TEXT NOT NULL,
    PRIMARY KEY(conversation,family,member,identity)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS conversation_record_versions (
    conversation TEXT NOT NULL, family TEXT NOT NULL, version INTEGER NOT NULL,
    PRIMARY KEY(conversation,family)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS conversation_record_imports (
    conversation TEXT NOT NULL, family TEXT NOT NULL,
    PRIMARY KEY(conversation,family)
) WITHOUT ROWID;
";

pub(crate) struct Rows<'a> {
    connection: &'a Connection,
    conversation: &'a str,
}

/// Where a reading in the order rows came goes on from: the arrival and the
/// identity of the last row read.
#[derive(Clone)]
pub(crate) struct Arrival {
    at: Option<Vec<u8>>,
    identity: String,
}

pub(crate) fn locate(directory: &ConversationDir) -> io::Result<(Database, String)> {
    crate::record_database::get(directory)
}

#[track_caller]
pub(crate) fn read<T>(directory: &ConversationDir, action: impl FnOnce(&Rows<'_>) -> Result<T>) -> io::Result<T> {
    read_using(directory, false, action)
}

#[track_caller]
pub(crate) fn read_background<T>(
    directory: &ConversationDir,
    action: impl FnOnce(&Rows<'_>) -> Result<T>,
) -> io::Result<T> {
    read_using(directory, true, action)
}

#[track_caller]
fn read_using<T>(
    directory: &ConversationDir,
    background: bool,
    action: impl FnOnce(&Rows<'_>) -> Result<T>,
) -> io::Result<T> {
    let (database, conversation) = locate(directory)?;
    let read = |connection: &Connection| {
        let transaction = connection.unchecked_transaction()?;
        let value = action(&Rows { connection: &transaction, conversation: &conversation })?;
        transaction.commit()?;
        Ok(value)
    };
    if background { database.read_background_now(read) } else { database.read_now(read) }.map_err(io::Error::other)
}

#[track_caller]
pub(crate) fn write_at<T: Send + 'static>(
    directory: &ConversationDir,
    priority: Priority,
    bytes: usize,
    action: impl FnOnce(&Rows<'_>) -> Result<T> + Send + 'static,
) -> io::Result<T> {
    write_then_at(directory, priority, bytes, action, |_| {})
}

#[track_caller]
pub(crate) fn write_then_at<T: Send + 'static>(
    directory: &ConversationDir,
    priority: Priority,
    bytes: usize,
    action: impl FnOnce(&Rows<'_>) -> Result<T> + Send + 'static,
    committed: impl FnOnce(&T) + Send + 'static,
) -> io::Result<T> {
    let (database, conversation) = locate(directory)?;
    if let Some(error) = database.fault() {
        return Err(io::Error::other(error.clone()));
    }

    database
        .write_now_then_at(
            priority,
            bytes,
            move |connection| action(&Rows { connection, conversation: &conversation }),
            committed,
        )
        .map_err(io::Error::other)
}

/// Commits as `write_at` does without waiting for the disk, as what the
/// interactive path writes does (`system-architecture`, 11-11): seen at once
/// and kept when the process stops, but a machine that loses its power may
/// lose it with the last moments' other relaxed commits. The database's next
/// durable commit, or `settle`, takes it to the disk with every relaxed
/// commit before it; whoever is about to do what only these records would
/// undo, such as handing words to a host or letting go of a host's report,
/// settles first.
#[track_caller]
pub(crate) fn write_relaxed_at<T: Send + 'static>(
    directory: &ConversationDir,
    priority: Priority,
    bytes: usize,
    action: impl FnOnce(&Rows<'_>) -> Result<T> + Send + 'static,
) -> io::Result<T> {
    let (database, conversation) = locate(directory)?;
    if let Some(error) = database.fault() {
        return Err(io::Error::other(error.clone()));
    }
    database
        .write_relaxed_now_at(priority, bytes, move |connection| {
            action(&Rows { connection, conversation: &conversation })
        })
        .map_err(io::Error::other)
}

/// Takes every relaxed commit of the conversation's database to the disk
/// (`write_relaxed_at`); at once when none waits for it.
#[track_caller]
pub(crate) fn settle(directory: &ConversationDir) -> io::Result<()> {
    let (database, _) = locate(directory)?;
    database.settle_now(Priority::Interactive).map_err(io::Error::other)
}

impl<'a> Rows<'a> {
    /// Uses the caller's already-open transaction without nesting another read or write.
    pub(crate) fn in_transaction(connection: &'a Connection, conversation: &'a str) -> Self {
        Self { connection, conversation }
    }

    pub(crate) fn scoped<'b>(&'b self, conversation: &'b str) -> Rows<'b> {
        Rows { connection: self.connection, conversation }
    }
}

/// A page of a family's rows in the order written, by the family's own order
/// (`INDEXED BY`): left to choose, the rows of the conversation were gone
/// through in the order written, every family's, for those of this one — a
/// family with few rows or none, the controls that wait or the words not yet
/// certain, cost the whole conversation at each asking.
pub(crate) const PAGE: &str = "SELECT position,body FROM conversation_records INDEXED BY conversation_records_order \
    WHERE conversation=?1 AND family=?2 AND position>?3 ORDER BY position LIMIT ?4";

impl Rows<'_> {
    pub(crate) fn connection(&self) -> &Connection {
        self.connection
    }
    pub(crate) fn conversation(&self) -> &str {
        self.conversation
    }

    /// How many rows `family` has, counted no further than `upto`.
    pub(crate) fn count_upto(&self, family: &str, upto: usize) -> Result<usize> {
        let upto = i64::try_from(upto).unwrap_or(i64::MAX);
        let count: i64 = self.connection.query_row(
            "SELECT COUNT(*) FROM (SELECT 1 FROM conversation_records WHERE conversation=?1 AND family=?2 LIMIT ?3)",
            (self.conversation, family, upto),
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    pub(crate) fn exists(&self, family: &str, key: &str) -> Result<bool> {
        Ok(self
            .connection
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3)",
            )?
            .query_row((self.conversation, family, key), |row| row.get(0))?)
    }

    pub(crate) fn get_raw(&self, family: &str, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .connection
            .query_row(
                "SELECT body FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3",
                (self.conversation, family, key),
                |row| row.get(0),
            )
            .optional()?)
    }
    /// Replacements keep their position; only a new identity advances the cursor.
    fn position(&self, family: &str, key: &str) -> Result<i64> {
        let existing = self
            .connection
            .prepare_cached(
                "SELECT position FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3",
            )?
            .query_row((self.conversation, family, key), |row| row.get(0))
            .optional()?;
        match existing {
            Some(position) => Ok(position),
            None => positions::next(self.connection, self.conversation, "records"),
        }
    }

    pub(crate) fn put_raw(&self, family: &str, key: &str, body: &[u8]) -> Result<()> {
        let category = std::path::Path::new(key).extension().and_then(|extension| extension.to_str()).unwrap_or("");
        let position = self.position(family, key)?;
        let changed=self.connection.execute("INSERT INTO conversation_records(conversation,family,identity,body,modified,category,position) VALUES(?1,?2,?3,?4,?5,?6,?7)
            ON CONFLICT(conversation,family,identity) DO UPDATE SET body=excluded.body,modified=excluded.modified,category=excluded.category WHERE conversation_records.body!=excluded.body",(self.conversation,family,key,body,jiff::Timestamp::now().to_string(),category,position))?;
        if changed != 0 {
            self.changed(family)?;
        }
        Ok(())
    }

    pub(crate) fn put_raw_ordered(&self, family: &str, key: &str, body: &[u8], order: &[u8]) -> Result<()> {
        self.put_raw(family, key, body)?;
        self.connection.execute("UPDATE conversation_records SET arrival=?4 WHERE conversation=?1 AND family=?2 AND identity=?3 AND arrival IS NOT ?4",(self.conversation,family,key,order))?;
        Ok(())
    }

    pub(crate) fn expire(&self, family: &str, key: &str, at: jiff::Timestamp) -> Result<()> {
        self.connection.execute(
            "UPDATE conversation_records SET expires=?4 WHERE conversation=?1 AND family=?2 AND identity=?3",
            (self.conversation, family, key, at.as_millisecond()),
        )?;
        Ok(())
    }

    pub(crate) fn get<T: DeserializeOwned>(&self, family: &str, key: &str) -> Result<Option<T>> {
        let body: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT body FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3",
                (self.conversation, family, key),
                |row| row.get(0),
            )
            .optional()?;
        body.as_deref().map(decode).transpose()
    }

    pub(crate) fn put<T: Serialize>(&self, family: &str, key: &str, value: &T) -> Result<()> {
        self.put_until(family, key, value, None)
    }

    pub(crate) fn put_until<T: Serialize>(
        &self,
        family: &str,
        key: &str,
        value: &T,
        expires: Option<jiff::Timestamp>,
    ) -> Result<()> {
        let bytes = encode(value)?;
        let position = self.position(family, key)?;
        let changed=self.connection.execute("INSERT INTO conversation_records(conversation,family,identity,body,modified,expires,position) VALUES(?1,?2,?3,?4,?5,?6,?7)
            ON CONFLICT(conversation,family,identity) DO UPDATE SET body=excluded.body,modified=excluded.modified,expires=excluded.expires
            WHERE conversation_records.body!=excluded.body OR conversation_records.expires IS NOT excluded.expires",
            params![self.conversation,family,key,bytes,jiff::Timestamp::now().to_string(),expires.map(|at|at.as_millisecond()),position])?;
        if changed != 0 {
            self.changed(family)?;
        }
        Ok(())
    }

    pub(crate) fn put_ordered<T: Serialize>(
        &self,
        family: &str,
        key: &str,
        value: &T,
        at: jiff::Timestamp,
    ) -> Result<()> {
        self.put(family, key, value)?;
        let order = (at.as_nanosecond() ^ i128::MIN).to_be_bytes();
        self.connection.execute("UPDATE conversation_records SET arrival=?4 WHERE conversation=?1 AND family=?2 AND identity=?3 AND arrival IS NOT ?4",(self.conversation,family,key,order.as_slice()))?;
        Ok(())
    }

    pub(crate) fn delete(&self, family: &str, key: &str) -> Result<bool> {
        let changed = self.connection.execute(
            "DELETE FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3",
            (self.conversation, family, key),
        )? != 0;
        if changed {
            self.changed(family)?;
        }
        Ok(changed)
    }

    pub(crate) fn page<T: DeserializeOwned>(&self, family: &str, after: u64, limit: usize) -> Result<Vec<(u64, T)>> {
        let after = i64::try_from(after).map_err(|_| Error::new("record cursor exhausted"))?;
        let mut query = self.connection.prepare_cached(PAGE)?;
        let rows = query.query_map((self.conversation, family, after, limit.clamp(1, 128) as i64), |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
        })?;
        let mut result = Vec::new();
        let mut bytes = 0usize;
        for row in rows {
            let (key, body) = row?;
            if !result.is_empty() && bytes + body.len() > 2 * 1024 * 1024 {
                break;
            }
            bytes += body.len();
            result.push((key as u64, decode(&body)?));
        }
        Ok(result)
    }

    pub(crate) fn modified(&self, family: &str, key: &str) -> Result<Option<jiff::Timestamp>> {
        let value: Option<String> = self
            .connection
            .query_row(
                "SELECT modified FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3",
                (self.conversation, family, key),
                |row| row.get(0),
            )
            .optional()?;
        value.map(|value| value.parse().map_err(|error: jiff::Error| Error::new(error.to_string()))).transpose()
    }

    pub(crate) fn all<T: DeserializeOwned>(&self, family: &str) -> Result<Vec<T>> {
        let mut result = Vec::new();
        let mut after = 0;
        loop {
            let page = self.page(family, after, 128)?;
            let Some(last) = page.last() else { break };
            after = last.0;
            result.extend(page.into_iter().map(|(_, value)| value));
        }
        Ok(result)
    }

    /// The rows of `family` with no row of the same identity in `receipt` or
    /// `other`, in the order they came after `after`: a page of at most 128
    /// rows or 2 MiB, and where the next one goes on from.
    pub(crate) fn unsettled_page<T: DeserializeOwned>(
        &self,
        family: &str,
        receipt: &str,
        other: &str,
        after: Option<&Arrival>,
    ) -> Result<(Vec<T>, Option<Arrival>)> {
        const ROWS: &str =
            "SELECT r.arrival,r.identity,r.body FROM conversation_records r WHERE r.conversation=?1 AND r.family=?2";
        const UNSETTLED: &str = " AND NOT EXISTS(SELECT 1 FROM conversation_records d WHERE d.conversation=r.conversation AND d.family=?3 AND d.identity=r.identity)
            AND NOT EXISTS(SELECT 1 FROM conversation_records d WHERE d.conversation=r.conversation AND d.family=?4 AND d.identity=r.identity)
            ORDER BY r.arrival,r.identity LIMIT 128";
        let read = |row: &fastctx_storage::rusqlite::Row<'_>| {
            Ok((row.get::<_, Option<Vec<u8>>>(0)?, row.get::<_, String>(1)?, row.get::<_, Vec<u8>>(2)?))
        };
        // Each page seeks to where the last one ended: a row value is a
        // range of the arrival index, where an OR of conditions would walk
        // every row before it again. Rows without an arrival come first.
        let mut query;
        let rows = match after {
            None => {
                query = self.connection.prepare_cached(&format!("{ROWS}{UNSETTLED}"))?;
                query.query_map((self.conversation, family, receipt, other), read)?
            }
            Some(Arrival { at: Some(at), identity }) => {
                query =
                    self.connection.prepare_cached(&format!("{ROWS} AND (r.arrival,r.identity)>(?5,?6){UNSETTLED}"))?;
                query.query_map((self.conversation, family, receipt, other, at, identity), read)?
            }
            Some(Arrival { at: None, identity }) => {
                query = self
                    .connection
                    .prepare_cached(&format!("{ROWS} AND (r.arrival IS NOT NULL OR r.identity>?5){UNSETTLED}"))?;
                query.query_map((self.conversation, family, receipt, other, identity), read)?
            }
        };
        let (mut page, mut next, mut bytes) = (Vec::new(), None, 0usize);
        for row in rows {
            let (at, identity, body) = row?;
            if !page.is_empty() && bytes + body.len() > 2 * 1024 * 1024 {
                break;
            }
            bytes += body.len();
            page.push(decode(&body)?);
            next = Some(Arrival { at, identity });
        }
        Ok((page, next))
    }
    pub(crate) fn recent(&self, family: &str, since: jiff::Timestamp, through: jiff::Timestamp) -> Result<bool> {
        Ok(self.connection.query_row("SELECT 1 FROM conversation_records WHERE conversation=?1 AND family=?2 AND julianday(modified)>julianday(?3) AND julianday(modified)<=julianday(?4) LIMIT 1",(self.conversation,family,since.to_string(),through.to_string()),|row|row.get::<_,i32>(0)).optional()?.is_some())
    }

    pub(crate) fn key_page<T: DeserializeOwned>(
        &self,
        family: &str,
        after: &str,
        limit: usize,
    ) -> Result<Vec<(String, T)>> {
        let mut query=self.connection.prepare_cached("SELECT identity,body FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity>?3 ORDER BY identity LIMIT ?4")?;
        let mapped = query.query_map((self.conversation, family, after, limit.clamp(1, 128) as i64), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })?;
        let mut result = Vec::new();
        let mut bytes = 0;
        for row in mapped {
            let (key, body) = row?;
            if !result.is_empty() && bytes + body.len() > 2 * 1024 * 1024 {
                break;
            }
            bytes += body.len();
            result.push((key, decode(&body)?));
        }
        Ok(result)
    }

    pub(crate) fn event(&self, key: &str, event: &fastctx_types::session::SessionEvent) -> Result<bool> {
        let key = crate::speech::fixed_id("event", &[key]);
        crate::session_record::append_in(self.connection, self.conversation, key.as_str(), event)
    }

    pub(crate) fn changed(&self, family: &str) -> Result<()> {
        self.connection.execute(
            "INSERT INTO conversation_record_versions(conversation,family,version) VALUES(?1,?2,1)
            ON CONFLICT(conversation,family) DO UPDATE SET version=version+1",
            (self.conversation, family),
        )?;
        Ok(())
    }
}

pub(crate) fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|error| Error::new(error.to_string()))
}
pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes)
        .map_err(|error| Error::with_kind(fastctx_storage::ErrorKind::Corrupt, error.to_string()))
}
