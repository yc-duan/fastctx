//! What a conversation's `now` says, held against what its own records say
//! of the turns that ended (`delivery::terminal`, read apart from the lock
//! `now` is kept under): the owner's shadow of the state it is to hold in
//! the place of that lock. A difference that lasts is counted beside the
//! laws' findings (`counted`) and told in the log, and changes nothing: the
//! state under the lock is the one the World acts on. While every change of
//! `now` follows what was recorded, the differences stay at none; where they
//! do on the machines that run it, the owner can take the state over.
//!
//! Two are held: a turn `now` says runs whose end is on record, as a
//! conversation shown at work after its turn ended; and a turn `now` still
//! owes an answer for whose end is on record, an answer that may never be
//! paid. A conversation said to be busy before its turn has a name is not a
//! difference: a session being started is so.

use crate::Node;
use crate::residents::Takes;
use fastctx_platform::readings::{Counter, counter};
use fastctx_types::ResidentId;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// How long a difference lasts before it is counted: longer than a turn's
/// end takes to reach both its record and `now`.
const LASTS: Duration = Duration::from_secs(15);

static TURN_ENDED: LazyLock<&'static Counter> = LazyLock::new(|| counter("owner.shadow.turn-ended"));
static OWED_ENDED: LazyLock<&'static Counter> = LazyLock::new(|| counter("owner.shadow.owed-ended"));

/// The kinds of difference, as they are counted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `now` says a turn runs whose end is on record.
    TurnEnded,
    /// `now` owes an answer for a turn whose end is on record.
    OwedEnded,
}

impl Kind {
    fn law(self) -> &'static str {
        match self {
            Kind::TurnEnded => "shadow.turn-ended",
            Kind::OwedEnded => "shadow.owed-ended",
        }
    }

    fn said(self, turn: &str) -> String {
        match self {
            Kind::TurnEnded => format!("its state says turn {turn} runs, and the turn's end is on record"),
            Kind::OwedEnded => format!("its state owes the answer of turn {turn}, and the turn's end is on record"),
        }
    }

    fn counter(self) -> &'static Counter {
        match self {
            Kind::TurnEnded => *TURN_ENDED,
            Kind::OwedEnded => *OWED_ENDED,
        }
    }
}

/// One difference, from when it was first seen; counted once.
struct Difference {
    kind: Kind,
    turn: String,
    since: Instant,
    counted: bool,
}

/// The differences of one conversation, as its owner last saw them.
#[derive(Default)]
pub(super) struct Shadow {
    differences: Vec<Difference>,
}

impl Shadow {
    /// Whether a difference waits to be seen again before it is counted.
    pub(super) fn open(&self) -> bool {
        self.differences.iter().any(|difference| !difference.counted)
    }

    /// Holds the conversation's `now` against its records.
    pub(super) async fn look(&mut self, node: &Arc<Node>, id: &ResidentId) {
        let taking = matches!(node.residents.takes(id), Takes::Now) && node.residents.active(id).is_ok();
        let Some(now) = node.residents.now(id).filter(|_| taking) else {
            self.differences.clear();
            return;
        };
        let mut asked: Vec<(Kind, String)> = Vec::new();
        if let Some(turn) = &now.turn {
            asked.push((Kind::TurnEnded, turn.clone()));
        }
        asked.extend(now.owed.keys().map(|turn| (Kind::OwedEnded, turn.clone())));
        if asked.is_empty() {
            self.differences.clear();
            return;
        }
        let directory = node.world.conversation(id);
        let ended = fastctx_platform::task::blocking(move || {
            asked
                .into_iter()
                .filter_map(|(kind, turn)| match crate::delivery::terminal(&directory, &turn) {
                    Ok(Some(_)) => Some(Ok((kind, turn))),
                    Ok(None) => None,
                    Err(error) => Some(Err(error)),
                })
                .collect::<std::io::Result<Vec<_>>>()
        })
        .await;
        // What cannot be read now is looked at again; nothing is counted of it.
        let Ok(ended) = ended else { return };
        self.differences
            .retain(|difference| ended.iter().any(|(kind, turn)| *kind == difference.kind && *turn == difference.turn));
        for (kind, turn) in ended {
            if !self.differences.iter().any(|difference| difference.kind == kind && difference.turn == turn) {
                self.differences.push(Difference { kind, turn, since: Instant::now(), counted: false });
            }
        }
        for difference in self.differences.iter_mut().filter(|difference| !difference.counted) {
            if difference.since.elapsed() < LASTS {
                continue;
            }
            difference.counted = true;
            difference.kind.counter().add(1);
            node.log.line(format_args!(
                "{id}'s owner: {} for {} s",
                difference.kind.said(&difference.turn),
                difference.since.elapsed().as_secs()
            ));
            super::counted::found(node, id, difference.kind.law());
        }
    }
}
