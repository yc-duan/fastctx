//! One reconciler for each conversation at work.
//!
//! A conversation's work is set going by asking for it: words taken ask to
//! be handed over, a control queued asks for the queue to be drained. What
//! is asked for is kept in memory, and an asking that is lost — it stopped
//! on a fault, or nothing asked — leaves work waiting for nothing to do it.
//! A conversation's reconciler is a task of its own that looks whenever the
//! conversation may have changed, holds what waits against what is set to
//! do it (`laws`), asks again for what nothing is set to do, and counts each
//! time it had to (`counted`).
//!
//! A reconciler begins when its conversation is first told of and ends once the
//! conversation has rested a while. What it is told is never queued: being
//! told leaves a mark, and however often it is told before it looks, it
//! looks once; so nothing told can pile up or be refused. A look that stops
//! on a fault costs that look alone: the next is taken anew, from what is
//! recorded.
//!
//! Each look also holds what the conversation's state says against what its
//! records say (`shadow`): a check of the state the conversation's locks
//! keep, counted and never acted on.
//!
//! A reconciler decides nothing of the conversation and writes none of its
//! state: the conversation's gates keep one piece of its work from cutting
//! into another, and the reconciler sees that no work is left undone.
//!
//! What the conversation has under way is kept where it is done (`ledger`):
//! the laws count it as set, and work under way past the longest it may take
//! is told as stuck. What a long control's end leaves to go on with is the
//! reconciler's to ask for (`continue_after`), kept until it was asked for.

mod counted;
mod laws;
mod ledger;
mod shadow;

pub(crate) use ledger::{Doing, Work};

use crate::Node;
use fastctx_platform::readings::{Counter, Gauge, counter, gauge};
use fastctx_platform::sync::Mutex;
use fastctx_types::ResidentId;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, OnceLock, Weak};
use std::time::{Duration, Instant};

/// How long a conversation with nothing waiting is not told of before its
/// reconciler ends.
const RESTS: Duration = Duration::from_secs(60);
/// How long until a reconciler looks again while work of its conversation is
/// under way and nothing waits: often enough to tell work that is stuck,
/// and twice as often as the soonest work is stuck at the most.
const UNDER_WAY_LOOKS: Duration = Duration::from_secs(60);
/// The least time between two looks of one reconciler, however fast its
/// conversation changes.
const APART: Duration = Duration::from_secs(5);
/// How long the changes of residents are gathered before their reconcilers are
/// told.
const GATHERED: Duration = Duration::from_millis(250);
/// Reconcilers that look at once, at most: every conversation changes as the
/// node starts, and their looks read what each keeps.
const LOOK_AT_ONCE: usize = 8;

static LIVE: LazyLock<&'static Gauge> = LazyLock::new(|| gauge("reconciler.live"));
static LOOKS: LazyLock<&'static Counter> = LazyLock::new(|| counter("reconciler.looks"));
static FAULTS: LazyLock<&'static Counter> = LazyLock::new(|| counter("reconciler.faults"));
static LOOKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(LOOK_AT_ONCE);

/// The reconcilers of this node's conversations.
#[derive(Default)]
pub(crate) struct Reconcilers {
    node: OnceLock<Weak<Node>>,
    live: Mutex<HashMap<ResidentId, Arc<Reconciler>>>,
    ledger: Arc<ledger::Ledger>,
}

struct Reconciler {
    told: tokio::sync::Notify,
    /// When it was last told.
    last: Mutex<Instant>,
    /// What a long control's end left to ask for, not asked for yet. Taken
    /// as bookkeeping is (`lock_spared`): a panic there would keep it owed
    /// for good, or keep a control's end from going on.
    owed: Mutex<Owed>,
    /// The marks of the work told as stuck (`ledger`), each told once in the
    /// reconciler's whole life, a life begun anew after a fault included.
    stuck: Mutex<HashSet<u64>>,
}

/// What is owed to a conversation after a long control of it ended, and how
/// often it was owed: what was asked for is let go only where nothing was
/// owed again meanwhile.
#[derive(Clone, Copy, Default)]
struct Owed {
    drain: bool,
    hand_over: bool,
    owed: u64,
}

impl Reconciler {
    fn owes(&self) -> bool {
        let owed = *self.owed.lock_spared();
        owed.drain || owed.hand_over
    }
}

