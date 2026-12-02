//! The classifier's events and how far each record file of a watched login
//! was read, as the pauses' ledger keeps them. Beside each event the ledger
//! keeps the event each trace record is of, by the record's own id, and the
//! event each host turn is of; and the names of the events not done yet,
//! apart, so a node that starts reads back only those.

use crate::records;
use fastctx_storage::Priority;
use fastctx_types::ResidentId;
use fastctx_types::layout::WorldDir;
use fastctx_types::logins::LoginId;
use fastctx_types::risk::Subject;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

const MARKS: &str = "risk-marks";
const EVENTS: &str = "risk-events";
/// The event each trace record is of, by the record's own id, and the event
/// each host turn is of (`turn_key`).
const EVIDENCE: &str = "risk-evidence";
/// The events not done yet, by name.
const OPEN: &str = "risk-open";
/// The most one write of the ledger is asked to hold.
const WRITE_BYTES: usize = 4 << 20;
/// The most marks one write keeps.
const MARKS_AT_ONCE: usize = 4096;
/// The most record ids an event keeps of its own; every one is indexed.
const EVIDENCE_KEPT: usize = 256;
/// The most trace records of one event indexed to it: one past them, as a
/// run without end would make, is counted alone.
const INDEXED_AT_MOST: u32 = 65_536;

/// How far a record file of a login was read.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Mark {
    pub(crate) login: LoginId,
    /// The file, by its path under the login's directory; empty for the
    /// login's own mark, which says since when it is watched.
    pub(crate) rel: String,
    /// Where the next read begins: past the last whole line read.
    pub(crate) at: u64,
    /// The digest of the file's first `prefix_len` bytes as read: a file
    /// that reads otherwise there is another one of its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) prefix: Option<String>,
    #[serde(default)]
    pub(crate) prefix_len: u64,
    /// The event a run of traces open at `at` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) open: Option<String>,
    /// Lines that could not be read.
    #[serde(default)]
    pub(crate) skipped: u32,
    /// Of the login's own mark: when it was first watched. A trace written
    /// before, and a turn that ended before, are history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) since: Option<jiff::Timestamp>,
    /// A line too long to read is being skipped to its end from `at`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) skipping: bool,
}

impl Mark {
    pub(super) fn new(login: &LoginId, rel: &str, at: u64) -> Self {
        Self {
            login: login.clone(),
            rel: rel.to_string(),
            at,
            prefix: None,
            prefix_len: 0,
            open: None,
            skipped: 0,
            since: None,
            skipping: false,
        }
    }
}

/// An event of the classifier.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Event {
    pub(crate) id: String,
    pub(crate) login: LoginId,
    pub(crate) dir: PathBuf,
    pub(crate) session: String,
    /// The record file it was read in; none while only the host told of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) file: Option<String>,
    /// The turn the host told of; none while only its records told of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) turn: Option<String>,
    /// When that turn began, where it was known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) began: Option<jiff::Timestamp>,
    /// The conversation it was in, where known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) resident: Option<ResidentId>,
    /// Conversations found not to be its: their session works in another
    /// login.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) not_of: BTreeSet<ResidentId>,
    pub(crate) traces: BTreeSet<String>,
    pub(crate) categories: BTreeSet<String>,
    pub(crate) first: jiff::Timestamp,
    pub(crate) last: jiff::Timestamp,
    /// When its first trace was written, as its record or the host says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) written: Option<jiff::Timestamp>,
    pub(crate) records: u32,
    /// The subjects of its conversation as it was first acted on: each is
    /// paused for it, whatever becomes of the conversation after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) subjects: Option<Vec<Subject>>,
    /// Whether every subject of its conversation was paused for it.
    #[serde(default)]
    pub(crate) paused: bool,
    /// Whether its conversation was sealed for it, or before.
    #[serde(default)]
    pub(crate) sealed: bool,
    /// Why nothing more is done for it, where nothing can be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) left: Option<String>,
    /// Nothing is done for it: its login's automatic pausing was off as it
    /// was first kept, or as its first trace was written (`auto`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) off: bool,
    /// The record ids of its traces, as many as `EVIDENCE_KEPT`.
    #[serde(default)]
    pub(crate) evidence: BTreeSet<String>,
    /// The record ids taken since it was last kept, each indexed as it is.
    #[serde(skip)]
    pub(crate) fresh: Vec<String>,
}

