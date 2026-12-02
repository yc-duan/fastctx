//! The classifier's events, each a run of its traces in one record file of
//! a login (`fastctx_hosts::claude::classifier`), and how far each file was
//! read: kept in the pauses' ledger beside the pauses. What a login's files
//! held when it was first watched is history, taken as read; a file that
//! comes after is read whole. Each event pauses every subject of the
//! conversation it was in on its login, once; one of no known conversation
//! is looked for one a while.

use super::files;
use crate::Node;
use crate::records;
use fastctx_hosts::claude::classifier::{Runs, Seen, Step, record_id};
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
use std::time::{Duration, Instant};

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
/// How long an event of a session takes in what comes of the same session:
/// the host's word on a turn's refusal and the records of it.
const JOINED_WITHIN: Duration = Duration::from_secs(120);
/// How long an event of no known conversation is looked for one.
const NAMED_WITHIN: jiff::SignedDuration = jiff::SignedDuration::from_hours(1);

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
}

impl Mark {
    fn new(login: &LoginId, rel: &str, at: u64) -> Self {
        Self { login: login.clone(), rel: rel.to_string(), at, prefix: None, prefix_len: 0, open: None, skipped: 0 }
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
    /// The conversation it was in, where known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) resident: Option<ResidentId>,
    pub(crate) traces: BTreeSet<String>,
    pub(crate) categories: BTreeSet<String>,
    pub(crate) first: jiff::Timestamp,
    pub(crate) last: jiff::Timestamp,
    pub(crate) records: u32,
    /// Whether every subject of its conversation was paused for it.
    #[serde(default)]
    pub(crate) paused: bool,
    /// The record ids of its traces, as many as `EVIDENCE_KEPT`.
    #[serde(default)]
    pub(crate) evidence: BTreeSet<String>,
}

/// The most record ids an event keeps.
const EVIDENCE_KEPT: usize = 256;

impl Event {
    fn new(id: String, login: &LoginId, dir: &Path, session: &str) -> Self {
        let now = jiff::Timestamp::now();
        Self {
            id,
            login: login.clone(),
            dir: dir.to_path_buf(),
            session: session.to_string(),
            file: None,
            resident: None,
            traces: BTreeSet::new(),
            categories: BTreeSet::new(),
            first: now,
            last: now,
            records: 0,
            paused: false,
            evidence: BTreeSet::new(),
        }
    }

