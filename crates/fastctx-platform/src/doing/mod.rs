//! What this process's tasks are doing and what each waits for
//! (`specs/world-concurrency.md`).
//!
//! The locks that guard more than a leaf of bookkeeping are made here: tokio's
//! for tasks, `SyncMutex` for the short work on the node's own records that
//! blocks its thread, and `MemoryMutex` for state only changed in memory, as
//! the hub's is. Each knows its place in the order locks are taken in
//! (`Rank`); a task or thread that takes one while holding one of the same
//! or a later place is told about (`set_reporter`), as that is how two of
//! them come to wait on each other.
//! Every such lock held or waited for, and every wait on something outside
//! the process (`outside`), is kept in one registry with what its task is
//! doing (`doing`, `labeled`), so the process can say at any moment who waits for
//! what, who holds it and since when, and find tasks that wait on each other
//! in a circle (`snapshot`).

mod lock;
mod registry;
mod snapshot_lock;
pub use snapshot_lock::snapshot_lock;
mod sync;

use crate::sync::Mutex as StdMutex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

pub use lock::{
    Busy, Mutex, MutexGuard, OwnedMutexGuard, OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock, RwLockReadGuard,
    RwLockWriteGuard,
};
pub use registry::{
    Active, Cycle, OutsideWait, Snapshot, Stuck, Work, progress, set_reporter, snapshot, task_waits, try_task_waits,
    violations,
};
pub use sync::{MemoryMutex, MemoryMutexGuard, SyncMutex, SyncMutexGuard};

/// A lock's place in the order locks are taken in: a task holding a lock
/// takes only locks of later places, or of the same place with a later
/// subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rank(u16);

impl Rank {
    // Locks that let a whole round of work run once at a time: taken before
    // any conversation's, and never while holding one.
    /// One drain of the deliveries this machine owes other machines.
    pub const DRAINING: Rank = Rank(10);
    /// Sending the deletions asked of other machines.
    pub const FORGETTING: Rank = Rank(12);
    /// Persisting incoming letters of one hub across reconnects.
    pub const RECEIVING: Rank = Rank(11);
    /// Scanning or changing the agents' logins.
    pub const LOGINS: Rank = Rank(14);
    /// Carrying an account's collaboration files.
    pub const CARRYING: Rank = Rank(16);
    /// Claiming a command's end, once.
    pub const JOB_END: Rank = Rank(20);
    /// Writing one copy's destination.
    pub const COPYING: Rank = Rank(30);

    // A conversation's locks, in the order they are taken.
    /// Its place on this machine: deleting it holds it alone; starting a
    /// command for it, reading a command's output there, receiving a file
    /// for it and a session claiming its directory share it.
    pub const PLACE: Rank = Rank(90);
    /// User actions enter one conversation in order, before lifecycle or host locks.
    pub const ACTION: Rank = Rank(85);
    /// Claude sessions being born and claimed: a launch holds it shared
    /// until it knows its session, a registration alone while it is placed.
    /// After a conversation's action and place gates, before its other
    /// locks: holding it, a conversation's lock is only tried, and when
    /// busy this is let go and that waited for outside it.
    pub const BIRTHS: Rank = Rank(95);
    /// Its management gate: what changes its life holds it alone, what
    /// uses it shares it.
    pub const LIFECYCLE: Rank = Rank(100);
    /// Reading its history for viewers that open it: once for those that
    /// open it together.
    pub const OPENING: Rank = Rank(150);
    /// The reports of one of its Claude sessions.
    pub const SESSION: Rank = Rank(200);
    /// The reports of its Codex thread.
    pub const THREAD: Rank = Rank(210);
    /// Handing its words to its Claude session.
    pub const DELIVERING: Rank = Rank(250);
    /// Its words and turns.
    pub const SPEAKING: Rank = Rank(300);
    /// Paying out its answers.
    pub const PAYING: Rank = Rank(320);
    /// Reading what its context says for one answer or one turn's words,
    /// and holding it for them.
    pub const COLLECTING: Rank = Rank(330);
    /// Refreshing its context: one refresh at a time, whoever asks.
    pub const REFRESHING: Rank = Rank(350);
    /// Its shared input.
    pub const COMPOSER: Rank = Rank(400);

    // Bookkeeping over many conversations, after every conversation's lock.
    /// One login's listing of Claude Code's background sessions.
    pub const LISTING: Rank = Rank(510);
    /// Decoding a picture into a thumbnail.
    pub const DECODING: Rank = Rank(520);
    /// Reading an attached picture's record.
    pub const PICTURES: Rank = Rank(530);
    /// Loading a thread into one login's Codex app-server.
    pub const CODEX_LOADING: Rank = Rank(600);
    /// Starting one login's Codex app-server.
    pub const CODEX_STARTING: Rank = Rank(610);
    /// Writing a project's or a page's records.
    pub const WRITING: Rank = Rank(700);
    /// Syncing the ledger with the network.
    pub const SYNCING: Rank = Rank(710);