impl Event {
    pub(super) fn new(id: String, login: &LoginId, dir: &Path, session: &str, written: jiff::Timestamp) -> Self {
        let now = jiff::Timestamp::now();
        Self {
            id,
            login: login.clone(),
            dir: dir.to_path_buf(),
            session: session.to_string(),
            file: None,
            turn: None,
            began: None,
            resident: None,
            not_of: BTreeSet::new(),
            traces: BTreeSet::new(),
            categories: BTreeSet::new(),
            first: now,
            last: now,
            written: Some(written),
            records: 0,
            subjects: None,
            paused: false,
            sealed: false,
            left: None,
            off: false,
            evidence: BTreeSet::new(),
            fresh: Vec::new(),
        }
    }

    /// Whether nothing is left to do for it: nothing is to be done for it,
    /// or it is sealed and its subjects paused, or its conversation is gone
    /// and every subject it names paused, or none named; whom another pass
    /// named meanwhile is paused yet.
    pub(crate) fn done(&self) -> bool {
        self.off || (self.paused && self.sealed) || (self.left.is_some() && (self.paused || self.subjects.is_none()))
    }

    /// Takes in a trace, of the record `record` where it has one: the caller
    /// knows the record was taken by no event before.
    pub(super) fn took(&mut self, trace: &str, category: Option<String>, record: Option<String>) {
        if let Some(record) = record {
            if self.evidence.len() < EVIDENCE_KEPT {
                self.evidence.insert(record.clone());
            }
            if self.records < INDEXED_AT_MOST {
                self.fresh.push(record);
            }
        }
        self.traces.insert(trace.to_string());
        self.categories.extend(category);
        self.records = self.records.saturating_add(1);
        self.last = jiff::Timestamp::now();
    }

    /// Takes in what another reading of the same event, kept meanwhile,
    /// holds: nothing either took is let go.
    fn merge(&mut self, other: &Event) {
        self.traces.extend(other.traces.iter().cloned());
        self.categories.extend(other.categories.iter().cloned());
        self.not_of.extend(other.not_of.iter().cloned());
        for record in &other.evidence {
            if self.evidence.len() >= EVIDENCE_KEPT {
                break;
            }
            self.evidence.insert(record.clone());
        }
        self.records = self.records.max(other.records);
        self.first = self.first.min(other.first);
        self.last = self.last.max(other.last);
        self.written = match (self.written, other.written) {
            (Some(ours), Some(theirs)) => Some(ours.min(theirs)),
            (ours, theirs) => ours.or(theirs),
        };
        self.paused |= other.paused;
        self.sealed |= other.sealed;
        self.off |= other.off;
        if self.file.is_none() {
            self.file = other.file.clone();
        }
        if self.turn.is_none() {
            self.turn = other.turn.clone();
        }
        if self.began.is_none() {
            self.began = other.began;
        }
        if self.subjects.is_none() {
            self.subjects = other.subjects.clone();
        }
        if self.left.is_none() {
            self.left = other.left.clone();
        }
        // A conversation found not to be its is not taken back from the
        // other reading.
        if self.resident.is_none() || self.resident.as_ref().is_some_and(|resident| self.not_of.contains(resident)) {
            self.resident = other.resident.clone().filter(|resident| !self.not_of.contains(resident));
        }
    }

    /// About how many bytes keeping it asks of the ledger.
    fn bytes(&self) -> usize {
        1024 + 96 * (self.evidence.len() + self.fresh.len()) + 64 * self.subjects.as_ref().map_or(0, Vec::len)
    }
}

/// A name for an event that stands for it alone.
pub(super) fn named(parts: &[&str]) -> String {
    let digest = Sha256::digest(parts.join("\n").as_bytes());
    let hex: String = digest.iter().take(10).map(|byte| format!("{byte:02x}")).collect();
    format!("ev-{hex}")
}

/// The id of a trace record that has none of its own: the line itself, in
/// its file.
pub(in crate::risk) fn line_id(rel: &str, line: &str) -> String {
    let digest = Sha256::digest(format!("{rel}\n{line}").as_bytes());
    let hex: String = digest.iter().take(16).map(|byte| format!("{byte:02x}")).collect();
    format!("line-{hex}")
}