/// Marks `work` of `id` under way until what is returned is dropped: held
/// by the last task that does it. None where `earlier-ways.json` asks the
/// reconcilers to keep no ledger.
/// The change of `id`'s life under way, as what it is doing (`Work::Life`).
pub(crate) fn life_under_way(node: &Node, id: &ResidentId) -> Option<&'static str> {
    node.earlier.reconciler_ledger().then(|| node.reconcilers.ledger.life(id)).flatten()
}

pub(crate) fn doing(node: &Arc<Node>, id: &ResidentId, work: Work) -> Option<Doing> {
    if !node.earlier.reconciler_ledger() {
        return None;
    }
    let doing = node.reconcilers.ledger.begin(node, id, work);
    // Its reconciler is there for as long as it is under way.
    tell(node, id);
    Some(doing)
}

/// Goes on with what waited for a long control of `id` now that it ended:
/// its waiting controls are drained where `drain`, its waiting words handed
/// over where `hand_over`. The reconciler asks for both at once and keeps what it
/// owes until the asking is done, so that one a fault cut short is asked for
/// at its next look. Where `earlier-ways.json` asks for the earlier way, they
/// are asked for as before.
///
/// Whatever becomes of it, the control's end goes on: a fault here is
/// counted, and what it cut short is left to the reconciler's next look and to
/// its laws, never to the control's task, which would run the control again.
pub(crate) fn continue_after(node: &Arc<Node>, id: &ResidentId, drain: bool, hand_over: bool) {
    let went = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let reconciler =
            node.earlier.reconciler_continues().then(|| reconciler_owing(node, id, Some((drain, hand_over)))).flatten();
        let Some(reconciler) = reconciler else {
            if drain {
                crate::control_queue::schedule(node, id);
            }
            if hand_over {
                crate::lifecycle::retry::kick(node, id);
            }
            return;
        };
        go_on(node, id, &reconciler);
        reconciler.told.notify_one();
    }));
    if went.is_err() {
        FAULTS.add(1);
    }
}

/// Asks for what `reconciler` owes its conversation, and keeps what a fault cut
/// short, or what was owed again while it asked, for the next time.
fn go_on(node: &Arc<Node>, id: &ResidentId, reconciler: &Reconciler) {
    let owed = *reconciler.owed.lock_spared();
    if !owed.drain && !owed.hand_over {
        return;
    }
    let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if owed.drain {
            crate::control_queue::ask(node, id);
        }
        if owed.hand_over {
            crate::lifecycle::retry::ask(node, id);
        }
    }));
    match asked {
        Ok(()) => {
            let mut left = reconciler.owed.lock_spared();
            if left.owed == owed.owed {
                left.drain = false;
                left.hand_over = false;
            }
        }
        Err(_) => FAULTS.add(1),
    }
}

/// What the reconcilers counted, for the node's checks (`crate::checks`).
pub(crate) fn checks(node: &Node) -> fastctx_types::checks::ReconcilerChecks {
    counted::told(node)
}

/// Begins telling reconcilers of the conversations that change.
pub(crate) fn start(node: &Arc<Node>) {
    if node.reconcilers.node.set(Arc::downgrade(node)).is_err() {
        return;
    }
    let changes = node.residents.changes();
    let node = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let (mut changes, node) = (changes.clone(), node.clone());
        async move {
            let mut seen = *changes.borrow();
            while changes.changed().await.is_ok() {
                let Some(node) = node.upgrade() else { return };
                // A telling that stops on a fault is made again from the same
                // place at the next change.
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gather(&node, seen))) {
                    Ok(at) => seen = at,
                    Err(_) => FAULTS.add(1),
                }
                drop(node);
                tokio::time::sleep(GATHERED).await;
            }
        }
    });
}

/// Tells the reconcilers of the conversations that changed since `seen`; where
/// the changes stand now.
fn gather(node: &Node, seen: u64) -> u64 {
    let changed = node.residents.changed_since(seen);
    if changed.everyone {
        // What is shown of everyone changed, not what any of them does:
        // those with a reconciler look again, and no reconciler begins.
        let live: Vec<ResidentId> = node.reconcilers.live.lock().keys().cloned().collect();
        for id in &live {
            tell(node, id);
        }
    } else {
        for id in &changed.residents {
            tell(node, id);
        }
    }
    changed.at
}

/// Tells the conversation's reconciler that it may have changed; one begins if
/// it has none. Whatever becomes of the telling, the teller goes on.
pub(crate) fn tell(node: &Node, id: &ResidentId) {
    if let Some(reconciler) = reconciler_owing(node, id, None) {
        reconciler.told.notify_one();
    }
}

