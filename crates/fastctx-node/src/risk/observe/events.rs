//! The classifier's events, each a run of its traces in one record file of
//! a login (`fastctx_hosts::claude::classifier`), and how far each file was
//! read: kept in the pauses' ledger beside the pauses. What a login's files
//! held when it was first watched, to the last whole line of each, is
//! history; a file that comes after is read whole. A trace is known by its
//! record's own id, so a copy of it in another file, as a fork or a
//! continuation makes, and one read again, are of the event it was of. An
//! event is kept before how far its file was read is, so a node stopped
//! between the two reads its records again and finds the event by them. The
//! host's word that a turn ended in a refusal and the run of records of it
//! are one event: one of each way of telling, of the same login and session,
//! written within a while of each other. Each event pauses every subject of
//! the conversation it was in on its login, and seals that conversation,
//! once.

use super::files;
use crate::Node;
use crate::records;
use fastctx_hosts::claude::classifier::{Runs, Seen, Step};
use fastctx_storage::Priority;
use fastctx_types::layout::WorldDir;
use fastctx_types::logins::LoginId;
use fastctx_types::residents::About;
use fastctx_types::{AgentName, ResidentId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

const MARKS: &str = "risk-marks";
const EVENTS: &str = "risk-events";
/// Each trace's record id, by the event it is of: a copy of the record in
/// another file, as a fork or a continuation makes, or one read again, is of
/// that event and begins none.
const EVIDENCE: &str = "risk-evidence";
/// How often a watched login's record files are listed again.
const LIST_EVERY: Duration = Duration::from_secs(30);
/// How long a file written to is looked at every pass.
const HOT_FOR: Duration = Duration::from_secs(10 * 60);
/// How often how far the files were read is kept, where nothing was found.
const KEEP_EVERY: Duration = Duration::from_secs(30);
/// How far apart, by when each was written, the host's word on a turn's
/// refusal and the records of it may be and be one event.
const JOINED_WITHIN: jiff::SignedDuration = jiff::SignedDuration::from_secs(120);
/// How long an event told one way is kept to be joined by the other.
const LATELY_KEPT: Duration = Duration::from_secs(10 * 60);
/// The most marks one write keeps: a login of very many files is kept in
/// parts, its own mark last.
const MARKS_AT_ONCE: usize = 4096;
/// The most events of no known conversation looked for one at once.
const UNNAMED_KEPT: usize = 1024;

/// How far a record file of a login was read.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Mark {
    pub(crate) login: LoginId,
    /// The file, by its path under the login's directory; empty for the
    /// login's own mark, which says it is watched.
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
    /// Of the login's own mark: when it was first watched. A turn that ended
    /// before is history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) since: Option<jiff::Timestamp>,
    /// A line too long to read is being skipped to its end from `at`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) skipping: bool,
}

impl Mark {
    fn new(login: &LoginId, rel: &str, at: u64) -> Self {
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
    /// The conversation it was in, where known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) resident: Option<ResidentId>,
    pub(crate) traces: BTreeSet<String>,
    pub(crate) categories: BTreeSet<String>,
    pub(crate) first: jiff::Timestamp,
    pub(crate) last: jiff::Timestamp,
    /// When its first trace was written, as its record or the host says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) written: Option<jiff::Timestamp>,
    pub(crate) records: u32,
    /// Whether every subject of its conversation was paused for it.
    #[serde(default)]
    pub(crate) paused: bool,
    /// Whether its conversation was sealed for it, or before.
    #[serde(default)]
    pub(crate) sealed: bool,
    /// The record ids of its traces, as many as `EVIDENCE_KEPT`.
    #[serde(default)]
    pub(crate) evidence: BTreeSet<String>,
}

/// The most record ids an event keeps.
const EVIDENCE_KEPT: usize = 256;

impl Event {
    fn new(id: String, login: &LoginId, dir: &Path, session: &str, written: jiff::Timestamp) -> Self {
        let now = jiff::Timestamp::now();
        Self {
            id,
            login: login.clone(),
            dir: dir.to_path_buf(),
            session: session.to_string(),
            file: None,
            turn: None,
            resident: None,
            traces: BTreeSet::new(),
            categories: BTreeSet::new(),
            first: now,
            last: now,
            written: Some(written),
            records: 0,
            paused: false,
            sealed: false,
            evidence: BTreeSet::new(),
        }
    }

