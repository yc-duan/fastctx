//! What a machine's node holds its own work to, and how it came out
//! (`fastctx doctor checks`): the faults it outlived, the rules its work
//! broke, and each comparison of one fact kept in two places. On a machine
//! that goes as designed every count but the vendor's is zero; how near a
//! reckoned week came to what the vendor read is a measure, not a rule.
//!
//! Counts run from when the machine began keeping them, across restarts of
//! its node; a node that stopped without warning loses at most its last ten
//! minutes of them.

use crate::readings::Violation;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Of the latest findings and disagreements, how many are told.
pub const LATEST: usize = 20;
/// Of the logins of a machine, how many are told.
pub const LOGINS: usize = 64;

/// One machine's checks. A field a node does not tell is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Checks {
    /// The release the node runs.
    pub version: String,
    /// When the node's process started.
    pub started: Option<Timestamp>,
    /// When the counts below began, but for those of the files they come
    /// from, which say their own.
    pub since: Option<Timestamp>,
    pub faults: Faults,
    /// Each kind of rule broken, with how many times, at every place
    /// (`fastctx doctor readings` tells the places of this process).
    pub broken: BTreeMap<String, u64>,
    /// Where a conversation's gate was held over a wait outside the process
    /// that the code does not say it holds through: whoever needs the gate
    /// waits on that too. The most frequent first.
    pub held_outside: Vec<Violation>,
    /// Waits outside held through a gate by design, by what the code says
    /// it holds them for (`doing::held_through`).
    pub held_through: BTreeMap<String, u64>,
    pub start: StartChecks,
    pub owners: OwnerChecks,
    /// Each Claude Code login's ledger here.
    pub logins: Vec<LoginChecks>,
}

/// Faults the node outlived.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Faults {
    /// Tasks that stopped on a fault.
    pub tasks: u64,
    /// Of the tasks that serve for as long as the process runs, those lost
    /// to a fault, and those made again after one.
    pub lost: u64,
    pub restarted: u64,
    /// Locks found left by a holder that panicked.
    pub locks_left: u64,
}

/// The node's start stopping on a fault (`start-faults.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartChecks {
    pub since: Option<Timestamp>,
    /// Starts that stopped on a fault, and of them those after which the
    /// process stayed up with what its start left undone.
    pub faults: u64,
    pub stayed: u64,
    pub latest: Option<Timestamp>,
}

/// What the owners of conversations looked at and found
/// (`owner-checks.json`): each finding is work that waited with nothing set
/// to do it, or state that stood otherwise than it was reckoned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnerChecks {
    pub since: Option<Timestamp>,
    pub looks: u64,
    /// Findings, by the law they were of.
    pub found: BTreeMap<String, u64>,
    /// The latest, the oldest first.
    pub latest: Vec<Finding>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub at: Timestamp,
    pub conversation: String,
    pub law: String,
}

/// One Claude Code login's comparisons.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoginChecks {
    /// The login's folder as this machine writes it, or its ledger's name
    /// where the folder is no longer among the logins.
    pub login: String,
    /// Its week as reckoned against each reading the vendor gave of it
    /// (`checks.json`), in tenths of a point: near is within one point,
    /// within is within two.
    pub vendor: Option<Tally>,
    /// What its record told of its Fable against its usage read whole
    /// (`told-checks.json`), in points of the line: near is within one,
    /// within is within two. Both are reckoned from the same charges, so
    /// every comparison is within.
    pub fable: Option<Tally>,
    /// The same of each account's part of the week, in thousandths of the
    /// week's figure: near is within two, within is within ten.
    pub shares: Option<Tally>,
}

/// Comparisons of one fact kept two ways.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    pub since: Option<Timestamp>,
    pub compared: u64,
    pub near: u64,
    pub within: u64,
    /// The latest further apart than within: when, what one way said and
    /// what the other did; the oldest first.
    pub apart: Vec<(Timestamp, u32, u32)>,
}

impl Tally {
    /// Comparisons further apart than within.
    pub fn beyond(&self) -> u64 {
        self.compared.saturating_sub(self.within)
    }
}
