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

/// A current check among `broken`, omitted at zero. Unlike event counts,
/// the number of lagging libraries is never added across processes.
pub const LAGGING_LIBRARIES: &str = "sync.libraries_behind_10m";

/// Of the latest findings and disagreements, how many are told.
pub const LATEST: usize = 20;
/// Of the logins of a machine, how many are told.
pub const LOGINS: usize = 64;
/// Of the days a machine measured its work, how many are told.
pub const DAYS: usize = 7;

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
    #[serde(rename = "owners")]
    pub reconcilers: ReconcilerChecks,
    /// Each Claude Code login's ledger here.
    pub logins: Vec<LoginChecks>,
    /// The upper bounds of the buckets of every `Spread` in `days`, in
    /// microseconds; the last takes the rest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bounds_us: Vec<u64>,
    /// What the node measured of its own work, a day at a time, the latest
    /// last; at most `DAYS`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<Day>,
}

/// What a node measured of its own work over one day in UTC, added up over
/// every process that ran in it: how long each kind of lock was held, what
/// each database wrote and read, which work wrote most and how often it
/// waited for the disk, and how much content it made. Measures, not rules:
/// a process that ends without warning loses its last ten minutes, and what
/// came in the ten minutes before midnight may fall in the next day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// `YYYY-MM-DD`.
    pub day: String,
    /// The holds of each kind of lock, by its name; `shared` is every lock
    /// over many units together.
    pub holds: BTreeMap<String, Spread>,
    /// Waits outside held through a gate by design, by what the code says it
    /// holds them for.
    pub held_through: BTreeMap<String, u64>,
    /// Each database, by the name of its file.
    pub databases: BTreeMap<String, Database>,
    /// The kinds of work that wrote the databases most, the most first, and
    /// the rest together as `other`.
    pub writers: Vec<Writer>,
    /// Bytes of content made: frames of the conversations' records, and the
    /// objects they keep.
    pub frame_bytes: u64,
    pub object_bytes: u64,
    /// The conversations' reconcilers' counts and timings, by name.
    pub owner_counts: BTreeMap<String, u64>,
    pub owner_times: BTreeMap<String, Spread>,
}

/// The times of one thing: how many, their sum, the longest, and how many
/// fell in each bucket of `Checks::bounds_us`; no buckets where times kept
/// in buckets of another shape were added in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spread {
    pub count: u64,
    pub sum_us: u64,
    pub max_us: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buckets: Vec<u64>,
}

impl Spread {
    /// Adds the times of `other`.
    pub fn add(&mut self, other: &Spread) {
        if other.count == 0 {
            return;
        }
        if self.count == 0 {
            self.buckets.clone_from(&other.buckets);
        } else if self.buckets.len() == other.buckets.len() {
            for (mine, more) in self.buckets.iter_mut().zip(&other.buckets) {
                *mine += more;
            }
        } else {
            self.buckets.clear();
        }
        self.count += other.count;
        self.sum_us += other.sum_us;
        self.max_us = self.max_us.max(other.max_us);
    }

    /// The upper bound of the bucket in which `share` of the times falls,
    /// never past the longest; none where the buckets are not kept.
    pub fn percentile(&self, bounds_us: &[u64], share: f64) -> Option<u64> {
        (!self.buckets.is_empty() && self.buckets.len() == bounds_us.len())
            .then(|| crate::readings::percentile(bounds_us, &self.buckets, self.max_us, share))
    }
}

/// One database's work over a day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Database {
    /// Operations of SQL on its writer, and the commits they went in.
    pub writes: u64,
    pub commits: u64,
    /// Each commit, its flush to disk included.
    pub commit: Spread,
    /// Pages its commits added to its log, and pages its reads and its
    /// writer took from its files.
    pub log_pages: u64,
    pub read_pages: u64,
    /// The bytes of one of its pages.
    pub page_bytes: u64,
    /// Rows changed, by table.
    pub rows: BTreeMap<String, u64>,
}

/// One kind of work's writes of the databases over a day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Writer {
    /// A kind of call, or where a task that worked for no call began.
    pub what: String,
    pub writes: u64,
    /// Of its writes, those that waited for the disk to have them.
    pub disk_waits: u64,
    /// Its time on task threads and blocking, in microseconds, and the bytes
    /// it read from files.
    pub task_us: u64,
    pub blocking_us: u64,
    pub read_bytes: u64,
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
    /// Days of a usage ledger whose index beside it held other than their
    /// files (`usage.day_index.differed`): the index was put aside.
    pub usage_index_differed: u64,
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

/// What the reconcilers of conversations looked at and found
/// (`reconciler-checks.json`): each finding is work that waited with nothing set
/// to do it, or state that stood otherwise than it was reckoned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReconcilerChecks {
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