    /// Whether all it does was done: its subjects paused, its conversation
    /// sealed.
    fn done(&self) -> bool {
        self.paused && self.sealed
    }

    /// Takes a trace in: one of a record it holds already is not taken
    /// again. Whether it was new.
    fn took(&mut self, trace: &str, category: Option<String>, record: Option<String>) -> bool {
        if let Some(record) = &record {
            if self.evidence.contains(record) {
                return false;
            }
            if self.evidence.len() < EVIDENCE_KEPT {
                self.evidence.insert(record.clone());
            }
        }
        self.traces.insert(trace.to_string());
        self.categories.extend(category);
        self.records = self.records.saturating_add(1);
        self.last = jiff::Timestamp::now();
        true
    }

    /// Takes in what another reading of the same event, kept meanwhile,
    /// holds: nothing either took is let go.
    fn merge(&mut self, other: &Event) {
        self.traces.extend(other.traces.iter().cloned());
        self.categories.extend(other.categories.iter().cloned());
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
        if self.file.is_none() {
            self.file = other.file.clone();
        }
        if self.turn.is_none() {
            self.turn = other.turn.clone();
        }
        if self.resident.is_none() {
            self.resident = other.resident.clone();
        }
    }
}

/// An event lately told one way, to be joined by the other.
pub(crate) struct Lately {
    id: String,
    /// Told by the host's word; else by its records.
    host: bool,
    written: jiff::Timestamp,
    seen: Instant,
}

/// The event a trace written at `written` in `session` of `login` is of,
/// where the other way of telling it told it lately: the host's word joins
/// the run of records of its turn and the run its word, one of each, written
/// within a while of each other. Otherwise `fresh`, kept to be joined, as
/// one look and change. Whether it joined.
fn join(
    node: &Node,
    login: &LoginId,
    session: &str,
    host: bool,
    written: jiff::Timestamp,
    fresh: &str,
) -> (String, bool) {
    let key = (login.clone(), session.to_string());
    let mut lately = node.risk.reported.lock();
    if let Some(open) = lately.get(&key)
        && open.host != host
        && open.written.duration_since(written).abs() <= JOINED_WITHIN
    {
        let id = open.id.clone();
        lately.remove(&key);
        return (id, true);
    }
    lately.retain(|_, open| open.seen.elapsed() < LATELY_KEPT);
    lately.insert(key, Lately { id: fresh.to_string(), host, written, seen: Instant::now() });
    (fresh.to_string(), false)
}

/// Counts what the observer does with events (`risk.events.*`).
fn count(kind: &str) {
    fastctx_platform::readings::counter_of("risk.events", kind).add(1);
}

/// A name for an event that stands for it alone.
fn named(parts: &[&str]) -> String {
    let digest = Sha256::digest(parts.join("\n").as_bytes());
    let hex: String = digest.iter().take(10).map(|byte| format!("{byte:02x}")).collect();
    format!("ev-{hex}")
}

/// The Claude logins this machine's conversations work in, by their key.
fn logins(node: &Node) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    for record in node.residents.everyone() {
        if record.removed.is_some() || record.about.host.agent.as_str() != "claude" {
            continue;
        }
        if let Some(dir) = crate::usage::login_dir(node, &record.about) {
            found.entry(crate::homes::key(&dir)).or_insert(dir);
        }
    }
    found
}

/// A record file being watched.
struct File {
    mark: Mark,
    size: u64,
    modified: Option<SystemTime>,
    hot: Option<Instant>,
    runs: Runs,
    /// Its size and time as it was last read to its end: unchanged, it is
    /// not read again.
    read: Option<(u64, Option<SystemTime>)>,
}

impl File {
    fn of(mark: Mark, size: u64, modified: Option<SystemTime>) -> Self {
        let runs = Runs { open: mark.open.is_some() };
        Self { mark, size, modified, hot: None, runs, read: None }
    }
}

