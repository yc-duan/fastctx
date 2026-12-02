//! A watched login: the record files Claude Code keeps of its sessions, read
//! for the classifier's traces (`fastctx_hosts::claude::classifier`). A login
//! is watched from the moment it was first armed, kept before anything is
//! read of it: a trace its record says was written before then is history.
//! A file no mark was kept of that has not changed since a while before
//! then holds history alone and is taken from its last whole line; any other
//! is read whole, its history told by the times its records say. So a cut
//! left half kept, a directory that could be read only later, and a fork or
//! a continuation that copies older records into a new file, all read
//! alike.

use super::events::{self, Event, Mark};
use super::files;
use super::join;
use super::observer::Held;
use crate::Node;
use fastctx_hosts::claude::classifier::{Runs, Seen, Step};
use fastctx_types::AgentName;
use fastctx_types::layout::WorldDir;
use fastctx_types::logins::LoginId;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// How often a watched login's record files are listed again: a file not
/// written to lately is found grown, and a new one found, at most this long
/// after. Listing costs as many looks as the login has files (some 0.23 s of
/// a core for 30,000), so it is not done more often than the classifier's
/// traces need: a file written to lately is looked at every pass, and the
/// host's word that a turn ended in a refusal comes at once.
const LIST_EVERY: Duration = Duration::from_secs(120);
/// How long a file written to is looked at every pass.
const HOT_FOR: Duration = Duration::from_secs(10 * 60);
/// How often how far the files were read is kept, where nothing was found.
const KEEP_EVERY: Duration = Duration::from_secs(30);
/// How long before a login was armed a file must have last changed to hold
/// history alone: what a file's time says is coarse on some disks.
const QUIET_BEFORE: jiff::SignedDuration = jiff::SignedDuration::from_secs(5);
/// The least a pass reads of a file at once: below it the pass is over.
const LEAST_READ: u64 = 64 << 10;

/// Counts what the observer does with events (`risk.events.*`).
pub(super) fn count(kind: &str) {
    fastctx_platform::readings::counter_of("risk.events", kind).add(1);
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
    /// Its mark was kept before the node started and its file not listed
    /// since.
    restored: bool,
}

impl File {
    fn of(mark: Mark, size: u64, modified: Option<SystemTime>) -> Self {
        let runs = Runs { open: mark.open.is_some() };
        Self { mark, size, modified, hot: None, runs, read: None, restored: false }
    }
}

/// A login being watched.
pub(super) struct Watch {
    pub(super) dir: PathBuf,
    login: Option<LoginId>,
    /// Since when it is watched, as its own mark keeps it.
    since: Option<jiff::Timestamp>,
    files: HashMap<String, File>,
    listed: Option<Instant>,
    kept: Instant,
    dirty: BTreeSet<String>,
}

impl Watch {
    pub(super) fn new(dir: PathBuf, now: Instant) -> Self {
        Self { dir, login: None, since: None, files: HashMap::new(), listed: None, kept: now, dirty: BTreeSet::new() }
    }

    /// Whether its marks are to be kept now: some changed, and events were
    /// found this pass or a while passed.
    pub(super) fn due(&self, now: Instant, found: bool) -> bool {
        !self.dirty.is_empty() && (found || now.duration_since(self.kept) >= KEEP_EVERY)
    }

    /// Keeps the marks changed since they were last kept.
    pub(super) fn keep_marks(&mut self, world: &WorldDir) -> io::Result<()> {
        let marks: Vec<Mark> =
            self.dirty.iter().filter_map(|rel| self.files.get(rel).map(|file| file.mark.clone())).collect();
        events::keep_marks(world, &marks)?;
        self.dirty.clear();
        self.kept = Instant::now();
        Ok(())
    }

