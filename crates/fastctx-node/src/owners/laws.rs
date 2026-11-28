//! What must hold of a conversation whatever became of the asking: work
//! that could be done now has something set to do it.
//!
//! Each law is the condition its own job goes on by, read from outside the
//! job: handing over runs again for as long as words wait that may go in
//! (`lifecycle::retry`), a drain is asked for whenever a control could
//! begin (`control_queue`), and a build of the timeline whenever the history
//! it is brought to moved (`timeline::tail`). So work that could be done
//! with nothing set to do it is not a state the conversation passes
//! through; seen to last, the asking was lost, and it is asked for again.

use crate::Node;
use fastctx_platform::readings::{Counter, counter};
use fastctx_types::ResidentId;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// How long until an owner looks again while something waits.
pub(super) const LOOKS_AGAIN: Duration = Duration::from_secs(5);
/// How long work that could be done waits with nothing set to do it before
/// it is asked for: longer than any asking takes to be set.
const UNSET_FOR: Duration = Duration::from_secs(10);
/// The longest wait between two askings for the same work.
const ASKS_AGAIN_AT_MOST: Duration = Duration::from_secs(300);

static WORDS: LazyLock<&'static Counter> = LazyLock::new(|| counter("owner.asked_again.hand-over"));
static CONTROLS: LazyLock<&'static Counter> = LazyLock::new(|| counter("owner.asked_again.controls"));
static TIMELINE: LazyLock<&'static Counter> = LazyLock::new(|| counter("owner.asked_again.timeline"));

/// The laws of one conversation, as its owner last saw them.
#[derive(Default)]
pub(super) struct Laws {
    words: Watch,
    controls: Watch,
    timeline: Watch,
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
    /// Whether something waits that the owner looks at again by itself.
    pub(super) fn open(&self) -> bool {
        self.words.item.is_some() || self.controls.item.is_some() || self.timeline.item.is_some()
    }

    /// Looks at the conversation and asks for what nothing is set to do.
    pub(super) async fn look(&mut self, node: &Arc<Node>, id: &ResidentId) {
        // One that takes nothing more, or is being deleted, has nothing to
        // hand over and nothing to drain.
        let taking = matches!(node.residents.takes(id), crate::residents::Takes::Now);
        let Some((about, _)) = node.residents.about(id).filter(|_| taking && node.residents.active(id).is_ok()) else {
            *self = Self::default();
            return;
        };
        let jobs = &node.durable_jobs;
        // A kind kept in the table has its jobs there, and is not watched.
        let handing = jobs.unkept_set(crate::lifecycle::retry::HANDING, id.as_str());
        if let Some(set) = handing {
            let waits = crate::lifecycle::retry::ready(node, &about).await;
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
            // A control that waits for its host is begun by the handing over.
            if let Seen::Ask { first } = self.controls.see(waits, set || handing.unwrap_or(true)) {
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
        // The history moved past the version its timeline was brought to,
        // its item; the build that brings it there is set to run, or runs.
        if let Some(set) = jobs.unkept_set(crate::timeline::BUILDING, id.as_str()) {
            let waits = crate::timeline::behind(node, id).await;
            if let Seen::Ask { first } = self.timeline.see(waits, set) {
                asked_again(
                    node,
                    id,
                    "timeline",
                    "a history its timeline was not brought to waited with no build set",
                    first,
                );
                TIMELINE.add(1);
                crate::timeline::ask_history(node, id);
            }
        }
    }
}

fn asked_again(node: &Node, id: &ResidentId, law: &'static str, what: &str, first: bool) {
    node.log.line(format_args!("{id}'s owner: {what}; asked for{}", if first { "" } else { " again" }));
    if first {
        super::counted::found(node, id, law);
    }
}