/// A login being watched.
struct Watch {
    dir: PathBuf,
    login: Option<LoginId>,
    files: HashMap<String, File>,
    listed: Option<Instant>,
    kept: Instant,
    dirty: BTreeSet<String>,
    /// The login's own mark, kept once every mark of the files it was first
    /// watched with is.
    own: Option<Mark>,
    own_kept: bool,
}

impl Watch {
    fn new(dir: PathBuf, now: Instant) -> Self {
        Self {
            dir,
            login: None,
            files: HashMap::new(),
            listed: None,
            kept: now,
            dirty: BTreeSet::new(),
            own: None,
            own_kept: false,
        }
    }

    /// Keeps the marks changed since they were last kept, in parts, and then
    /// the login's own where it is not kept yet.
    fn keep_marks(&mut self, world: &WorldDir) -> io::Result<()> {
        let rels: Vec<String> = self.dirty.iter().cloned().collect();
        for part in rels.chunks(MARKS_AT_ONCE) {
            let marks: Vec<Mark> =
                part.iter().filter_map(|rel| self.files.get(rel).map(|file| file.mark.clone())).collect();
            keep_marks(world, &marks)?;
            for rel in part {
                self.dirty.remove(rel);
            }
        }
        if !self.own_kept
            && let Some(own) = &self.own
        {
            keep_marks(world, std::slice::from_ref(own))?;
            self.own_kept = true;
        }
        self.kept = Instant::now();
        Ok(())
    }
}

/// What watches the logins, kept from one pass to the next.
#[derive(Default)]
pub(crate) struct Observer {
    logins: HashMap<String, Watch>,
    /// Events not done yet, by name.
    pending: HashMap<String, Event>,
    loaded: bool,
}

impl Observer {
    /// Reads what the watched logins' record files hold that was not read
    /// yet, and keeps how far: the events to pause for, of a known
    /// conversation and not done yet. Call on a thread that may block.
    pub(crate) fn pass(&mut self, node: &Node) -> Vec<Event> {
        let world = node.world.clone();
        if !self.loaded {
            self.load(node, &world);
        }
        // Events the host's word did not do all for, taken up again.
        let redo: Vec<String> = std::mem::take(&mut *node.risk.redo.lock()).into_iter().collect();
        for id in redo {
            match event(&world, &id) {
                Ok(Some(event)) if !event.done() => {
                    self.pending.insert(id, event);
                }
                Ok(_) => {}
                Err(error) => {
                    node.log.line(format_args!("reading the classifier's event {id}: {error}"));
                    node.risk.redo.lock().insert(id);
                }
            }
        }
        let wanted = logins(node);
        // A login watched no more keeps how far its files were read.
        let dropped: Vec<String> = self.logins.keys().filter(|key| !wanted.contains_key(*key)).cloned().collect();
        for key in dropped {
            if let Some(mut watch) = self.logins.remove(&key)
                && let Err(error) = watch.keep_marks(&world)
            {
                node.log.line(format_args!("keeping how far the records were read: {error}"));
            }
        }
        let now = Instant::now();
        let mut touched: BTreeMap<String, Event> = BTreeMap::new();
        let Self { logins, pending, .. } = self;
        for (key, dir) in wanted {
            let watch = logins.entry(key).or_insert_with(|| Watch::new(dir, now));
            if let Err(error) = watch.pass(node, &world, now, pending, &mut touched) {
                node.log.line(format_args!(
                    "watching {} for what Claude's safety classifier did: {error}",
                    watch.dir.display()
                ));
            }
        }
        // Each event of no known conversation is named one where its session
        // is one's now; past a bound, the oldest are looked for no more.
        for event in pending.values_mut().filter(|event| event.resident.is_none()) {
            if let Some(resident) = crate::claude::resident_of_session(node, &event.session) {
                event.resident = Some(resident);
                touched.insert(event.id.clone(), event.clone());
            }
        }
        let mut unnamed: Vec<(jiff::Timestamp, String)> = pending
            .values()
            .filter(|event| event.resident.is_none())
            .map(|event| (event.first, event.id.clone()))
            .collect();
        if unnamed.len() > UNNAMED_KEPT {
            unnamed.sort();
            for (_, id) in unnamed.drain(..unnamed.len() - UNNAMED_KEPT) {
                node.log
                    .line(format_args!("the classifier's event {id} is of no conversation here; it is kept as it is"));
                pending.remove(&id);
            }
        }
        // Events first, then how far their files were read.
        let events: Vec<Event> = touched.into_values().collect();
        let kept = events.is_empty()
            || match keep_events(&world, &events) {
                Ok(()) => true,
                Err(error) => {
                    node.log.line(format_args!("keeping the classifier's events: {error}"));
                    false
                }
            };
        if kept {
            for watch in logins.values_mut() {
                if (watch.dirty.is_empty() && watch.own_kept)
                    || (events.is_empty() && watch.own_kept && watch.kept.elapsed() < KEEP_EVERY)
                {
                    continue;
                }
                if let Err(error) = watch.keep_marks(&world) {
                    node.log.line(format_args!("keeping how far the records were read: {error}"));
                }
            }
        }
        pending.values().filter(|event| event.resident.is_some()).cloned().collect()
    }

