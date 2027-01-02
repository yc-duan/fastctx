//! Presentation-only links for assignments split across login transfers.
//! The on-disk origin and the ledger evidence of who asked do not change.

use super::{MachineWho, ResidentNow, WorldWho};
use crate::{
    Address, MachineName,
    access::{Acting, HubId},
    residents::Origin,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormerHosts {
    pub hub: HubId,
    pub names: Vec<MachineName>,
}

fn visible_on(row: &ResidentNow, hub: &HubId) -> bool {
    row.source.as_ref().is_none_or(|source| source.hub == *hub)
        && match &row.about.acting {
            Acting::Here => true,
            Acting::Accounts { accounts } => accounts.iter().any(|a| a.hub == *hub),
        }
}

impl WorldWho {
    /// Only the current, unambiguous, visible parent can take its old
    /// place in this listing. File-only routes are not included.
    pub fn join_assignments(&mut self) {
        let mut parents: BTreeMap<Address, Option<(MachineName, HubId)>> = BTreeMap::new();
        let shown = || {
            self.machines
                .iter()
                .filter_map(|machine| match machine {
                    MachineWho::Answered { reply, .. } => Some(&reply.residents),
                    _ => None,
                })
                .flatten()
        };
        for row in shown() {
            let Some(prior) = &row.former_hosts else { continue };
            if !matches!(row.about.origin, Origin::User) || !visible_on(row, &prior.hub) {
                continue;
            }
            for name in &prior.names {
                let before = Address { machine: name.clone(), resident: row.about.id.clone() };
                let here = (row.about.machine.clone(), prior.hub.clone());
                parents
                    .entry(before)
                    .and_modify(|entry| {
                        if entry.as_ref() != Some(&here) {
                            *entry = None;
                        }
                    })
                    .or_insert(Some(here));
            }
        }
        if parents.is_empty() {
            return;
        }
        // An occupied address, even in another network, cannot be
        // interpreted as an unqualified old pointer in this view.
        for row in shown() {
            parents.remove(&Address { machine: row.about.machine.clone(), resident: row.about.id.clone() });
        }
        for machine in &mut self.machines {
            let MachineWho::Answered { reply, .. } = machine else { continue };
            for row in &mut reply.residents {
                let Origin::Colleague { asked_by, .. } = &row.about.origin else { continue };
                let Some(Some((name, hub))) = parents.get(asked_by) else { continue };
                if visible_on(row, hub)
                    && let Origin::Colleague { asked_by, .. } = &mut row.about.origin
                {
                    asked_by.machine = name.clone();
                }
            }
        }
    }
}
