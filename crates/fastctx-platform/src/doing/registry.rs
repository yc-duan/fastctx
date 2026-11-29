//! The one record of every ranked lock held or waited for and every wait on
//! something outside the process, with what its task was doing.

mod limited;
pub use limited::{TaskWaits, task_waits_bounded};

use crate::sync::Mutex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::panic::Location;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use super::Rank;
use crate::readings::Timing;

static NEXT: AtomicU64 = AtomicU64::new(1);
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
/// Where a lock taken out of order is told.
type Reporter = Box<dyn Fn(&str) + Send + Sync>;

static REPORTER: OnceLock<Reporter> = OnceLock::new();
static VIOLATIONS: AtomicU64 = AtomicU64::new(0);

pub(super) fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Where what goes wrong with the order of locks is told: the node's log.
/// Until it is set, it goes to standard error.
pub fn set_reporter(report: impl Fn(&str) + Send + Sync + 'static) {
    let _ = REPORTER.set(Box::new(report));
}

/// How many times a task or thread took a lock out of order since the process
/// began.
pub fn violations() -> u64 {
    VIOLATIONS.load(Ordering::Relaxed)
}

pub(super) fn report(line: &str) {
    match REPORTER.get() {
        Some(report) => report(line),
        None => eprintln!("{line}"),
    }
}

/// Who holds or waits for a lock: a task, or a thread that is in none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    Task(tokio::task::Id),
    Thread(std::thread::ThreadId),
}

#[derive(Default)]
struct State {
    held: BTreeMap<u64, Entry>,
    waiting: BTreeMap<u64, Entry>,
    outside: BTreeMap<u64, Outside>,
    active: HashMap<u64, Active>,
    /// Out-of-order pairs already told, so each is told once.
    told: HashSet<(&'static str, &'static str)>,
    /// The task each task works for while it does: one started to do work
    /// that another waits for (`working_for`).
    behalf: HashMap<tokio::task::Id, tokio::task::Id>,
    /// Where a task waits outside holding a conversation's gate by design,
    /// what it says of that, latest last (`held_through`).
    through: HashMap<tokio::task::Id, Vec<(u64, &'static str)>>,
}

#[derive(Clone)]
struct Entry {
    lock: u64,
    who: Option<Who>,
    rank: Rank,
    name: &'static str,
    subject: Arc<str>,
    /// Held or wanted alone: a writer, or a mutex.
    alone: bool,
    label: Arc<str>,
    /// Where in the code its lock was taken, where that is known.
    at: Option<&'static Location<'static>>,
    since: Instant,
    progress: Instant,
}

impl Entry {
    /// Its task, as a line of what went wrong tells it: what it said it
    /// does, else which task it is and where it took the lock.
    fn named(&self) -> String {
        named(&self.label, self.at)
    }
}

/// `label`, and where a lock was taken (`at`) when the label says nothing
/// done: for the lines told of what went wrong, never for whom it is asked
/// of (`keeping`).
fn named(label: &str, at: Option<&'static Location<'static>>) -> String {
    match at {
        Some(at) if !super::said(label) => format!("{label} at {}:{}", at.file(), at.line()),
        _ => label.to_string(),
    }
}

struct Outside {
    task: Option<tokio::task::Id>,
    what: String,
    within: Duration,
    label: Arc<str>,
    since: Instant,
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock_spared()
}

/// A lock this registry knows of, as one of its acquisitions names it.
pub(super) struct Lock<'a> {
    pub id: u64,
    pub rank: Rank,
    pub name: &'static str,
    pub subject: &'a Arc<str>,
    /// How long it is held each time, under its name.
    pub held: &'static Timing,
    /// Over many units at once (`SyncMutex::shared`).
    pub shared: bool,
    /// Where in the code it is taken, where that is known.
    pub at: Option<&'static Location<'static>>,
}

/// How long a lock over many units may be held at once before that is a
/// violation. The foundation asks for 10 milliseconds at most; the mark is
/// the slow poll's, as a small server's neighbours can take the CPU from a
/// holder for longer than 10 (`crate::task`).
const SHARED_HOLD: Duration = Duration::from_millis(50);

