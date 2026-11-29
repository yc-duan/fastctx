//! What a conversation has under way, kept where the work is done: each
//! piece of work holds a mark from the moment it is set going until the last
//! task doing it ends (`crate::to_end` carries the mark into that task), so
//! that what is under way is known as the work knows it, whichever path set
//! it going, and not as the job that last asked for it says. A job's run may
//! end at its deadline while the task it began goes on; the mark goes on
//! with the task.
//!
//! The owners count work under way as set to do what waits (`super::laws`),
//! and tell work under way longer than it may take once, as stuck. Its lock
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

static UNDER_WAY: LazyLock<&'static Gauge> = LazyLock::new(|| gauge("owner.under_way"));

/// The kinds of work kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Work {
    /// Handing what waits to the host (`crate::speech::hand_over`).
    HandOver,
    /// Running the waiting controls (`crate::control_queue::drain`).
    Drain,
}

impl Work {
    pub(super) fn name(self) -> &'static str {
        match self {
            Work::HandOver => "hand-over",
            Work::Drain => "drain",
        }
    }

    /// The least of how long each kind may be under way.
    pub(super) fn soonest_stuck() -> Duration {
        Work::HandOver.longest().min(Work::Drain.longest())
    }

    /// How long one may be under way before it is told as stuck: what its
    /// job allows a run (`crate::lifecycle::retry`, `crate::control_queue`)
    /// and some more. A drill may ask for less (`FASTCTX_LAB_SLOW_AT`,
    /// `owner-stuck`).
    fn longest(self) -> Duration {
        if let Some(asked) = fastctx_platform::lab::slow_at("owner-stuck") {
            return asked;
        }
        match self {
            Work::HandOver => Duration::from_secs(15 * 60),
            Work::Drain => Duration::from_secs(50 * 60),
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
        let under = self.under.lock_spared();
        [Work::HandOver, Work::Drain].into_iter().any(|work| under.contains_key(&(id.clone(), work)))
    }

    /// The work of `id` under way past the longest it may take.
    pub(super) fn stuck(&self, id: &ResidentId) -> Vec<Stuck> {
        let under = self.under.lock_spared();
        let mut stuck = Vec::new();
        for work in [Work::HandOver, Work::Drain] {
            for (mark, since) in under.get(&(id.clone(), work)).into_iter().flatten() {
                if since.elapsed() > work.longest() {
                    stuck.push(Stuck { work, mark: *mark, since: *since });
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