    /// Takes in the events kept: those not done are to be done, and those
    /// lately told one way are to be joined by the other, across a restart.
    fn load(&mut self, node: &Node, world: &WorldDir) {
        match all_events(world) {
            Ok(events) => {
                let now = jiff::Timestamp::now();
                let mut lately = node.risk.reported.lock();
                for event in events {
                    if event.turn.is_some() != event.file.is_some() && now.duration_since(event.last) <= JOINED_WITHIN {
                        lately.insert(
                            (event.login.clone(), event.session.clone()),
                            Lately {
                                id: event.id.clone(),
                                host: event.turn.is_some(),
                                written: event.written.unwrap_or(event.first),
                                seen: Instant::now(),
                            },
                        );
                    }
                    if !event.done() {
                        self.pending.insert(event.id.clone(), event);
                    }
                }
                self.loaded = true;
            }
            Err(error) => node.log.line(format_args!("reading the classifier's events: {error}")),
        }
    }

    /// All the event `id` does was done.
    pub(crate) fn done(&mut self, id: &str) {
        self.pending.remove(id);
    }
}

impl Watch {
    fn pass(
        &mut self,
        node: &Node,
        world: &WorldDir,
        now: Instant,
        pending: &mut HashMap<String, Event>,
        touched: &mut BTreeMap<String, Event>,
    ) -> io::Result<()> {
        let claude: AgentName = "claude".parse().map_err(io::Error::other)?;
        let login = match &self.login {
            Some(login) => login.clone(),
            None => {
                let login = crate::logins::ids::of(node, &claude, &self.dir)?;
                self.login = Some(login.clone());
                login
            }
        };
        if self.listed.is_none() && self.own.is_none() {
            // What the ledger kept of the login; or, never watched before, the
            // cut it is watched from.
            let kept = marks(world, &login)?;
            if let Some(own) = kept.iter().find(|mark| mark.rel.is_empty()) {
                self.own = Some(own.clone());
                self.own_kept = true;
                for mark in kept.into_iter().filter(|mark| !mark.rel.is_empty()) {
                    let size = mark.at;
                    self.files.insert(mark.rel.clone(), File::of(mark, size, None));
                }
            } else {
                self.cut(&login, now)?;
                self.keep_marks(world)?;
            }
        }
        if self.listed.is_none_or(|at| now.duration_since(at) >= LIST_EVERY) {
            self.list(node, world, &login, now);
        } else {
            for (rel, file) in &mut self.files {
                if file.hot.is_some_and(|hot| now.duration_since(hot) < HOT_FOR)
                    && let Ok(metadata) = fastctx_platform::disk::metadata(self.dir.join(rel))
                {
                    let modified = metadata.modified().ok();
                    if metadata.len() != file.size || modified != file.modified {
                        file.size = metadata.len();
                        file.modified = modified;
                        file.hot = Some(now);
                    }
                }
            }
        }
        let dir = self.dir.clone();
        for (rel, file) in &mut self.files {
            let seen = (file.size, file.modified);
            if file.read == Some(seen) {
                continue;
            }
            match read(node, world, &dir, &login, rel, file, pending, touched) {
                Ok((moved, whole)) => {
                    if moved {
                        self.dirty.insert(rel.clone());
                    }
                    if whole {
                        file.read = Some(seen);
                    }
                }
                Err(error) => node.log.line(format_args!("reading {}: {error}", dir.join(rel).display())),
            }
        }
        Ok(())
    }