    fn took(&mut self, trace: &str, category: Option<String>, record: Option<String>) {
        self.traces.insert(trace.to_string());
        self.categories.extend(category);
        if let Some(record) = record
            && self.evidence.len() < EVIDENCE_KEPT
        {
            self.evidence.insert(record);
        }
        self.records = self.records.saturating_add(1);
        self.last = jiff::Timestamp::now();
    }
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
    hot: Option<Instant>,
    runs: Runs,
}

impl File {
    fn of(mark: Mark, size: u64) -> Self {
        let runs = Runs { open: mark.open.is_some() };
        Self { mark, size, hot: None, runs }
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
}

/// What watches the logins, kept from one pass to the next.
#[derive(Default)]
pub(crate) struct Observer {
    logins: HashMap<String, Watch>,
    /// Events not paused for yet, by name.
    pending: HashMap<String, Event>,
    loaded: bool,
}

impl Observer {
    /// Reads what the watched logins' record files hold that was not read
    /// yet, and keeps how far: the events to pause for, of a known
    /// conversation and not paused for yet. Call on a thread that may block.
    pub(crate) fn pass(&mut self, node: &Node) -> Vec<Event> {
        let world = node.world.clone();
        if !self.loaded {
            match all_events(&world) {
                Ok(events) => {
                    self.pending.extend(
                        events.into_iter().filter(|event| !event.paused).map(|event| (event.id.clone(), event)),
                    );
                    self.loaded = true;
                }
                Err(error) => node.log.line(format_args!("reading the classifier's events: {error}")),
            }
        }
        let wanted = logins(node);
        self.logins.retain(|key, _| wanted.contains_key(key));
        let now = Instant::now();
        let mut touched: BTreeMap<String, Event> = BTreeMap::new();
        let Self { logins, pending, .. } = self;
        for (key, dir) in wanted {
            let watch = logins.entry(key).or_insert_with(|| Watch {
                dir,
                login: None,
                files: HashMap::new(),
                listed: None,
                kept: now,
                dirty: BTreeSet::new(),
            });
            if let Err(error) = watch.pass(node, &world, now, pending, &mut touched) {
                node.log.line(format_args!(
                    "watching {} for what Claude's safety classifier did: {error}",
                    watch.dir.display()
                ));
            }
        }
        // Each event of no known conversation is named one where its session
        // is one's now; looked for no longer once long past.
        let mut gone = Vec::new();
        for event in pending.values_mut().filter(|event| event.resident.is_none()) {
            match crate::claude::resident_of_session(node, &event.session) {
                Some(resident) => {
                    event.resident = Some(resident);
                    touched.insert(event.id.clone(), event.clone());
                }
                None if jiff::Timestamp::now().duration_since(event.first) > NAMED_WITHIN => {
                    gone.push(event.id.clone())
                }
                None => {}
            }
        }
        for id in gone {
            node.log.line(format_args!("the classifier's event {id} is of no conversation here; it is kept as it is"));
            pending.remove(&id);
        }
        // Kept with every mark changed, at once where an event changed.
        for watch in logins.values_mut() {
            if watch.dirty.is_empty() || (touched.is_empty() && watch.kept.elapsed() < KEEP_EVERY) {
                continue;
            }
            let marks: Vec<Mark> =
                watch.dirty.iter().filter_map(|rel| watch.files.get(rel).map(|file| file.mark.clone())).collect();
            match keep(&world, &marks, &[]) {
                Ok(()) => {
                    watch.dirty.clear();
                    watch.kept = Instant::now();
                }
                Err(error) => node.log.line(format_args!("keeping how far the records were read: {error}")),
            }
        }
        let events: Vec<Event> = touched.into_values().collect();
        if !events.is_empty()
            && let Err(error) = keep(&world, &[], &events)
        {
            node.log.line(format_args!("keeping the classifier's events: {error}"));
        }
        pending.values().filter(|event| event.resident.is_some()).cloned().collect()
    }