/// The holds of every lock over many units, together.
fn shared_holds() -> &'static Timing {
    static SHARED: LazyLock<&'static Timing> = LazyLock::new(|| crate::readings::timing("locks.shared"));
    &SHARED
}

/// The timing of the holds of the locks named `name`.
pub(super) fn holds(name: &str) -> &'static Timing {
    crate::readings::timing_of("lock", name)
}

/// A task waiting for a lock; it holds the lock once `held` is called, and
/// stops waiting when dropped first, as when its future is dropped.
pub(super) struct Wait {
    token: u64,
    held: &'static Timing,
    shared: bool,
}

impl Wait {
    /// Starts a task's wait for `lock`, checking it against the locks this
    /// task already holds. Outside a task it is not checked: futures run
    /// together on one thread by `block_on` are not one holder.
    pub fn begin(lock: Lock<'_>, alone: bool) -> Self {
        Self::start(lock, alone, tokio::task::try_id().map(Who::Task))
    }

    /// Starts a wait that blocks its thread until `lock` is taken alone,
    /// checked against what its task holds, or, outside a task, its thread.
    pub fn begin_blocking(lock: Lock<'_>) -> Self {
        let who = tokio::task::try_id().map_or_else(|| Who::Thread(std::thread::current().id()), Who::Task);
        Self::start(lock, true, Some(who))
    }

    fn start(lock: Lock<'_>, alone: bool, who: Option<Who>) -> Self {
        let label = super::label();
        let token = next();
        let (held, shared) = (lock.held, lock.shared);
        let mut state = state();
        if let Some(who) = who {
            // Locks of one place are taken in the order of their subjects,
            // as when one task takes those of several sessions.
            let late = state
                .held
                .values()
                .filter(|held| {
                    held.who == Some(who)
                        && (held.rank > lock.rank || (held.rank == lock.rank && *held.subject >= **lock.subject))
                })
                .max_by_key(|held| held.rank)
                .cloned();
            if let Some(held) = late {
                VIOLATIONS.fetch_add(1, Ordering::Relaxed);
                if state.told.insert((held.name, lock.name)) {
                    let line = format!(
                        "lock order: {} took {}({}) while holding {}({}), which comes at or after it",
                        named(&label, lock.at),
                        lock.name,
                        lock.subject,
                        held.name,
                        held.subject
                    );
                    drop(state);
                    report(&line);
                    state = self::state();
                }
            }
        }
        state.waiting.insert(
            token,
            Entry {
                lock: lock.id,
                who,
                rank: lock.rank,
                name: lock.name,
                subject: lock.subject.clone(),
                alone,
                label,
                at: lock.at,
                since: Instant::now(),
                progress: Instant::now(),
            },
        );
        Self { token, held, shared }
    }

    /// The lock is taken: what was a wait is now held, until the returned
    /// hold is dropped.
    pub fn held(self) -> Hold {
        let since = Instant::now();
        let mut state = state();
        let (token, held, shared) = (self.token, self.held, self.shared);
        std::mem::forget(self);
        if let Some(mut entry) = state.waiting.remove(&token) {
            entry.since = since;
            entry.progress = since;
            state.held.insert(token, entry);
        }
        Hold { token, since, held, shared }
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        state().waiting.remove(&self.token);
    }
}

/// A lock taken without waiting (`try_lock`): held, never checked for order,
/// as taking it cannot wait on anyone.
pub(super) fn taken(lock: Lock<'_>, alone: bool) -> Hold {
    let token = next();
    let since = Instant::now();
    let (held, shared) = (lock.held, lock.shared);
    state().held.insert(
        token,
        Entry {
            lock: lock.id,
            who: tokio::task::try_id().map(Who::Task),
            rank: lock.rank,
            name: lock.name,
            subject: lock.subject.clone(),
            alone,
            label: super::label(),
            at: lock.at,
            since,
            progress: since,
        },
    );
    Hold { token, since, held, shared }
}