    /// The cut a login never watched before is watched from: what each of
    /// its files holds to its last whole line is history.
    fn cut(&mut self, login: &LoginId, now: Instant) -> io::Result<()> {
        let listing = files::list(&self.dir);
        if !listing.whole {
            return Err(io::Error::other("its sessions could not be listed"));
        }
        for listed in listing.files {
            let path = self.dir.join(&listed.rel);
            let at = files::last_line_end(&path, listed.size).unwrap_or(listed.size);
            self.dirty.insert(listed.rel.clone());
            self.files
                .insert(listed.rel.clone(), File::of(Mark::new(login, &listed.rel, at), listed.size, listed.modified));
        }
        self.own = Some(Mark { since: Some(jiff::Timestamp::now()), ..Mark::new(login, "", 0) });
        self.own_kept = false;
        self.listed = Some(now);
        Ok(())
    }

    /// Lists the login's files: one come since is read whole, one gone from
    /// a directory that was read is let go, one in a directory that could not
    /// be read is kept as it was.
    fn list(&mut self, node: &Node, world: &WorldDir, login: &LoginId, now: Instant) {
        let listing = files::list(&self.dir);
        let present: HashSet<&str> = listing.files.iter().map(|listed| listed.rel.as_str()).collect();
        let gone: Vec<String> =
            self.files.keys().filter(|rel| !present.contains(rel.as_str()) && listing.gone(rel)).cloned().collect();
        for rel in &gone {
            self.files.remove(rel);
            self.dirty.remove(rel);
        }
        if !gone.is_empty()
            && let Err(error) = forget(world, login, &gone)
        {
            node.log.line(format_args!("letting go how far gone records were read: {error}"));
        }
        let (files, dirty) = (&mut self.files, &mut self.dirty);
        for listed in listing.files {
            let file = files.entry(listed.rel.clone()).or_insert_with(|| {
                // Come since the login was first watched: read whole.
                dirty.insert(listed.rel.clone());
                File::of(Mark::new(login, &listed.rel, 0), 0, None)
            });
            if listed.size != file.size || listed.modified != file.modified {
                file.size = listed.size;
                file.modified = listed.modified;
                file.hot = Some(now);
            }
            // Read to its mark already, as kept before the node started.
            if file.read.is_none() && file.size == file.mark.at && !file.mark.skipping {
                file.read = Some((file.size, file.modified));
            }
        }
        self.listed = Some(now);
    }
}

/// Reads what the record file `rel` holds past its mark, a bounded amount:
/// whether its mark changed, and whether it was read to its end.
#[allow(clippy::too_many_arguments)]
fn read(
    node: &Node,
    world: &WorldDir,
    dir: &Path,
    login: &LoginId,
    rel: &str,
    file: &mut File,
    pending: &mut HashMap<String, Event>,
    touched: &mut BTreeMap<String, Event>,
) -> io::Result<(bool, bool)> {
    let path = dir.join(rel);
    // Shorter than read, or beginning otherwise: another file of its name,
    // read from its beginning. One whose beginning cannot be read now is
    // looked at again later.
    let other = file.size < file.mark.at
        || (file.mark.prefix_len > 0
            && file.size >= file.mark.prefix_len
            && Some(files::prefix(&path, file.mark.prefix_len)?) != file.mark.prefix);
    if other {
        file.mark = Mark::new(login, rel, 0);
        file.runs = Runs::default();
    }
    let (before, runs) = (file.mark.clone(), file.runs);
    let read = files::read(&path, file.mark.at, file.mark.skipping)?;
    let session = files::session_of(rel).unwrap_or_default().to_string();
    // What could not be looked up leaves the file as it was, read again later.
    if let Err(error) = take(node, world, dir, login, rel, &session, file, &read, pending, touched) {
        file.mark = before;
        file.runs = runs;
        return Err(error);
    }
    file.mark.at = read.next;
    file.mark.skipping = read.skipping;
    file.mark.skipped = file.mark.skipped.saturating_add(read.skipped);
    let length = file.size.min(files::PREFIX);
    if length > file.mark.prefix_len
        && read.next >= length
        && let Ok(prefix) = files::prefix(&path, length)
    {
        file.mark.prefix = Some(prefix);
        file.mark.prefix_len = length;
    }
    Ok((file.mark != before, read.next >= file.size && !read.skipping))
}

