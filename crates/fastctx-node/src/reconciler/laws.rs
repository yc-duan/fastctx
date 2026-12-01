//! What must hold of a conversation whatever became of the asking: work
//! that could be done now has something set to do it.
//!
//! Each law is the condition its own job goes on by, read from outside the
//! job: handing over runs again for as long as words wait that may go in
//! (`lifecycle::retry`), and a drain is asked for whenever a control could
//! begin (`control_queue`). So work that could be done with nothing set to
//! do it is not a state the conversation passes through; seen to last, the
//! asking was lost, and it is asked for again.

use crate::Node;
use fastctx_platform::readings::{Counter, counter};
use fastctx_platform::sync::Mutex;
use fastctx_types::ResidentId;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// How long until a reconciler looks again while something waits.
pub(super) const LOOKS_AGAIN: Duration = Duration::from_secs(5);
/// How long work that could be done waits with nothing set to do it before
/// it is asked for: longer than any asking takes to be set.
const UNSET_FOR: Duration = Duration::from_secs(10);
/// The longest wait between two askings for the same work.
const ASKS_AGAIN_AT_MOST: Duration = Duration::from_secs(300);

static WORDS: LazyLock<&'static Counter> = LazyLock::new(|| counter("reconciler.asked_again.hand-over"));
static CONTROLS: LazyLock<&'static Counter> = LazyLock::new(|| counter("reconciler.asked_again.controls"));
static STUCK: LazyLock<&'static Counter> = LazyLock::new(|| counter("reconciler.stuck"));

/// The laws of one conversation, as its reconciler last saw them.
#[derive(Default)]
pub(super) struct Laws {
    words: Watch,
    controls: Watch,
}

/// One piece of work that could be done, watched from when it was first
/// seen with nothing set to do it.
#[derive(Default)]
struct Watch {
    item: Option<String>,
    /// When it was first seen so, or last asked for.
    from: Option<Instant>,
    /// How long from then until it is asked for.
    wait: Duration,
    asked: bool,
}

/// What a look at one law comes to.
enum Seen {
    Holds,
    /// Asked for now; whether for the first time.
    Ask {
        first: bool,
    },
}

impl Watch {
    /// Takes in what could be done now, if anything, and whether something
    /// is set to do it.
    fn see(&mut self, waits: Option<String>, set: bool) -> Seen {
        let now = Instant::now();
        let Some(item) = waits else {
            *self = Self::default();
            return Seen::Holds;
        };
        if set || self.item.as_ref() != Some(&item) {
            *self = Self { item: Some(item), from: Some(now), wait: UNSET_FOR, asked: false };
            return Seen::Holds;
        }
        if self.from.is_some_and(|from| now.duration_since(from) < self.wait) {
            return Seen::Holds;
        }
        let first = !self.asked;
        self.asked = true;
        self.from = Some(now);
        self.wait = (self.wait * 2).min(ASKS_AGAIN_AT_MOST);
        Seen::Ask { first }
    }
}

impl Laws {
    /// Whether something waits that the reconciler looks at again by itself.
    pub(super) fn open(&self) -> bool {
        self.words.item.is_some() || self.controls.item.is_some()
    }

    /// Looks at the conversation and asks for what nothing is set to do;
    /// `told` holds the marks of the work already told as stuck.
    pub(super) async fn look(&mut self, node: &Arc<Node>, id: &ResidentId, told: &Mutex<HashSet<u64>>) {
        let ledger = node.earlier.reconciler_ledger().then_some(&node.reconcilers.ledger);
        if let Some(ledger) = ledger {
            stuck(node, id, ledger, told);
        }
        // One that takes nothing more, or is being deleted, has nothing to
        // hand over and nothing to drain.
        let taking = matches!(node.residents.takes(id), crate::residents::Takes::Now);
        let Some((about, _)) = node.residents.about(id).filter(|_| taking && node.residents.active(id).is_ok()) else {
            (self.words, self.controls) = (Watch::default(), Watch::default());
            return;
        };
        // Work under way where it is done is set to do what waits, whatever
        // path set it going (`super::ledger`).
        let under = |work| ledger.is_some_and(|ledger| ledger.of(id, work));
        let (handing_now, draining_now) = (under(super::Work::HandOver), under(super::Work::Drain));
        // What waits while its life changes waits for that by design: its
        // end tells the reconciler to look again (`super::ledger`).
        let living = ledger.and_then(|ledger| ledger.life(id)).is_some();
        let jobs = &node.durable_jobs;
        // A kind kept in the table has its jobs there, and is not watched.
        let handing = jobs.unkept_set(crate::lifecycle::retry::HANDING, id.as_str());
        if let Some(set) = handing {
            let waits = crate::lifecycle::retry::ready(node, &about).await;
            // Words that wait by design for what is under way to end are set
            // to go in by that end: a long control in its host hands them over
            // as it ends (`control_long`), and a node handing over to its
            // successor leaves them to the successor's start.
            let set = set || node.long_controls.of(id) || node.handoff.yielding() || handing_now || living;
            if let Seen::Ask { first } = self.words.see(waits, set) {
                asked_again(
                    node,
                    id,
                    "hand-over",
                    "words that may go in waited with nothing set to hand them over",
                    first,
                );
                WORDS.add(1);
                crate::lifecycle::retry::ask(node, id);
            }
        }
        if let Some(set) = jobs.unkept_set(crate::control_queue::DRAINING, id.as_str()) {
            let waits = crate::control_queue::startable(node, id).await;
            // A control that waits for its host is begun by the handing over
            // job; words that ride with a turn are handed over without it.
            let set = set || handing.unwrap_or(true) || draining_now || living;
            if let Seen::Ask { first } = self.controls.see(waits, set) {
                asked_again(
                    node,
                    id,
                    "controls",
                    "a control that could begin waited with nothing set to begin it",
                    first,
                );
                CONTROLS.add(1);
                crate::control_queue::ask(node, id);
            }
        }
    }
}

/// Tells, once, each piece of the conversation's work under way past the
/// longest it may take; `told` holds the marks of those told already.
fn stuck(node: &Node, id: &ResidentId, ledger: &super::ledger::Ledger, told: &Mutex<HashSet<u64>>) {
    let stuck = ledger.stuck(id);
    let fresh: Vec<_> = {
        let mut told = told.lock_spared();
        told.retain(|mark| stuck.iter().any(|one| one.mark == *mark));
        stuck.into_iter().filter(|one| told.insert(one.mark)).collect()
    };
    for one in fresh {
        let law = match one.work {
            super::Work::HandOver => "stuck.hand-over",
            super::Work::Drain => "stuck.drain",
            super::Work::Life(_) => "stuck.life",
        };
        node.log.line(format_args!(
            "{id}'s reconciler: {} under way for {} s, longer than it may take",
            one.work.name(),
            one.since.elapsed().as_secs()
        ));
        STUCK.add(1);
        super::counted::found(node, id, law);
    }
}

fn asked_again(node: &Node, id: &ResidentId, law: &'static str, what: &str, first: bool) {
    node.log.line(format_args!("{id}'s reconciler: {what}; asked for{}", if first { "" } else { " again" }));
    if first {
        super::counted::found(node, id, law);
    }
}