    // The node's own records, after every lock above: a thread holding one
    // reads and writes a few of its files and waits on nothing outside
    // (`SyncMutex`).
    /// One incoming run dispatch being registered or cancelled.
    pub const RUN_DISPATCH: Rank = Rank(790);
    /// One job's records, after reserving its files against collection.
    pub const DISK: Rank = Rank(800);
    /// Registration and collection of job files; memory only, after job gates.
    pub const JOB_FILES: Rank = Rank(805);
    /// The latest delivery time shared by the jobs in one directory.
    pub const JOB_ARTIFACTS: Rank = Rank(806);
    /// A command's call facts, emitted in order.
    pub const EMITTING: Rank = Rank(810);
    /// Conversations' records, each read and written as one transaction.
    pub const RECORDS: Rank = Rank(820);
    /// A command's write facts.
    pub const WRITE_FACTS: Rank = Rank(830);
    /// One legacy source moving into its verified or damaged archive.
    pub const ARCHIVING: Rank = Rank(840);

    // The hub's shared state: each lock guards memory only and is held for
    // microseconds (`MemoryMutex`). The hub is a process of its own, so these
    // places are ordered among themselves only.
    /// Login tries counted by account and address.
    pub const HUB_LIMITS: Rank = Rank(10);
    /// Who came online or left since it was last told.
    pub const HUB_PRESENCE: Rank = Rank(10);
    /// Direct connections being tried.
    pub const HUB_TRIALS: Rank = Rank(30);
    /// Data connections registered and paired.
    pub const HUB_DATA: Rank = Rank(700);
    /// Calls on their way.
    pub const HUB_CALLS: Rank = Rank(810);
    /// The members' sessions.
    pub const HUB_SESSIONS: Rank = Rank(820);
    /// Where each machine's activity is kept.
    pub const HUB_ACTIVITY: Rank = Rank(820);
    /// The views each session was given.
    pub const HUB_GIVEN: Rank = Rank(830);
    /// The projects' ledgers.
    pub const HUB_LEDGERS: Rank = Rank(830);
    /// The network's versions and the packages kept.
    pub const HUB_UPDATES: Rank = Rank(830);
    /// One machine's activity as it told it.
    pub const HUB_MACHINE_ACTIVITY: Rank = Rank(830);
    /// What troubles were told lately, and when machines came and went.
    pub const HUB_TROUBLES: Rank = Rank(840);
    /// Whether each machine's logins have the workbench open, as it last
    /// told: looked up under any of the others.
    pub const HUB_WORKBENCH: Rank = Rank(850);
}

/// What each task says it does, latest last, by the token of each saying.
type Labels = HashMap<tokio::task::Id, Vec<(u64, Arc<str>)>>;

static LABELS: LazyLock<StdMutex<Labels>> = LazyLock::new(Default::default);

thread_local! {
    static THREAD: RefCell<Option<Arc<str>>> = const { RefCell::new(None) };
    /// The task that handed a blocking thread its work, while it does it.
    static CARRIER: RefCell<Option<tokio::task::Id>> = const { RefCell::new(None) };
}

/// The task the current blocking thread does work for, where the work was
/// `carried` from one.
pub(super) fn carrier() -> Option<tokio::task::Id> {
    CARRIER.with(|carrier| *carrier.borrow())
}

/// What a task does from here until this is dropped: the locks it waits for
/// and holds, and its waits outside, say so. Set within one, a later one says
/// it until it is dropped.
pub struct Doing {
    task: Option<tokio::task::Id>,
    token: u64,
}

/// Says what the current task does from here, until the result is dropped.
pub fn doing(label: impl Into<Arc<str>>) -> Doing {
    let task = tokio::task::try_id();
    let token = registry::next();
    if let Some(task) = task {
        let mut labels = LABELS.lock_spared();
        labels.entry(task).or_default().push((token, label.into()));
    }
    Doing { task, token }
}

impl Drop for Doing {
    fn drop(&mut self) {
        let Some(task) = self.task else { return };
        let mut labels = LABELS.lock_spared();
        if let Some(said) = labels.get_mut(&task) {
            said.retain(|(token, _)| *token != self.token);
            if said.is_empty() {
                labels.remove(&task);
            }
        }
    }
}

/// Runs `work` as doing `label`.
pub async fn labeled<F: Future>(label: impl Into<Arc<str>>, work: F) -> F::Output {
    let _doing = doing(label);
    work.await
}