/// Takes the lines of a read of the record file `rel` into the events.
#[allow(clippy::too_many_arguments)]
fn take(
    node: &Node,
    world: &WorldDir,
    dir: &Path,
    login: &LoginId,
    rel: &str,
    session: &str,
    file: &mut File,
    read: &files::Lines,
    pending: &mut HashMap<String, Event>,
    touched: &mut BTreeMap<String, Event>,
) -> io::Result<()> {
    for (offset, line) in &read.lines {
        let (step, record) = file.runs.take(line);
        let Some(record) = record else { continue };
        let (trace, category) = match record.seen {
            Seen::Trace(trace, category) => (trace, category),
            Seen::Unreadable => {
                file.mark.skipped = file.mark.skipped.saturating_add(1);
                continue;
            }
            _ => {
                if step == Step::Ended {
                    file.mark.open = None;
                }
                continue;
            }
        };
        let written = record.written.as_deref().and_then(|at| at.parse().ok()).unwrap_or_else(jiff::Timestamp::now);
        // A record a fork or a continuation copied here, or one read again:
        // of the event it was of, and none begins.
        let known = match &record.uuid {
            Some(uuid) => of_evidence(world, pending, touched, uuid)?,
            None => None,
        };
        let id = match (known, step) {
            (Some(id), _) => {
                count("copied");
                id
            }
            (None, Step::Went) => match file.mark.open.clone() {
                Some(id) => id,
                None => continue,
            },
            (None, _) => {
                let fresh = match &record.uuid {
                    Some(uuid) => named(&["file", login.as_str(), uuid]),
                    None => named(&["file", login.as_str(), rel, &offset.to_string()]),
                };
                let (id, joined) = join(node, login, session, false, written, &fresh);
                count(if joined { "joined" } else { "began" });
                id
            }
        };
        file.mark.open = Some(id.clone());
        let mut event = match found(world, pending, touched, &id)? {
            Some(event) => event,
            None => Event::new(id.clone(), login, dir, session, written),
        };
        event.file.get_or_insert_with(|| rel.to_string());
        if event.took(trace.name(), category, record.uuid) {
            if !event.done() {
                pending.insert(id.clone(), event.clone());
            }
            touched.insert(id, event);
        }
    }
    Ok(())
}

/// The event `id`, as changed this pass, waiting, or kept.
fn found(
    world: &WorldDir,
    pending: &HashMap<String, Event>,
    touched: &BTreeMap<String, Event>,
    id: &str,
) -> io::Result<Option<Event>> {
    match touched.get(id).or_else(|| pending.get(id)) {
        Some(event) => Ok(Some(event.clone())),
        None => event(world, id),
    }
}

/// The event the trace record `record` is of, where it is of one: as
/// changed this pass, waiting, or kept.
fn of_evidence(
    world: &WorldDir,
    pending: &HashMap<String, Event>,
    touched: &BTreeMap<String, Event>,
    record: &str,
) -> io::Result<Option<String>> {
    if let Some(event) = touched.values().chain(pending.values()).find(|event| event.evidence.contains(record)) {
        return Ok(Some(event.id.clone()));
    }
    let record = record.to_string();
    records::read(&super::super::ledger::scope(world), move |rows| rows.get::<String>(EVIDENCE, &record))
}

/// Pauses for each event in `events` every subject of its conversation on
/// its login, and seals the conversation; what was done is kept with the
/// event, and an event all was done for is looked at no more. An event whose
/// conversation works in another login is not that conversation's.
pub(crate) async fn pause_for(node: &Arc<Node>, observer: &mut Observer, events: Vec<Event>) {
    for mut event in events {
        let Some(resident) = event.resident.clone() else { continue };
        let Some((about, _)) = node.residents.about(&resident) else { continue };
        if crate::usage::login_dir(node, &about).is_none_or(|dir| !crate::homes::same_dir(&dir, &event.dir)) {
            count("mismatched");
            node.log.line(format_args!(
                "the classifier's event {} is of session {}, which {resident} has in another login; it is kept as it is",
                event.id, event.session
            ));
            observer.done(&event.id);
            continue;
        }
        let before = (event.paused, event.sealed);
        if !event.paused && trip_all(node, &about, &event).await {
            event.paused = true;
            count("paused");
        }
        if !event.sealed && seal(node, &resident, &event).await {
            event.sealed = true;
        }
        if event.done() {
            observer.done(&event.id);
        }
        if (event.paused, event.sealed) == before {
            continue;
        }
        let world = node.world.clone();
        let kept = fastctx_platform::task::blocking(move || keep_events(&world, &[event])).await;
        if let Err(error) = kept {
            node.log.line(format_args!("keeping what was done for a classifier's event: {error}"));
        }
    }
}