    /// The event `id` was paused for.
    pub(crate) fn paused(&mut self, id: &str) {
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
        if self.listed.is_none() {
            // What the ledger kept of the login; or, never watched before, the
            // cut it is watched from: what its files hold already is history.
            let kept = marks(world, &login)?;
            if kept.iter().any(|mark| mark.rel.is_empty()) {
                for mark in kept.into_iter().filter(|mark| !mark.rel.is_empty()) {
                    let size = mark.at;
                    self.files.insert(mark.rel.clone(), File::of(mark, size));
                }
            } else {
                let mut cut = vec![Mark::new(&login, "", 0)];
                for listed in files::list(&self.dir)? {
                    let mark = Mark::new(&login, &listed.rel, listed.size);
                    cut.push(mark.clone());
                    self.files.insert(listed.rel, File::of(mark, listed.size));
                }
                keep(world, &cut, &[])?;
            }
        }
        if self.listed.is_none_or(|at| now.duration_since(at) >= LIST_EVERY) {
            let listed = files::list(&self.dir)?;
            let present: HashSet<&str> = listed.iter().map(|listed| listed.rel.as_str()).collect();
            let gone: Vec<String> = self.files.keys().filter(|rel| !present.contains(rel.as_str())).cloned().collect();
            for rel in &gone {
                self.files.remove(rel);
                self.dirty.remove(rel);
            }
            if !gone.is_empty() {
                forget(world, &login, &gone)?;
            }
            let (files, dirty) = (&mut self.files, &mut self.dirty);
            for listed in listed {
                let file = files.entry(listed.rel.clone()).or_insert_with(|| {
                    // Come since the login was first watched: read whole.
                    dirty.insert(listed.rel.clone());
                    File::of(Mark::new(&login, &listed.rel, 0), 0)
                });
                if listed.size != file.size {
                    file.size = listed.size;
                    file.hot = Some(now);
                }
            }
            self.listed = Some(now);
        } else {
            for (rel, file) in &mut self.files {
                if file.hot.is_some_and(|hot| now.duration_since(hot) < HOT_FOR)
                    && let Ok(metadata) = fastctx_platform::disk::metadata(self.dir.join(rel))
                    && metadata.len() != file.size
                {
                    file.size = metadata.len();
                    file.hot = Some(now);
                }
            }
        }
        let dir = self.dir.clone();
        for (rel, file) in &mut self.files {
            if file.size == file.mark.at {
                continue;
            }
            read(node, world, &dir, &login, rel, file, pending, touched)?;
            self.dirty.insert(rel.clone());
        }
        Ok(())
    }
}

/// Reads what the record file `rel` holds past its mark, a bounded amount.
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
) -> io::Result<()> {
    let path = dir.join(rel);
    // Shorter than read, or beginning otherwise: another file of its name,
    // read from its beginning.
    let other = file.size < file.mark.at
        || (file.mark.prefix_len > 0
            && file.size >= file.mark.prefix_len
            && files::prefix(&path, file.mark.prefix_len).ok() != file.mark.prefix);
    if other {
        file.mark = Mark::new(login, rel, 0);
        file.runs = Runs::default();
    }
    let start = file.mark.at;
    let read = files::read(&path, start)?;
    let session = files::session_of(rel).unwrap_or_default().to_string();
    for (index, line) in read.lines.iter().enumerate() {
        let (step, seen) = file.runs.take(line);
        let trace = match seen {
            Some(Seen::Trace(trace, category)) => Some((trace, category)),
            _ => None,
        };
        match (step, trace) {
            (Step::Began | Step::Went, Some((trace, category))) => {
                let record = record_id(line);
                // A record a fork or a continuation copied here, or one read
                // again: of the event it was of, and none begins.
                let known = record.as_deref().and_then(|record| of_evidence(world, pending, touched, record));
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
                        // Joins an event of its session lately begun, as the
                        // host's word on a turn's refusal and its records are one.
                        let joined = node
                            .risk
                            .reported
                            .lock()
                            .get(&session)
                            .filter(|(_, at)| at.elapsed() < JOINED_WITHIN)
                            .map(|(id, _)| id.clone());
                        count(if joined.is_some() { "joined" } else { "began" });
                        let id = joined.unwrap_or_else(|| {
                            named(&[&String::from(login.clone()), rel, &start.to_string(), &index.to_string()])
                        });
                        node.risk.reported.lock().insert(session.clone(), (id.clone(), Instant::now()));
                        id
                    }
                };
                let mut event =
                    found(world, pending, touched, &id).unwrap_or_else(|| Event::new(id.clone(), login, dir, &session));
                event.file.get_or_insert_with(|| rel.to_string());
                event.took(trace.name(), category, record);
                file.mark.open = Some(id.clone());
                if !event.paused {
                    pending.insert(id.clone(), event.clone());
                }
                touched.insert(id, event);
            }
            (Step::Ended, _) => file.mark.open = None,
            _ => {}
        }
    }
    file.mark.at = read.next;
    file.mark.skipped = file.mark.skipped.saturating_add(read.skipped);
    let length = file.size.min(files::PREFIX);
    if length > file.mark.prefix_len
        && read.next >= length
        && let Ok(prefix) = files::prefix(&path, length)
    {
        file.mark.prefix = Some(prefix);
        file.mark.prefix_len = length;
    }
    Ok(())
}

/// The event `id`, as changed this pass, waiting, or kept.
fn found(
    world: &WorldDir,
    pending: &HashMap<String, Event>,
    touched: &BTreeMap<String, Event>,
    id: &str,
) -> Option<Event> {
    touched.get(id).or_else(|| pending.get(id)).cloned().or_else(|| event(world, id).ok().flatten())
}

/// The event the trace record `record` is of, where it is of one: as
/// changed this pass, waiting, or kept.
fn of_evidence(
    world: &WorldDir,
    pending: &HashMap<String, Event>,
    touched: &BTreeMap<String, Event>,
    record: &str,
) -> Option<String> {
    touched
        .values()
        .chain(pending.values())
        .find(|event| event.evidence.contains(record))
        .map(|event| event.id.clone())
        .or_else(|| {
            let record = record.to_string();
            records::read(&super::super::ledger::scope(world), move |rows| rows.get::<String>(EVIDENCE, &record))
                .ok()
                .flatten()
        })
}