    /// Reads what its files hold that was not read yet, as much as `budget`
    /// leaves, taking what it finds into `held`.
    pub(super) fn pass(
        &mut self,
        node: &Node,
        world: &WorldDir,
        now: Instant,
        held: &mut Held,
        budget: &mut u64,
    ) -> io::Result<()> {
        let login = match &self.login {
            Some(login) => login.clone(),
            None => {
                let claude: AgentName = "claude".parse().map_err(io::Error::other)?;
                let login = crate::logins::ids::of(node, &claude, &self.dir)?;
                self.login = Some(login.clone());
                login
            }
        };
        let since = match self.since {
            Some(since) => since,
            None => {
                // Armed before anything is read of it; what was kept of its
                // files before goes on from where it was.
                let since = events::arm(world, &login, jiff::Timestamp::now())?;
                for mark in events::marks_of(world, &login)? {
                    let size = mark.at;
                    let mut file = File::of(mark, size, None);
                    file.restored = true;
                    self.files.insert(file.mark.rel.clone(), file);
                }
                self.since = Some(since);
                since
            }
        };
        if self.listed.is_none_or(|at| now.duration_since(at) >= LIST_EVERY) {
            self.list(node, world, &login, since, now);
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
        if self.listed.is_none() {
            return Ok(());
        }
        // Files written to lately first.
        let mut rels: Vec<(Option<Instant>, String)> = self
            .files
            .iter()
            .filter(|(_, file)| file.read != Some((file.size, file.modified)))
            .map(|(rel, file)| (file.hot, rel.clone()))
            .collect();
        rels.sort_by(|one, other| other.0.cmp(&one.0));
        let Self { dir, files, dirty, .. } = self;
        for (_, rel) in rels {
            if *budget < LEAST_READ {
                break;
            }
            let Some(file) = files.get_mut(&rel) else { continue };
            let seen = (file.size, file.modified);
            match read(node, world, dir, &login, since, &rel, file, held, budget) {
                Ok((moved, end)) => {
                    if moved {
                        dirty.insert(rel.clone());
                    }
                    if end {
                        file.read = Some(seen);
                    }
                }
                Err(error) => node.log.line(format_args!("reading {}: {error}", dir.join(&rel).display())),
            }
        }
        Ok(())
    }

    /// Lists the login's files: one no mark was kept of is taken as its time
    /// says, one gone from a directory that was read is let go, one in a
    /// directory that could not be read is kept as it was. A listing that
    /// could not be made at all changes nothing.
    fn list(&mut self, node: &Node, world: &WorldDir, login: &LoginId, since: jiff::Timestamp, now: Instant) {
        let listing = files::list(&self.dir);
        if !listing.whole && self.listed.is_none() && listing.files.is_empty() {
            return;
        }
        let present: HashSet<&str> = listing.files.iter().map(|listed| listed.rel.as_str()).collect();
        let gone: Vec<String> =
            self.files.keys().filter(|rel| !present.contains(rel.as_str()) && listing.gone(rel)).cloned().collect();
        for rel in &gone {
            self.files.remove(rel);
            self.dirty.remove(rel);
        }
        if !gone.is_empty()
            && let Err(error) = events::forget(world, login, &gone)
        {
            node.log.line(format_args!("letting go how far gone records were read: {error}"));
        }
        for listed in listing.files {
            let path = self.dir.join(&listed.rel);
            match self.files.get_mut(&listed.rel) {
                None => {
                    let quiet = listed
                        .modified
                        .and_then(|modified| jiff::Timestamp::try_from(modified).ok())
                        .is_some_and(|modified| modified <= since - QUIET_BEFORE);
                    let at = if quiet {
                        match files::last_line_end(&path, listed.size) {
                            Ok(at) => at,
                            Err(error) => {
                                node.log.line(format_args!("reading {}: {error}", path.display()));
                                continue;
                            }
                        }
                    } else {
                        0
                    };
                    let mut file = File::of(Mark::new(login, &listed.rel, at), listed.size, listed.modified);
                    if quiet {
                        // Unchanged since before it was watched: nothing
                        // past its cut is read until it changes.
                        file.read = Some((listed.size, listed.modified));
                    } else {
                        file.hot = Some(now);
                    }
                    self.files.insert(listed.rel.clone(), file);
                    self.dirty.insert(listed.rel);
                }
                Some(file) => {
                    if listed.size != file.size || listed.modified != file.modified {
                        file.size = listed.size;
                        file.modified = listed.modified;
                        file.hot = Some(now);
                    }
                    // Read to its mark before the node started, where it
                    // begins as it did then.
                    if file.restored {
                        file.restored = false;
                        let same = match &file.mark.prefix {
                            None => true,
                            Some(prefix) => {
                                files::prefix(&path, file.mark.prefix_len).is_ok_and(|read| &read == prefix)
                            }
                        };
                        if file.size == file.mark.at && !file.mark.skipping && same {
                            file.read = Some((file.size, file.modified));
                        }
                    }
                }
            }
        }
        self.listed = Some(now);
    }
}

/// Reads what the record file `rel` holds past its mark, as much as
/// `budget` leaves: whether its mark changed, and whether it was read to its
/// end.
#[allow(clippy::too_many_arguments)]
fn read(
    node: &Node,
    world: &WorldDir,
    dir: &Path,
    login: &LoginId,
    since: jiff::Timestamp,
    rel: &str,
    file: &mut File,
    held: &mut Held,
    budget: &mut u64,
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
    let lines =
        files::read(&path, file.mark.at, file.mark.skipping, (*budget).min(files::READ_AT_ONCE as u64) as usize)?;
    *budget = budget.saturating_sub(lines.read.max(1));
    let session = files::session_of(rel).unwrap_or_default().to_string();
    // What could not be looked up leaves the file as it was, read again later.
    if let Err(error) = take(node, world, dir, login, since, rel, &session, file, &lines, held) {
        file.mark = before;
        file.runs = runs;
        return Err(error);
    }
    file.mark.at = lines.next;
    file.mark.skipping = lines.skipping;
    file.mark.skipped = file.mark.skipped.saturating_add(lines.skipped);
    let length = file.size.min(files::PREFIX);
    if length > file.mark.prefix_len
        && lines.next >= length
        && let Ok(prefix) = files::prefix(&path, length)
    {
        file.mark.prefix = Some(prefix);
        file.mark.prefix_len = length;
    }
    Ok((file.mark != before, lines.end))
}

/// Takes the lines of a read of the record file `rel` into the events.
#[allow(clippy::too_many_arguments)]
fn take(
    node: &Node,
    world: &WorldDir,
    dir: &Path,
    login: &LoginId,
    since: jiff::Timestamp,
    rel: &str,
    session: &str,
    file: &mut File,
    lines: &files::Lines,
    held: &mut Held,
) -> io::Result<()> {
    for (_, line) in &lines.lines {
        let (step, record) = file.runs.take(line);
        let Some(record) = record else { continue };
        let (trace, category) = match record.seen {
            Seen::Trace(trace, category) => (trace, category),
            Seen::Unreadable => {
                count("unreadable");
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
        let written = record.written.as_deref().and_then(|at| at.parse::<jiff::Timestamp>().ok());
        // Written before the login was watched: history, and no run of it is
        // open to go on. One that says no time is taken as written now.
        if written.is_some_and(|written| written < since) {
            count("history");
            file.mark.open = None;
            continue;
        }
        let written = written.unwrap_or_else(jiff::Timestamp::now);
        // Each trace is known by its record's own id, or the line itself.
        let record_id = record.uuid.clone().unwrap_or_else(|| events::line_id(rel, line));
        // Taken before, as a fork or a continuation copies it here or a file
        // is read again: of the event it was of, and a run goes on from it
        // only in the file it was read in.
        if let Some(known) = held.record_of(world, &record_id)? {
            count("copied");
            let here = held
                .found(world, &known)?
                .is_some_and(|event| event.file.as_deref() == Some(rel) && event.login == *login);
            file.mark.open = here.then_some(known);
            continue;
        }
        let id = match (step, file.mark.open.clone()) {
            (Step::Went, Some(open)) => open,
            _ => {
                let fresh = events::named(&["file", login.as_str(), &record_id]);
                // What is kept of the session, as the events stand where held:
                // a turn told longer ago than is held, or before the node
                // started, is found there.
                let kept = kept_of(world, login, session, held)?;
                let (id, found) = join::file(&mut node.risk.reported.lock(), login, session, written, &fresh, &kept);
                count(match found {
                    join::Found::Held => "joined",
                    join::Found::Kept => "joined_kept",
                    join::Found::Fresh => "began",
                });
                id
            }
        };
        file.mark.open = Some(id.clone());
        let mut event = match held.found(world, &id)? {
            Some(event) => event,
            None => Event::new(id.clone(), login, dir, session, written),
        };
        event.file.get_or_insert_with(|| rel.to_string());
        event.took(trace.name(), category, Some(record_id.clone()));
        held.taken.insert(record_id, id);
        held.changed(event);
    }
    Ok(())
}

/// The events kept of `session` of `login`, each as it stands where held.
fn kept_of(world: &WorldDir, login: &LoginId, session: &str, held: &Held) -> io::Result<Vec<Event>> {
    let mut kept = Vec::new();
    for event in events::of_session(world, login, session)? {
        kept.push(held.found(world, &event.id)?.unwrap_or(event));
    }
    Ok(kept)
}