/// Seals the conversation `resident` for `event`: whether it is sealed.
async fn seal(node: &Arc<Node>, resident: &ResidentId, event: &Event) -> bool {
    match node.risk.seal(node, resident, &event.login, &event.id).await {
        Ok(()) => {
            count("sealed");
            true
        }
        Err(failure) => {
            node.log
                .line(format_args!("sealing {resident} for the classifier's event {}: {}", event.id, failure.message));
            false
        }
    }
}

/// Pauses every subject of `about` on the login of `event` for it: whether
/// each was. A conversation that works for no one has none to pause.
async fn trip_all(node: &Arc<Node>, about: &About, event: &Event) -> bool {
    let subjects = crate::risk::subjects_of(node, about);
    if subjects.is_empty() {
        count("no_subject");
    }
    let mut all = true;
    for subject in subjects {
        if let Err(failure) =
            node.risk.trip(node, &about.host.agent, &event.dir, event.login.clone(), subject, &event.id).await
        {
            all = false;
            node.log.line(format_args!("pausing for the classifier's event {}: {}", event.id, failure.message));
        }
    }
    all
}

/// The host told that the turn `turn` of `resident`, which ended at
/// `ended`, ended in a refusal: an event of it, kept, then its
/// conversation's subjects paused on its login and the conversation sealed
/// at once; the run of records of it read soon after joins it. A turn that
/// ended before its login was first watched is history. What could not be
/// done is taken up again by the observer.
pub(crate) async fn reported(
    node: &Arc<Node>,
    resident: &ResidentId,
    about: &About,
    turn: &str,
    category: Option<String>,
    ended: jiff::Timestamp,
) {
    let Some(session) = about.session.clone() else { return };
    let Some(dir) = crate::usage::login_dir(node, about) else { return };
    let login = match about.login.clone() {
        Some(login) => login,
        None => {
            let (working, agent, place) = (node.clone(), about.host.agent.clone(), dir.clone());
            match fastctx_platform::task::blocking(move || crate::logins::ids::of(&working, &agent, &place)).await {
                Ok(login) => login,
                Err(error) => {
                    node.log.line(format_args!("naming the login of {resident}'s refused turn: {error}"));
                    return;
                }
            }
        }
    };
    let world = node.world.clone();
    let since = {
        let (world, login) = (world.clone(), login.clone());
        fastctx_platform::task::blocking(move || watched_since(&world, &login)).await
    };
    match since {
        Ok(None) => {
            count("unwatched");
            return;
        }
        Ok(Some(Some(since))) if ended < since => {
            count("history");
            return;
        }
        Ok(Some(_)) => {}
        Err(error) => node.log.line(format_args!("reading since when {login} is watched: {error}")),
    }
    let fresh = named(&["host", login.as_str(), &session, turn]);
    let (id, joined) = join(node, &login, &session, true, ended, &fresh);
    count(if joined { "joined" } else { "reported" });
    let kept = {
        let (world, id) = (world.clone(), id.clone());
        fastctx_platform::task::blocking(move || event(&world, &id)).await
    };
    let mut event = match kept {
        Ok(Some(event)) => event,
        Ok(None) => Event::new(id.clone(), &login, &dir, &session, ended),
        Err(error) => {
            node.log.line(format_args!("reading the classifier's event of {resident}'s refused turn: {error}"));
            return;
        }
    };
    event.resident.get_or_insert_with(|| resident.clone());
    // The same turn told again changes nothing.
    if event.turn.as_deref() != Some(turn) {
        event.turn.get_or_insert_with(|| turn.to_string());
        event.took("refused", category, None);
    }
    // Kept before anything is done for it, so a pause of it names an event
    // that is kept.
    let written = {
        let (world, event) = (world.clone(), event.clone());
        fastctx_platform::task::blocking(move || keep_events(&world, &[event])).await
    };
    if let Err(error) = written {
        node.log.line(format_args!("keeping the classifier's event of {resident}'s refused turn: {error}"));
        return;
    }
    if !event.paused && trip_all(node, about, &event).await {
        event.paused = true;
        count("paused");
    }
    if !event.sealed {
        event.sealed = seal(node, resident, &event).await;
    }
    if !event.done() {
        node.risk.redo.lock().insert(event.id.clone());
    }
    let kept = fastctx_platform::task::blocking(move || keep_events(&world, &[event])).await;
    if let Err(error) = kept {
        node.log.line(format_args!("keeping the classifier's event of {resident}'s refused turn: {error}"));
    }
}