fn scope(world: &WorldDir) -> fastctx_types::layout::ConversationDir {
    super::super::ledger::scope(world)
}

fn turn_key(login: &LoginId, session: &str, turn: &str) -> String {
    format!("turn:{}/{session}/{turn}", login.as_str())
}

/// Where the events of `session` of `login` are each indexed.
fn session_prefix(login: &LoginId, session: &str) -> String {
    format!("session:{}/{session}/", login.as_str())
}

fn mark_key(mark: &Mark) -> String {
    format!("{}/{}", mark.login.as_str(), mark.rel)
}

/// The event `id`, where kept.
pub(super) fn event(world: &WorldDir, id: &str) -> io::Result<Option<Event>> {
    let id = id.to_string();
    records::read(&scope(world), move |rows| rows.get(EVENTS, &id))
}

/// Every event not done yet.
pub(super) fn open_events(world: &WorldDir) -> io::Result<Vec<Event>> {
    records::read(&scope(world), |rows| {
        let mut events = Vec::new();
        let mut after = String::new();
        loop {
            let page: Vec<(String, bool)> = rows.key_page(OPEN, &after, 128)?;
            let Some((last, _)) = page.last() else { break };
            after = last.clone();
            for (id, _) in page {
                if let Some(event) = rows.get::<Event>(EVENTS, &id)? {
                    events.push(event);
                }
            }
        }
        Ok(events)
    })
}

/// The event the trace record `record` is of, where one took it.
pub(super) fn record_of(world: &WorldDir, record: &str) -> io::Result<Option<String>> {
    let record = record.to_string();
    records::read(&scope(world), move |rows| rows.get::<String>(EVIDENCE, &record))
}

/// The event the host's turn `turn` of `session` of `login` is of, where
/// it was told of.
pub(super) fn turn_of(world: &WorldDir, login: &LoginId, session: &str, turn: &str) -> io::Result<Option<String>> {
    let key = turn_key(login, session, turn);
    records::read(&scope(world), move |rows| rows.get::<String>(EVIDENCE, &key))
}

/// Every event kept of `session` of `login`: what the other way of telling
/// a refusal looks for where it holds nothing lately told, as after a start
/// or a long turn.
pub(super) fn of_session(world: &WorldDir, login: &LoginId, session: &str) -> io::Result<Vec<Event>> {
    let prefix = session_prefix(login, session);
    records::read(&scope(world), move |rows| {
        let mut events = Vec::new();
        let mut after = prefix.clone();
        loop {
            let page: Vec<(String, String)> = rows.key_page(EVIDENCE, &after, 128)?;
            let Some((last, _)) = page.last() else { break };
            after = last.clone();
            let ended = page.iter().any(|(key, _)| !key.starts_with(&prefix));
            for (_, id) in page.into_iter().filter(|(key, _)| key.starts_with(&prefix)) {
                if let Some(event) = rows.get::<Event>(EVENTS, &id)? {
                    events.push(event);
                }
            }
            if ended {
                break;
            }
        }
        Ok(events)
    })
}

/// `events` in parts, each one write of the ledger.
pub(super) fn in_parts(events: &[Event]) -> Vec<&[Event]> {
    let mut parts = Vec::new();
    let (mut start, mut bytes) = (0, 0);
    for (index, event) in events.iter().enumerate() {
        if index > start && bytes + event.bytes() > WRITE_BYTES {
            parts.push(&events[start..index]);
            (start, bytes) = (index, 0);
        }
        bytes += event.bytes();
    }
    if start < events.len() {
        parts.push(&events[start..]);
    }
    parts
}

/// Why nothing is done for an event first kept while its login's automatic
/// pausing was off.
const LET_BE: &str = "the classifier's automatic pausing was off on its login";