/// Pauses for each event in `events` every subject of its conversation on
/// its login; an event every subject was paused for is kept as such.
pub(crate) async fn pause_for(node: &Arc<Node>, observer: &mut Observer, events: Vec<Event>) {
    for mut event in events {
        let Some(resident) = event.resident.clone() else { continue };
        let Some((about, _)) = node.residents.about(&resident) else { continue };
        if !trip_all(node, &about, &event).await {
            continue;
        }
        event.paused = true;
        count("paused");
        observer.paused(&event.id);
        let world = node.world.clone();
        let kept = fastctx_platform::task::blocking(move || keep(&world, &[], &[event])).await;
        if let Err(error) = kept {
            node.log.line(format_args!("keeping a classifier's event as paused for: {error}"));
        }
    }
}

/// Pauses every subject of `about` on the login of `event` for it: whether
/// each was.
async fn trip_all(node: &Arc<Node>, about: &About, event: &Event) -> bool {
    let mut all = true;
    for subject in crate::risk::subjects_of(node, about) {
        if let Err(failure) =
            node.risk.trip(node, &about.host.agent, &event.dir, event.login.clone(), subject, &event.id).await
        {
            all = false;
            node.log.line(format_args!("pausing for the classifier's event {}: {}", event.id, failure.message));
        }
    }
    all
}

/// The host told that the turn `turn` of `resident` ended in a refusal: an
/// event of it, its conversation's subjects paused on its login at once,
/// which the records of the same session read soon after join; or, the
/// records of it read already, that event, paused for as ever.
pub(crate) async fn reported(
    node: &Arc<Node>,
    resident: &ResidentId,
    about: &About,
    turn: &str,
    category: Option<String>,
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
    let joined = node
        .risk
        .reported
        .lock()
        .get(&session)
        .filter(|(_, at)| at.elapsed() < JOINED_WITHIN)
        .map(|(id, _)| id.clone());
    count(if joined.is_some() { "joined" } else { "reported" });
    let id = joined.unwrap_or_else(|| named(&[&String::from(login.clone()), &session, turn]));
    node.risk.reported.lock().insert(session.clone(), (id.clone(), Instant::now()));
    let world = node.world.clone();
    let kept = {
        let (world, id) = (world.clone(), id.clone());
        fastctx_platform::task::blocking(move || event(&world, &id)).await.ok().flatten()
    };
    let mut event = kept.unwrap_or_else(|| Event::new(id.clone(), &login, &dir, &session));
    event.resident.get_or_insert_with(|| resident.clone());
    event.took("refused", category, None);
    let paused = trip_all(node, about, &event).await;
    if paused && !event.paused {
        count("paused");
    }
    event.paused |= paused;
    let kept = fastctx_platform::task::blocking(move || keep(&world, &[], &[event])).await;
    if let Err(error) = kept {
        node.log.line(format_args!("keeping the classifier's event of {resident}'s refused turn: {error}"));
    }
}

fn mark_key(mark: &Mark) -> String {
    format!("{}/{}", String::from(mark.login.clone()), mark.rel)
}

/// How far each record file of `login` was read, its own mark among them.
fn marks(world: &WorldDir, login: &LoginId) -> io::Result<Vec<Mark>> {
    let all: Vec<Mark> = records::read(&super::super::ledger::scope(world), |rows| rows.all(MARKS))?;
    Ok(all.into_iter().filter(|mark| &mark.login == login).collect())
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

/// Keeps `marks` and `events`, in one write.
fn keep(world: &WorldDir, marks: &[Mark], events: &[Event]) -> io::Result<()> {
    let (marks, events) = (marks.to_vec(), events.to_vec());
    let bytes = 512 * (marks.len() + events.len()).max(1);
    records::write_at(&super::super::ledger::scope(world), Priority::Background, bytes, move |rows| {
        for mark in &marks {
            rows.put(MARKS, &mark_key(mark), mark)?;
        }
        for event in &events {
            rows.put(EVENTS, &event.id, event)?;
            for record in &event.evidence {
                rows.put(EVIDENCE, record, &event.id)?;
            }
        }
        Ok(())
    })
}

/// Lets go of the marks of `login`'s files `rels`, gone.
fn forget(world: &WorldDir, login: &LoginId, rels: &[String]) -> io::Result<()> {
    let keys: Vec<String> = rels.iter().map(|rel| format!("{}/{rel}", String::from(login.clone()))).collect();
    records::write_at(&super::super::ledger::scope(world), Priority::Background, 64 * keys.len(), move |rows| {
        for key in &keys {
            rows.delete(MARKS, key)?;
        }
        Ok(())
    })
}
