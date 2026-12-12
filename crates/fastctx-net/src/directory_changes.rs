//! Distinguish changes to record inputs from the directory's displayed state.

use std::sync::Arc;

use crate::directory::{Presence, View};

impl View {
    /// Whether authorization or replicated-record consumers need to refresh.
    /// Connection details, displayed state and revision counters have separate consumers.
    /// Every other field remains significant, including fields added in the future.
    pub fn records_changed(&self, previous: &View) -> bool {
        self.changed(previous, false)
    }

    /// Whether connectivity or authority changed. Group labels, notices and
    /// troubles still reach display consumers without waking callers waiting
    /// for a route.
    pub fn ways_changed(&self, previous: &View) -> bool {
        self.changed(previous, true)
    }

    fn changed(&self, previous: &View, presence: bool) -> bool {
        let mut next = self.clone();
        next.revision = previous.revision;
        next.presence = previous.presence;
        next.machine_notices.clone_from(&previous.machine_notices);
        next.troubles.clone_from(&previous.troubles);
        if !presence {
            // None of these changes who may keep a record. The route
            // comparison still sees them, including changes to direct links.
            next.synced.clone_from(&previous.synced);
            next.trial.clone_from(&previous.trial);
            next.forwarders.clone_from(&previous.forwarders);
            next.hub_addresses.clone_from(&previous.hub_addresses);
            next.direct_links = previous.direct_links;
            next.lan_relays = previous.lan_relays;
            next.assist_direct = previous.assist_direct;
            next.background_rate = previous.background_rate;
        }
        for (now, was) in next.directory.members.iter_mut().zip(&previous.directory.members) {
            if now.name == was.name && now != was {
                let now = Arc::make_mut(now);
                if !presence {
                    Presence::of(was).apply(now);
                    now.direct.clone_from(&was.direct);
                    now.relay.clone_from(&was.relay);
                    now.settled = was.settled;
                }
                now.group.clone_from(&was.group);
            }
        }
        next != *previous
    }
}