/// The conversation's reconciler, marked as told of now and owing what `owes`
/// says, drain and hand-over; one begins if it has none. None where the
/// reconcilers have not started, or a fault stopped this.
fn reconciler_owing(node: &Node, id: &ResidentId, owes: Option<(bool, bool)>) -> Option<Arc<Reconciler>> {
    let reconciler = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let reconcilers = &node.reconcilers;
        let weak = reconcilers.node.get()?;
        let mut live = reconcilers.live.lock();
        let reconciler = live.entry(id.clone()).or_insert_with(|| {
            let reconciler = Arc::new(Reconciler {
                told: tokio::sync::Notify::new(),
                last: Mutex::new(Instant::now()),
                owed: Mutex::new(Owed::default()),
                stuck: Mutex::new(HashSet::new()),
            });
            let (weak, id, kept) = (weak.clone(), id.clone(), reconciler.clone());
            fastctx_platform::lasting::spawn(move || keep(weak.clone(), id.clone(), kept.clone()));
            reconciler
        });
        // Marked while the reconcilers are held, so one about to end sees it.
        *reconciler.last.lock() = Instant::now();
        if let Some((drain, hand_over)) = owes {
            let mut owed = reconciler.owed.lock_spared();
            owed.drain |= drain;
            owed.hand_over |= hand_over;
            owed.owed += 1;
        }
        let reconciler = reconciler.clone();
        LIVE.set(live.len() as i64);
        Some(reconciler)
    }));
    reconciler.unwrap_or_else(|_| {
        FAULTS.add(1);
        None
    })
}

impl Reconcilers {
    /// Ends `reconciler` unless its conversation was told of meanwhile, or has
    /// work under way, or is owed something still.
    fn retire(&self, id: &ResidentId, reconciler: &Arc<Reconciler>) -> bool {
        let mut live = self.live.lock();
        if reconciler.last.lock().elapsed() < RESTS || self.ledger.any(id) || reconciler.owes() {
            return false;
        }
        if live.get(id).is_some_and(|kept| Arc::ptr_eq(kept, reconciler)) {
            live.remove(id);
        }
        LIVE.set(live.len() as i64);
        true
    }
}

/// Keeps a reconciler alive: a life that stops on a fault begins anew, with
/// nothing of the one before but what is recorded.
async fn keep(node: Weak<Node>, id: ResidentId, reconciler: Arc<Reconciler>) {
    while let Err(fault) = fastctx_platform::task::guarded(life(&node, &id, &reconciler)).await {
        FAULTS.add(1);
        if let Some(node) = node.upgrade() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                node.log.line(format_args!("{id}'s reconciler stopped on a fault and began anew: {fault}"));
            }));
        }
        // Told again, so that what the fault cut short is looked at.
        reconciler.told.notify_one();
    }
}

/// A reconciler's life: a look each time it is told, and from time to time
/// while something waits; its end once nothing waits and no one told it for
/// a while.
async fn life(node: &Weak<Node>, id: &ResidentId, reconciler: &Arc<Reconciler>) {
    let (mut laws, mut shadow) = (laws::Laws::default(), shadow::Shadow::default());
    let shadows = node.upgrade().is_some_and(|node| node.earlier.shadows());
    loop {
        let open = laws.open() || shadow.open();
        let under_way = node.upgrade().is_some_and(|node| node.reconcilers.ledger.any(id)) || reconciler.owes();
        let wait = if open {
            laws::LOOKS_AGAIN
        } else if under_way {
            UNDER_WAY_LOOKS.min(Work::soonest_stuck() / 2)
        } else {
            RESTS
        };
        let told = tokio::time::timeout(wait, reconciler.told.notified()).await.is_ok();
        let Some(node) = node.upgrade() else { return };
        // What is owed goes on before anything else is looked at.
        go_on(&node, id, reconciler);
        if !told && !open && !under_way {
            if node.reconcilers.retire(id, reconciler) {
                counted::keep(&node);
                return;
            }
            continue;
        }
        {
            let _looking = LOOKING.acquire().await.expect("the places are never closed");
            LOOKS.add(1);
            counted::looked();
            laws.look(&node, id, &reconciler.stuck).await;
            if shadows {
                shadow.look(&node, id).await;
            }
        }
        drop(node);
        tokio::time::sleep(APART).await;
    }
}