/// What the task keeping others from `lock` is doing: one holding it alone,
/// else one waiting to hold it alone, which those after it wait behind, else
/// one holding a share of it.
pub(super) fn keeping(lock: u64) -> Option<Arc<str>> {
    let state = state();
    let of = |entries: &BTreeMap<u64, Entry>, alone: bool| {
        entries
            .values()
            .filter(|entry| entry.lock == lock && entry.alone == alone)
            .min_by_key(|entry| entry.since)
            .map(|entry| entry.label.clone())
    };
    of(&state.held, true).or_else(|| of(&state.waiting, true)).or_else(|| of(&state.held, false))
}

/// A ranked lock held; dropping it lets the registry forget it, and times
/// how long it was held.
pub(super) struct Hold {
    token: u64,
    since: Instant,
    held: &'static Timing,
    shared: bool,
}

impl Hold {
    pub(super) fn adopt(&self) {
        let label = super::label();
        if let Some(held) = state().held.get_mut(&self.token) {
            held.who = tokio::task::try_id().map(Who::Task);
            held.label = label;
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let took = self.since.elapsed();
        self.held.record(took);
        let entry = state().held.remove(&self.token);
        if self.shared {
            shared_holds().record(took);
            if took > SHARED_HOLD
                && let Some(entry) = entry
            {
                crate::conduct::held_long(entry.name, &entry.label, took);
            }
        }
    }
}

/// A unit of work that prevents handover, including work without a total deadline.
/// It is diagnostic state, not a mutex or an artificial time limit on long work.
#[derive(Clone, Debug)]
pub struct Active {
    pub what: String,
    pub doing: String,
    pub since: Instant,
}

pub struct Work {
    token: u64,
}

impl Work {
    pub fn begin(what: impl Into<String>) -> Self {
        let token = next();
        state()
            .active
            .insert(token, Active { what: what.into(), doing: super::label().to_string(), since: Instant::now() });
        Self { token }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        state().active.remove(&self.token);
    }
}

/// Reports completed application work by this task. Transport heartbeats must
/// never call this: only actual bytes or a completed local write count.
pub fn progress() {
    let Some(who) = tokio::task::try_id().map(Who::Task) else { return };
    let mut state = state();
    let now = Instant::now();
    for entry in state.held.values_mut().filter(|entry| entry.who == Some(who)) {
        entry.progress = now;
    }
}

/// A wait on something outside the process, kept while it lasts.
pub struct OutsideWait {
    token: u64,
}

/// The gates of a conversation (`Rank`): a task that holds one while it
/// waits on something outside the process has whoever needs the gate wait
/// on that too.
const GATES: [Rank; 4] = [Rank::ACTION, Rank::PLACE, Rank::BIRTHS, Rank::LIFECYCLE];

/// How many tasks working for one another a wait outside is told against.
const BEHALF_DEPTH: usize = 16;

/// The current task works for `asker`, which waits for it, until the result
/// is dropped (`super::working_for`).
pub(super) fn behalf(task: tokio::task::Id, asker: tokio::task::Id) {
    state().behalf.insert(task, asker);
}

pub(super) fn unbehalf(task: tokio::task::Id) {
    state().behalf.remove(&task);
}

/// The current task waits outside holding a conversation's gate by design,
/// as `key` names, until `unthrough` (`super::held_through`).
pub(super) fn through(task: tokio::task::Id, token: u64, key: &'static str) {
    state().through.entry(task).or_default().push((token, key));
}

pub(super) fn unthrough(task: tokio::task::Id, token: u64) {
    let mut state = state();
    if let Some(said) = state.through.get_mut(&task) {
        said.retain(|(each, _)| *each != token);
        if said.is_empty() {
            state.through.remove(&task);
        }
    }
}

/// The tasks a wait outside begun now is a wait of: the current task, the
/// task that handed the current blocking thread its work, and each task
/// those work for in turn.
fn whose(state: &State) -> Vec<tokio::task::Id> {
    let mut whose = Vec::new();
    for start in [tokio::task::try_id(), super::carrier()].into_iter().flatten() {
        let mut at = Some(start);
        while let Some(task) = at {
            if whose.contains(&task) || whose.len() >= BEHALF_DEPTH {
                break;
            }
            whose.push(task);
            at = state.behalf.get(&task).copied();
        }
    }
    whose
}

impl OutsideWait {
    pub(super) fn begin(what: String, within: Duration) -> Self {
        let token = next();
        let label = super::label();
        let mut state = state();
        let mut told = Vec::new();
        let whose = whose(&state);
        // Said to be held through such a wait by the work that waits, or by
        // the work it does it for: counted, and no violation.
        let known =
            whose.iter().find_map(|task| state.through.get(task).and_then(|said| said.last())).map(|(_, key)| *key);
        if !whose.is_empty() {
            let holding = state.held.values().filter(|held| {
                GATES.contains(&held.rank) && matches!(held.who, Some(Who::Task(task)) if whose.contains(&task))
            });
            for held in holding {
                if let Some(key) = known {
                    crate::readings::counter_of("doing.held_through", key).add(1);
                    continue;
                }
                let place = format!("{what} while holding {}", held.name);
                if crate::conduct::held_outside(place, held.named()) {
                    told.push(format!(
                        "held outside: {} waits for {what} while it holds {}({})",
                        held.named(),
                        held.name,
                        held.subject
                    ));
                }
            }
        }
        state
            .outside
            .insert(token, Outside { task: tokio::task::try_id(), what, within, label, since: Instant::now() });
        drop(state);
        for line in told {
            report(&line);
        }
        Self { token }
    }
}

impl Drop for OutsideWait {
    fn drop(&mut self) {
        state().outside.remove(&self.token);
    }
}

/// Something that has gone on too long: a task waiting for a lock past
/// `waits`, a lock held past `holds`, or a wait outside past its deadline.
#[derive(Clone, Debug)]
pub struct Stuck {
    /// The same for as long as the same task waits for, or holds, the same
    /// thing: to tell each once.
    pub key: String,
    /// What its task was doing.
    pub doing: String,
    /// What it waits for, or holds, in words for a log line.
    pub what: String,
    pub since: Duration,
}

/// Tasks that wait on each other in a circle: none of them can go on.
#[derive(Clone, Debug)]
pub struct Cycle {
    /// Each task in the circle: what it does and the lock it waits for.
    pub links: Vec<String>,
}

/// What the registry shows at one moment.
pub struct Snapshot {
    pub stuck: Vec<Stuck>,
    pub cycles: Vec<Cycle>,
    pub active: Vec<Active>,
}

/// Current task waits, including those that have not become late. A single
/// pass lets a caller registry join diagnostics without scanning per call.
pub fn task_waits() -> HashMap<tokio::task::Id, String> {
    waits_of(&state())
}

/// A final diagnostic never waits for a possibly stalled registry owner.
pub fn try_task_waits() -> Option<HashMap<tokio::task::Id, String>> {
    STATE.try_lock().map(|state| waits_of(&state))
}

fn waits_of(state: &State) -> HashMap<tokio::task::Id, String> {
    let mut waits: HashMap<_, _> = state
        .waiting
        .values()
        .filter_map(|entry| {
            let Some(Who::Task(task)) = entry.who else { return None };
            Some((task, format!("waiting for {}({})", entry.name, entry.subject)))
        })
        .collect();
    for outside in state.outside.values() {
        if let Some(task) = outside.task {
            waits.insert(task, format!("waiting for {}", outside.what));
        }
    }
    waits
}

/// What has gone on too long and who waits on whom in a circle, now.
pub fn snapshot(waits: Duration, holds: Duration) -> Snapshot {
    let state = state();
    let now = Instant::now();
    let mut stuck = Vec::new();
    for wait in state.waiting.values() {
        let since = now.duration_since(wait.since);
        if since < waits {
            continue;
        }
        // Waiting behind work that moves is waiting one's turn: it is stuck
        // only when one of those holding the lock has not moved for as long,
        // or no one holds it.
        let mut holding = state.held.values().filter(|held| held.lock == wait.lock).peekable();
        if holding.peek().is_some() && holding.all(|held| now.duration_since(held.progress) < waits) {
            continue;
        }
        let holders: Vec<String> = state
            .held
            .values()
            .filter(|held| held.lock == wait.lock)
            .map(|held| format!("{} since {} s ago", held.named(), now.duration_since(held.since).as_secs()))
            .collect();
        let held = if holders.is_empty() { "no one holds it now".to_string() } else { holders.join("; ") };
        stuck.push(Stuck {
            key: format!("waits {} {}({})", wait.label, wait.name, wait.subject),
            doing: wait.named(),
            what: format!("waits for {}({}), held by {held}", wait.name, wait.subject),
            since,
        });
    }
    for held in state.held.values() {
        let since = now.duration_since(held.progress);
        if since >= holds {
            stuck.push(Stuck {
                key: format!("holds {} {}({})", held.label, held.name, held.subject),
                doing: held.named(),
                what: format!("holds {}({}) without progress", held.name, held.subject),
                since,
            });
        }
    }
    for outside in state.outside.values() {
        let since = now.duration_since(outside.since);
        if since > outside.within + Duration::from_secs(5) {
            stuck.push(Stuck {
                key: format!("outside {} {}", outside.label, outside.what),
                doing: outside.label.to_string(),
                what: format!("waits for {} past its {} s", outside.what, outside.within.as_secs()),
                since,
            });
        }
    }
    let cycles = cycles(&state);
    Snapshot { stuck, cycles, active: state.active.values().cloned().collect() }
}

/// The circles of tasks and threads each waiting for a lock another of them
/// holds. A writer waits for every holder; a reader waits for a writer
/// holding the lock and for writers queued for it, which go first.
fn cycles(state: &State) -> Vec<Cycle> {
    let mut waits_on: HashMap<Who, (Vec<Who>, &Entry)> = HashMap::new();
    for wait in state.waiting.values() {
        let Some(who) = wait.who else { continue };
        let holders = state
            .held
            .values()
            .filter(|held| held.lock == wait.lock && (wait.alone || held.alone))
            .filter_map(|held| held.who);
        let queued = state
            .waiting
            .values()
            .filter(|queued| !wait.alone && queued.lock == wait.lock && queued.alone && queued.since < wait.since)
            .filter_map(|queued| queued.who);
        let blockers: Vec<_> = holders.chain(queued).filter(|blocker| *blocker != who).collect();
        waits_on.insert(who, (blockers, wait));
    }
    let mut found = Vec::new();
    let mut seen: HashSet<Who> = HashSet::new();
    for start in waits_on.keys() {
        if seen.contains(start) {
            continue;
        }
        let mut path: Vec<Who> = Vec::new();
        let mut on_path: HashSet<Who> = HashSet::new();
        walk(*start, &waits_on, &mut path, &mut on_path, &mut seen, &mut found);
    }
    found
}

fn walk(
    who: Who,
    waits_on: &HashMap<Who, (Vec<Who>, &Entry)>,
    path: &mut Vec<Who>,
    on_path: &mut HashSet<Who>,
    seen: &mut HashSet<Who>,
    found: &mut Vec<Cycle>,
) {
    if on_path.contains(&who) {
        let at = path.iter().position(|step| *step == who).unwrap_or(0);
        let links = path[at..]
            .iter()
            .filter_map(|step| waits_on.get(step))
            .map(|(_, wait)| format!("{} waits for {}({})", wait.named(), wait.name, wait.subject))
            .collect();
        found.push(Cycle { links });
        return;
    }
    if !seen.insert(who) {
        return;
    }
    let Some((blockers, _)) = waits_on.get(&who) else { return };
    path.push(who);
    on_path.insert(who);
    for blocker in blockers {
        walk(*blocker, waits_on, path, on_path, seen, found);
    }
    on_path.remove(&who);
    path.pop();
}