/// `work`, to run on a blocking thread as doing what the current task does,
/// and for it: a wait outside the process it begins is that task's.
pub fn carried<R>(work: impl FnOnce() -> R) -> impl FnOnce() -> R {
    let (label, carrier) = (label(), tokio::task::try_id());
    move || {
        // The pool's thread goes on to other work, also after a panic.
        struct Said;
        impl Drop for Said {
            fn drop(&mut self) {
                THREAD.with(|said| *said.borrow_mut() = None);
                CARRIER.with(|carried| *carried.borrow_mut() = None);
            }
        }
        THREAD.with(|said| *said.borrow_mut() = Some(label));
        CARRIER.with(|carried| *carried.borrow_mut() = carrier);
        let _said = Said;
        // The pool's task works for its asker, so work it hands on in turn
        // is told against the asker's gates too.
        let _working = working_for(carrier);
        work()
    }
}

/// While it is kept, the current task works for `asker`, which waits for
/// what it does: a wait outside the process it begins is `asker`'s too, as
/// are the gates `asker` holds meanwhile.
pub struct WorkingFor {
    task: Option<tokio::task::Id>,
}

/// Says the current task works for `asker` from here, until the result is
/// dropped. Nothing where there is no asker or it is this task itself.
pub fn working_for(asker: Option<tokio::task::Id>) -> WorkingFor {
    match (tokio::task::try_id(), asker) {
        (Some(task), Some(asker)) if task != asker => {
            registry::behalf(task, asker);
            WorkingFor { task: Some(task) }
        }
        _ => WorkingFor { task: None },
    }
}

impl Drop for WorkingFor {
    fn drop(&mut self) {
        if let Some(task) = self.task {
            registry::unbehalf(task);
        }
    }
}

/// While it is kept, the current task waits on what is outside the process
/// holding a conversation's gate by design, as `key` says: a wait whose
/// holding the code has weighed, counted under `doing.held_through.<key>`
/// rather than as a violation, for the release that takes the gates away to
/// see how often and where.
pub struct HeldThrough {
    task: Option<tokio::task::Id>,
    token: u64,
}

/// Says the current task holds its conversation's gates through the waits
/// outside it begins from here, by design, until the result is dropped.
pub fn held_through(key: &'static str) -> HeldThrough {
    let (task, token) = (tokio::task::try_id(), registry::next());
    if let Some(task) = task {
        registry::through(task, token, key);
    }
    HeldThrough { task, token }
}

impl Drop for HeldThrough {
    fn drop(&mut self) {
        if let Some(task) = self.task {
            registry::unthrough(task, self.token);
        }
    }
}

/// `work`, to run as a task of its own that the current task waits for: it
/// works for the current task while it runs (`working_for`).
pub fn for_this_task<F: Future>(work: F) -> impl Future<Output = F::Output> {
    let asker = tokio::task::try_id();
    async move {
        let _working = working_for(asker);
        work.await
    }
}

/// What the current task, or blocking thread, is doing, as it was said. A
/// blocking task runs work `carried` from the task that started it, which
/// says what it does.
pub fn label() -> Arc<str> {
    if let Some(carried) = THREAD.with(|said| said.borrow().clone()) {
        return carried;
    }
    match tokio::task::try_id() {
        Some(task) => {
            let labels = LABELS.lock_spared();
            labels
                .get(&task)
                .and_then(|said| said.last())
                .map(|(_, label)| label.clone())
                .unwrap_or_else(|| Arc::from(format!("{UNSAID_TASK}{task}")))
        }
        None => Arc::from(UNSAID_THREAD),
    }
}

/// What the current task, or blocking thread, said it is doing; nothing when
/// it said nothing.
pub fn said_label() -> Option<Arc<str>> {
    let label = label();
    said(&label).then_some(label)
}

/// What `label` names a task or thread by when it said nothing it does.
const UNSAID_TASK: &str = "task ";
const UNSAID_THREAD: &str = "a blocking thread";

/// Whether `label` is something a task said it does (`doing`), not only
/// which task it is.
fn said(label: &str) -> bool {
    label != UNSAID_THREAD && !label.strip_prefix(UNSAID_TASK).is_some_and(|id| id.bytes().all(|b| b.is_ascii_digit()))
}

/// Something outside the process did not answer in time.
#[derive(Clone, Debug)]
pub struct Late {
    pub what: String,
    pub within: Duration,
}

impl fmt::Display for Late {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} did not answer within {} s", self.what, self.within.as_secs())
    }
}

impl std::error::Error for Late {}

/// Waits for `work`, something outside the process named by `what`, for at
/// most `within`; kept in the registry while it lasts.
pub async fn outside<F: Future>(what: impl Into<String>, within: Duration, work: F) -> Result<F::Output, Late> {
    let what = what.into();
    let _wait = OutsideWait::begin(what.clone(), within);
    tokio::time::timeout(within, work).await.map_err(|_| Late { what, within })
}

/// Keeps a wait outside the process in the registry until dropped, for code
/// that enforces its own deadline, such as a blocking call that ends a
/// program it started.
pub fn waiting_outside(what: impl Into<String>, within: Duration) -> OutsideWait {
    OutsideWait::begin(what.into(), within)
}

pub use registry::{TaskWaits, task_waits_bounded};
