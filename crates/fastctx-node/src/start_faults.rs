//! Whether the node goes on where the task that starts its work stopped on
//! a fault (`fastctx_platform::task::spawn_vital`). The process ends there,
//! for its service to start it anew; but a fault the start meets every time
//! would have it end and start again for ever. Each such fault is noted in
//! the World's directory (`start-faults.json`), and the third within ten
//! minutes keeps the process up with what its start left undone, as earlier
//! releases did; so does a machine that asks for the earlier way. Every such
//! fault is counted too, for the node's checks (`crate::checks`).

use fastctx_platform::Permissions;
use fastctx_types::checks::StartChecks;
use fastctx_types::layout::WorldDir;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

const FILE: &str = "start-faults.json";
/// The faults within this long of each other that keep the process up.
const WITHIN: SignedDuration = SignedDuration::from_mins(10);
/// How many faults within `WITHIN`, this one with them, keep it up.
const KEPT_UP_AT: usize = 3;

#[derive(Default, Serialize, Deserialize)]
struct Noted {
    /// When the start stopped on a fault, within the last `WITHIN`.
    at: Vec<Timestamp>,
    /// Every such fault since counting began, those after which the process
    /// stayed up, and the latest.
    #[serde(default)]
    since: Option<Timestamp>,
    #[serde(default)]
    faults: u64,
    #[serde(default)]
    stayed: u64,
    #[serde(default)]
    latest: Option<Timestamp>,
}

/// What decides, when the start stops on a fault, whether the process stays;
/// `earlier` where the machine asks for the earlier way. A count that could
/// not be read or kept bounds no starts: the process stays then too, as one
/// that ended would start again from the same count for ever.
pub(crate) fn stays(world: WorldDir, earlier: bool) -> impl FnOnce(&str) -> bool + Send + 'static {
    move |_fault| {
        let now = Timestamp::now();
        let path = world.path().join(FILE);
        let (mut noted, read): (Noted, bool) = match fastctx_platform::disk::read(&path) {
            Ok(bytes) => (serde_json::from_slice(&bytes).unwrap_or_default(), true),
            Err(error) => (Noted::default(), error.kind() == std::io::ErrorKind::NotFound),
        };
        noted.at.retain(|at| now.duration_since(*at) < WITHIN);
        noted.at.push(now);
        let stays = earlier || noted.at.len() >= KEPT_UP_AT;
        noted.since.get_or_insert(now);
        noted.faults += 1;
        noted.stayed += u64::from(stays);
        noted.latest = Some(now);
        let kept = keep(&path, &noted) && read;
        if kept || stays {
            return stays;
        }
        noted.stayed += 1;
        keep(&path, &noted);
        true
    }
}

/// Whether `noted` was written down.
fn keep(path: &std::path::Path, noted: &Noted) -> bool {
    serde_json::to_vec(noted)
        .ok()
        .is_some_and(|bytes| fastctx_platform::publish(path, &bytes, Permissions::Private).is_ok())
}

/// What the file counted, for the node's checks.
pub(crate) fn told(world: &WorldDir) -> StartChecks {
    let noted: Noted = fastctx_platform::disk::read(world.path().join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    StartChecks { since: noted.since, faults: noted.faults, stayed: noted.stayed, latest: noted.latest }
}
