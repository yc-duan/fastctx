//! What a conversation has under way, kept where the work is done: each
//! piece of work holds a mark from the moment it is set going until the last
//! task doing it ends (`crate::to_end` carries the mark into that task), so
//! that what is under way is known as the work knows it, whichever path set
//! it going, and not as the job that last asked for it says. A job's run may
//! end at its deadline while the task it began goes on; the mark goes on
//! with the task.
//!
//! The reconcilers count work under way as set to do what waits (`super::laws`),
//! and tell work under way longer than it may take once, as stuck. A change
//! of the conversation's life is kept so too, from its asking to its end:
//! what waits meanwhile waits for it by design, and one asking that cannot
//! wait any longer is told what it waits for (`crate::gate_waits`). Its lock
//! is never where a drill makes its holder panic (`lock_spared`): a mark a
//! panic kept from going would tell of work under way for good.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Weak};
use std::time::{Duration, Instant};

use fastctx_platform::readings::{Gauge, gauge};
use fastctx_platform::sync::Mutex;
use fastctx_types::ResidentId;

use crate::Node;

static UNDER_WAY: LazyLock<&'static Gauge> = LazyLock::new(|| gauge("reconciler.under_way"));

/// The kinds of work kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Work {
    /// Handing what waits to the host (`crate::speech::hand_over`).
    HandOver,
    /// Running the waiting controls (`crate::control_queue::drain`).
    Drain,
    /// Changing the conversation's life, holding it alone: deleting,
    /// archiving or restoring it, putting it to sleep or waking it, moving
    /// it between projects; said as what it is doing.
    Life(&'static str),
}

impl Work {
    pub(super) fn name(self) -> &'static str {
        match self {
            Work::HandOver => "hand-over",
            Work::Drain => "drain",
            Work::Life(doing) => doing,
        }
    }

    /// The least of how long each kind may be under way.
    pub(super) fn soonest_stuck() -> Duration {
        Work::HandOver.longest().min(Work::Drain.longest()).min(Work::Life("").longest())
    }

    /// How long one may be under way before it is told as stuck: what its
    /// job allows a run (`crate::lifecycle::retry`, `crate::control_queue`)
    /// and some more. A drill may ask for less (`FASTCTX_LAB_SLOW_AT`,
    /// `reconciler-stuck`).
    fn longest(self) -> Duration {
        if let Some(asked) = fastctx_platform::lab::slow_at("reconciler-stuck") {
            return asked;
        }
        match self {
            Work::HandOver => Duration::from_secs(15 * 60),
            Work::Drain => Duration::from_secs(50 * 60),
            Work::Life(_) => Duration::from_secs(30 * 60),
        }
    }
}

/// Every conversation's work under way, by conversation and kind: when each
/// piece of it began, by its mark.
#[derive(Default)]
pub(crate) struct Ledger {
    under: Mutex<HashMap<(ResidentId, Work), HashMap<u64, Instant>>>,
    marked: AtomicU64,
}

/// A piece of work under way, until it is dropped.
pub(crate) struct Doing {
    ledger: Weak<Ledger>,
    node: Weak<Node>,
    key: (ResidentId, Work),
    mark: u64,
}

/// A piece of work under way past the longest it may take.
pub(super) struct Stuck {
    pub work: Work,
    pub mark: u64,
    pub since: Instant,
}

impl Ledger {
    /// Marks `work` of `id` under way until what is returned is dropped.
    pub(super) fn begin(self: &Arc<Self>, node: &Arc<Node>, id: &ResidentId, work: Work) -> Doing {
        let mark = self.marked.fetch_add(1, Ordering::Relaxed);
        let key = (id.clone(), work);
        let mut under = self.under.lock_spared();
        under.entry(key.clone()).or_default().insert(mark, Instant::now());
        UNDER_WAY.set(under.values().map(HashMap::len).sum::<usize>() as i64);
        Doing { ledger: Arc::downgrade(self), node: Arc::downgrade(node), key, mark }
    }

    /// Whether `work` of `id` is under way.
    pub(super) fn of(&self, id: &ResidentId, work: Work) -> bool {
        self.under.lock_spared().contains_key(&(id.clone(), work))
    }

    /// Whether any work of `id` is under way.
    pub(super) fn any(&self, id: &ResidentId) -> bool {
        self.under.lock_spared().keys().any(|(of, _)| of == id)
    }

    /// The change of `id`'s life under way, as what it is doing; the one
    /// begun first where there are more.
    pub(super) fn life(&self, id: &ResidentId) -> Option<&'static str> {
        let under = self.under.lock_spared();
        under
            .iter()
            .filter_map(|((of, work), marks)| match work {
                Work::Life(doing) if of == id => marks.values().min().map(|since| (*since, *doing)),
                _ => None,
            })
            .min()
            .map(|(_, doing)| doing)
    }

    /// The work of `id` under way past the longest it may take.
    pub(super) fn stuck(&self, id: &ResidentId) -> Vec<Stuck> {
        let under = self.under.lock_spared();
        let mut stuck = Vec::new();
        for ((of, work), marks) in under.iter() {
            if of != id {
                continue;
            }
            for (mark, since) in marks {
                if since.elapsed() > work.longest() {
                    stuck.push(Stuck { work: *work, mark: *mark, since: *since });
                }
            }
        }
        stuck
    }
}

impl Drop for Doing {
    fn drop(&mut self) {
        if let Some(ledger) = self.ledger.upgrade() {
            let mut under = ledger.under.lock_spared();
            if let Some(marks) = under.get_mut(&self.key) {
                marks.remove(&self.mark);
                if marks.is_empty() {
                    under.remove(&self.key);
                }
            }
            UNDER_WAY.set(under.values().map(HashMap::len).sum::<usize>() as i64);
        }
        // What waited on it is looked at now that it ended.
        if let Some(node) = self.node.upgrade() {
            super::tell(&node, &self.key.0);
        }
    }
}