fn mark_key(mark: &Mark) -> String {
    format!("{}/{}", mark.login.as_str(), mark.rel)
}

/// How far each record file of `login` was read, its own mark among them.
fn marks(world: &WorldDir, login: &LoginId) -> io::Result<Vec<Mark>> {
    let all: Vec<Mark> = records::read(&super::super::ledger::scope(world), |rows| rows.all(MARKS))?;
    Ok(all.into_iter().filter(|mark| &mark.login == login).collect())
}

/// Since when `login` is watched: none where it is not, and none known where
/// an earlier build first watched it.
fn watched_since(world: &WorldDir, login: &LoginId) -> io::Result<Option<Option<jiff::Timestamp>>> {
    let key = format!("{}/", login.as_str());
    let own: Option<Mark> = records::read(&super::super::ledger::scope(world), move |rows| rows.get(MARKS, &key))?;
    Ok(own.map(|own| own.since))
}

/// Every event kept.
fn all_events(world: &WorldDir) -> io::Result<Vec<Event>> {
    records::read(&super::super::ledger::scope(world), |rows| rows.all(EVENTS))
}

/// The event `id`, where kept.
fn event(world: &WorldDir, id: &str) -> io::Result<Option<Event>> {
    let id = id.to_string();
    records::read(&super::super::ledger::scope(world), move |rows| rows.get(EVENTS, &id))
}

/// Keeps `events`, in one write: each taken into what is kept of it, so
/// nothing another reading kept meanwhile is let go, with the event each of
/// its records is of.
fn keep_events(world: &WorldDir, events: &[Event]) -> io::Result<()> {
    let events = events.to_vec();
    let bytes = events.iter().map(|event| 1024 + 64 * event.evidence.len()).sum::<usize>().max(1024);
    records::write_at(&super::super::ledger::scope(world), Priority::Background, bytes, move |rows| {
        for event in &events {
            let kept = match rows.get::<Event>(EVENTS, &event.id)? {
                Some(mut kept) => {
                    kept.merge(event);
                    kept
                }
                None => event.clone(),
            };
            rows.put(EVENTS, &kept.id, &kept)?;
            for record in &kept.evidence {
                rows.put(EVIDENCE, record, &kept.id)?;
            }
        }
        Ok(())
    })
}

/// Keeps `marks`, in one write.
fn keep_marks(world: &WorldDir, marks: &[Mark]) -> io::Result<()> {
    let marks = marks.to_vec();
    records::write_at(
        &super::super::ledger::scope(world),
        Priority::Background,
        512 * marks.len().max(1),
        move |rows| {
            for mark in &marks {
                rows.put(MARKS, &mark_key(mark), mark)?;
            }
            Ok(())
        },
    )
}

/// Lets go of the marks of `login`'s files `rels`, gone.
fn forget(world: &WorldDir, login: &LoginId, rels: &[String]) -> io::Result<()> {
    let keys: Vec<String> = rels.iter().map(|rel| format!("{}/{rel}", login.as_str())).collect();
    records::write_at(&super::super::ledger::scope(world), Priority::Background, 64 * keys.len(), move |rows| {
        for key in &keys {
            rows.delete(MARKS, key)?;
        }
        Ok(())
    })
}
