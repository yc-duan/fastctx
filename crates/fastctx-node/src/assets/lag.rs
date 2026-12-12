//! What the hub was observed to have ahead of this node, timed locally.
//! The age of a hub's last write says nothing about when we fell behind.
use fastctx_platform::sync::Mutex;
use fastctx_types::access::HubId;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Two ordinary passes allow a missed notification and a retry. A
/// generation change starts a new comparison, as does rejoining a hub.
const GRACE: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub(crate) struct Lag {
    behind: Mutex<HashMap<(HubId, String), (String, Instant)>>,
}

impl Lag {
    pub(super) fn observe(&self, hub: &HubId, owner: &str, generation: &str, top: u64, here: Option<(&str, u64)>) {
        if generation.is_empty() || top == 0 || here.is_some_and(|(known, at)| known == generation && at >= top) {
            self.caught_up(hub, owner);
            return;
        }
        self.behind
            .lock()
            .entry((hub.clone(), owner.to_string()))
            .and_modify(|(seen, since)| {
                if seen != generation {
                    *seen = generation.to_string();
                    *since = Instant::now();
                }
            })
            .or_insert_with(|| (generation.to_string(), Instant::now()));
    }

    pub(super) fn caught_up(&self, hub: &HubId, owner: &str) {
        self.behind.lock().remove(&(hub.clone(), owner.to_string()));
    }

    pub(super) fn forget(&self, hub: &HubId) {
        self.behind.lock().retain(|(of, _), _| of != hub);
    }

    pub(crate) fn count(&self) -> u64 {
        let count = self.behind.lock().values().filter(|(_, since)| since.elapsed() >= GRACE).count();
        fastctx_platform::readings::gauge(fastctx_types::checks::LAGGING_LIBRARIES).set(count as i64);
        count as u64
    }
}
