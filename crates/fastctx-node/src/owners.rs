//! One owner for each conversation at work.
//!
//! A conversation's work is set going by asking for it: words taken ask to
//! be handed over, a control queued asks for the queue to be drained. What
//! is asked for is kept in memory, and an asking that is lost — it stopped
//! on a fault, or nothing asked — leaves work waiting for nothing to do it.
//! A conversation's owner is a task of its own that looks whenever the
//! conversation may have changed, holds what waits against what is set to
//! do it (`laws`), asks again for what nothing is set to do, and counts each
//! time it had to (`counted`).
//!
//! An owner begins when its conversation is first told of and ends once the
//! conversation has rested a while. What it is told is never queued: being
//! told leaves a mark, and however often it is told before it looks, it
//! looks once; so nothing told can pile up or be refused. A look that stops
//! on a fault costs that look alone: the next is taken anew, from what is
//! recorded.
//!
//! Each look also holds what the conversation's state says against what its
//! records say (`shadow`): the owner's shadow of the state it is to keep in
//! the place of the conversation's locks, counted and never acted on.

mod counted;
mod laws;
mod shadow;

use crate::Node;
use fastctx_platform::readings::{Counter, Gauge, counter, gauge};
use fastctx_platform::sync::Mutex;
use fastctx_types::ResidentId;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, OnceLock, Weak};
use std::time::{Duration, Instant};

/// How long a conversation with nothing waiting is not told of before its
/// owner ends.
const RESTS: Duration = Duration::from_secs(60);
/// The least time between two looks of one owner, however fast its
/// conversation changes.
const APART: Duration = Duration::from_secs(5);
/// How long the changes of residents are gathered before their owners are
/// told.
const GATHERED: Duration = Duration::from_millis(250);
/// Owners that look at once, at most: every conversation changes as the
/// node starts, and their looks read what each keeps.
const LOOK_AT_ONCE: usize = 8;

static LIVE: LazyLock<&'static Gauge> = LazyLock::new(|| gauge("owner.live"));
static LOOKS: LazyLock<&'static Counter> = LazyLock::new(|| counter("owner.looks"));
static FAULTS: LazyLock<&'static Counter> = LazyLock::new(|| counter("owner.faults"));
static LOOKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(LOOK_AT_ONCE);

/// The owners of this node's conversations.
#[derive(Default)]
pub(crate) struct Owners {
    node: OnceLock<Weak<Node>>,
    live: Mutex<HashMap<ResidentId, Arc<Owner>>>,
}

struct Owner {
    told: tokio::sync::Notify,
    /// When it was last told.
    last: Mutex<Instant>,
}

/// What the owners counted, for the node's checks (`crate::checks`).
pub(crate) fn checks(node: &Node) -> fastctx_types::checks::OwnerChecks {
    counted::told(node)
}

/// Begins telling owners of the conversations that change.
pub(crate) fn start(node: &Arc<Node>) {
    if node.owners.node.set(Arc::downgrade(node)).is_err() {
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

/// Tells the owners of the conversations that changed since `seen`; where
/// the changes stand now.
fn gather(node: &Node, seen: u64) -> u64 {
    let changed = node.residents.changed_since(seen);
    if changed.everyone {
        // What is shown of everyone changed, not what any of them does:
        // those with an owner look again, and no owner begins.
        let live: Vec<ResidentId> = node.owners.live.lock().keys().cloned().collect();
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

/// Tells the conversation's owner that it may have changed; one begins if
/// it has none. Whatever becomes of the telling, the teller goes on.
pub(crate) fn tell(node: &Node, id: &ResidentId) {
    let told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let owners = &node.owners;
        let Some(weak) = owners.node.get() else { return };
        let owner = {
            let mut live = owners.live.lock();
            let owner = live.entry(id.clone()).or_insert_with(|| {
                let owner = Arc::new(Owner { told: tokio::sync::Notify::new(), last: Mutex::new(Instant::now()) });
                let (weak, id, kept) = (weak.clone(), id.clone(), owner.clone());
                fastctx_platform::lasting::spawn(move || keep(weak.clone(), id.clone(), kept.clone()));
                owner
            });
            // Marked while the owners are held, so one about to end sees it.
            *owner.last.lock() = Instant::now();
            let owner = owner.clone();
            LIVE.set(live.len() as i64);
            owner
        };
        owner.told.notify_one();
    }));
    if told.is_err() {
        FAULTS.add(1);
    }
}

impl Owners {
    /// Ends `owner` unless its conversation was told of meanwhile.
    fn retire(&self, id: &ResidentId, owner: &Arc<Owner>) -> bool {
        let mut live = self.live.lock();
        if owner.last.lock().elapsed() < RESTS {
            return false;
        }
        if live.get(id).is_some_and(|kept| Arc::ptr_eq(kept, owner)) {
            live.remove(id);
        }
        LIVE.set(live.len() as i64);
        true
    }
}

/// Keeps an owner alive: a life that stops on a fault begins anew, with
/// nothing of the one before but what is recorded.
async fn keep(node: Weak<Node>, id: ResidentId, owner: Arc<Owner>) {
    while let Err(fault) = fastctx_platform::task::guarded(life(&node, &id, &owner)).await {
        FAULTS.add(1);
        if let Some(node) = node.upgrade() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                node.log.line(format_args!("{id}'s owner stopped on a fault and began anew: {fault}"));
            }));
        }
        // Told again, so that what the fault cut short is looked at.
        owner.told.notify_one();
    }
}

/// An owner's life: a look each time it is told, and from time to time
/// while something waits; its end once nothing waits and no one told it for
/// a while.
async fn life(node: &Weak<Node>, id: &ResidentId, owner: &Arc<Owner>) {
    let (mut laws, mut shadow) = (laws::Laws::default(), shadow::Shadow::default());
    let shadows = node.upgrade().is_some_and(|node| node.earlier.shadows());
    loop {
        let open = laws.open() || shadow.open();
        let wait = if open { laws::LOOKS_AGAIN } else { RESTS };
        let told = tokio::time::timeout(wait, owner.told.notified()).await.is_ok();
        let Some(node) = node.upgrade() else { return };
        if !told && !open {
            if node.owners.retire(id, owner) {
                counted::keep(&node);
                return;
            }
            continue;
        }
        {
            let _looking = LOOKING.acquire().await.expect("the places are never closed");
            LOOKS.add(1);
            counted::looked();
            laws.look(&node, id).await;
            if shadows {
                shadow.look(&node, id).await;
            }
        }
        drop(node);
        tokio::time::sleep(APART).await;
    }
}
