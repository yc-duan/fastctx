//! Waits this release set a limit to, where the release before waited for as
//! long as they took: a machine whose `earlier-ways.json` asks has them wait
//! so again (`as_before`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static AS_BEFORE: AtomicBool = AtomicBool::new(false);

/// As good as no limit: what a wait set to wait as before is given.
const UNLIMITED: Duration = Duration::from_secs(10 * 365 * 24 * 60 * 60);

/// Has the waits this release set a limit to wait for as long as they take,
/// as before; set once as the process starts.
pub fn as_before(on: bool) {
    AS_BEFORE.store(on, Ordering::Relaxed);
}

/// Whether such waits wait for as long as they take.
pub fn waits_as_before() -> bool {
    AS_BEFORE.load(Ordering::Relaxed)
}

/// How long a wait this release set the limit `within` to may last.
pub fn within(within: Duration) -> Duration {
    if waits_as_before() { UNLIMITED } else { within }
}
