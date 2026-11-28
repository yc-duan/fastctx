//! Whether the node goes on where the task that starts its work stopped on
//! a fault (`fastctx_platform::task::spawn_vital`). The process ends there,
//! for its service to start it anew; but a fault the start meets every time
//! would have it end and start again for ever. Each such fault is noted in
//! the World's directory (`start-faults.json`), and the third within ten
//! minutes keeps the process up with what its start left undone, as earlier
//! releases did; so does a machine that asks for the earlier way.

use fastctx_platform::Permissions;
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
}

/// What decides, when the start stops on a fault, whether the process stays;
/// `earlier` where the machine asks for the earlier way.
pub(crate) fn stays(world: WorldDir, earlier: bool) -> impl FnOnce(&str) -> bool + Send + 'static {
    move |_fault| {
        let now = Timestamp::now();
        let path = world.path().join(FILE);
        let mut noted: Noted = fastctx_platform::disk::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        noted.at.retain(|at| now.duration_since(*at) < WITHIN);
        noted.at.push(now);
        if let Ok(bytes) = serde_json::to_vec(&noted) {
            let _ = fastctx_platform::publish(&path, &bytes, Permissions::Private);
        }
        earlier || noted.at.len() >= KEPT_UP_AT
    }
}
