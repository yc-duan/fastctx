//! A limited compatibility read for older conversations missing the
//! settled outcome in their live status. It grants no additional access.

use super::{MachineSince, SinceKind, WorldSince};
use crate::access::{HubId, Written};
use crate::residents::LAST_SAID_CHARS;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub hub: Option<HubId>,
    pub machines: BTreeSet<Written>,
}

impl Recent {
    pub fn includes(&self, hub: Option<&HubId>, machine: &Written) -> bool {
        if let (Some(wanted), Some(found)) = (&self.hub, hub)
            && wanted != found
        {
            return false;
        }
        self.machines.contains(machine)
            || (machine.hub.is_some() && self.hub.is_some() && self.machines.contains(&Written::from(&machine.name)))
    }

    /// Keep the last result of each conversation. Full reports and CLI
    /// queries do not pass through this projection.
    pub fn project(&self, mut answer: WorldSince) -> WorldSince {
        answer.undated.clear();
        answer.machines.retain(|entry| {
            let observation = match entry {
                MachineSince::Answered { observation, .. }
                | MachineSince::Offline { observation, .. }
                | MachineSince::NoAnswer { observation, .. } => observation,
            };
            match observation {
                Some(seen) => self.includes(Some(&seen.source.hub), &seen.source.written),
                None => self.includes(None, &Written::from(entry.machine())),
            }
        });
        let mut seen = HashSet::new();
        answer.events.reverse();
        answer.events.retain_mut(|event| {
            let SinceKind::TurnEnded { resident, end, readers, .. } = &mut event.what else { return false };
            let wanted = match &event.source {
                Some(source) => self.includes(Some(&source.hub), &source.written),
                None => self.includes(event.hub.as_ref(), &Written::from(&resident.machine)),
            };
            if !wanted || !seen.insert((event.hub.clone(), resident.clone())) {
                return false;
            }
            for line in [&mut end.last_message, &mut end.reason].into_iter().flatten() {
                if let Some((cut, _)) = line.char_indices().nth(LAST_SAID_CHARS) {
                    line.truncate(cut);
                    line.push('…');
                }
            }
            end.error = None;
            end.facts = None;
            *readers = None;
            event.sources.clear();
            true
        });
        answer.events.reverse();
        answer
    }
}