/// Keeps `events` in one write, which the caller keeps within a part
/// (`in_parts`): each taken into what is kept of it, so nothing another
/// reading kept meanwhile is let go; each record it took since it was last
/// kept, the turn it is of and its session, indexed to it where nothing was
/// before; and whether it is done. One kept for the first time is judged
/// then, for good, by how its login's automatic pausing is set (`auto`).
/// Each as it is kept, in the order given.
pub(super) fn keep_events(world: &WorldDir, events: &[Event]) -> io::Result<Vec<Event>> {
    let events = events.to_vec();
    let bytes = events.iter().map(Event::bytes).sum::<usize>().max(1024);
    let (kept, let_be) = records::write_at(&scope(world), Priority::Background, bytes, move |rows| {
        let (mut all, mut let_be) = (Vec::with_capacity(events.len()), 0);
        for event in &events {
            let kept = match rows.get::<Event>(EVENTS, &event.id)? {
                Some(mut kept) => {
                    kept.merge(event);
                    kept
                }
                None => {
                    let mut first = event.clone();
                    if crate::risk::ledger::auto_in(rows, &first.login)?
                        .is_some_and(|set| set.lets_be(first.began, first.written))
                        && !first.sealed
                        && !first.paused
                    {
                        first.off = true;
                        first.left = Some(LET_BE.into());
                        let_be += 1;
                    }
                    first
                }
            };
            rows.put(EVENTS, &kept.id, &kept)?;
            let mut indexed: Vec<String> = event.fresh.clone();
            if let Some(turn) = &kept.turn {
                indexed.push(turn_key(&kept.login, &kept.session, turn));
            }
            indexed.push(format!("{}{}", session_prefix(&kept.login, &kept.session), kept.id));
            for key in indexed {
                if !rows.exists(EVIDENCE, &key)? {
                    rows.put(EVIDENCE, &key, &kept.id)?;
                }
            }
            if kept.done() {
                rows.delete(OPEN, &kept.id)?;
            } else {
                rows.put(OPEN, &kept.id, &true)?;
            }
            all.push(Event { fresh: Vec::new(), ..kept });
        }
        Ok((all, let_be))
    })?;
    // Counted once the write is done: one tried again is counted once.
    for _ in 0..let_be {
        super::watch::count("let_be");
    }
    Ok(kept)
}

/// Arms `login` as of `since` where it was never armed: its own mark kept
/// before anything is read of it. Since when it is watched.
pub(super) fn arm(world: &WorldDir, login: &LoginId, since: jiff::Timestamp) -> io::Result<jiff::Timestamp> {
    let own = Mark { since: Some(since), ..Mark::new(login, "", 0) };
    records::write_at(&scope(world), Priority::Background, 512, move |rows| {
        if let Some(since) = rows.get::<Mark>(MARKS, &mark_key(&own))?.and_then(|kept| kept.since) {
            return Ok(since);
        }
        rows.put(MARKS, &mark_key(&own), &own)?;
        Ok(since)
    })
}

/// How far each record file of `login` was read, its own mark aside.
pub(super) fn marks_of(world: &WorldDir, login: &LoginId) -> io::Result<Vec<Mark>> {
    let prefix = format!("{}/", login.as_str());
    records::read(&scope(world), move |rows| {
        let mut marks = Vec::new();
        let mut after = prefix.clone();
        loop {
            let page: Vec<(String, Mark)> = rows.key_page(MARKS, &after, 128)?;
            let Some((last, _)) = page.last() else { break };
            after = last.clone();
            let ended = page.iter().any(|(key, _)| !key.starts_with(&prefix));
            marks.extend(page.into_iter().filter(|(key, _)| key.starts_with(&prefix)).map(|(_, mark)| mark));
            if ended {
                break;
            }
        }
        Ok(marks)
    })
}

/// Keeps `marks`, in parts.
pub(super) fn keep_marks(world: &WorldDir, marks: &[Mark]) -> io::Result<()> {
    for part in marks.chunks(MARKS_AT_ONCE) {
        let part = part.to_vec();
        records::write_at(&scope(world), Priority::Background, 512 * part.len().max(1), move |rows| {
            for mark in &part {
                rows.put(MARKS, &mark_key(mark), mark)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Lets go of the marks of `login`'s files `rels`, gone, in parts.
pub(super) fn forget(world: &WorldDir, login: &LoginId, rels: &[String]) -> io::Result<()> {
    for part in rels.chunks(MARKS_AT_ONCE) {
        let keys: Vec<String> = part.iter().map(|rel| format!("{}/{rel}", login.as_str())).collect();
        records::write_at(&scope(world), Priority::Background, 64 * keys.len().max(1), move |rows| {
            for key in &keys {
                rows.delete(MARKS, key)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}
