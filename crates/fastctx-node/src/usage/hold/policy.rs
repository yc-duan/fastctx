//! The directory facts used to decide whether this computer enforces
//! assistance limits. Changes to unrelated machines need no ledger reads.

use crate::Node;
use fastctx_net::directory::Assist;
use fastctx_types::{access::HubId, risk::Subject};
use jiff::Timestamp;
use std::{collections::BTreeMap, sync::Arc};

#[derive(PartialEq, Eq)]
pub(super) struct Policy {
    limits: BTreeMap<HubId, Vec<Arc<Assist>>>,
    openings: Vec<Option<Timestamp>>,
}

impl Policy {
    pub(super) fn read(node: &Node) -> Self {
        let mut limits = BTreeMap::new();
        let now = Timestamp::now();
        for link in node.links() {
            let view = link.view();
            let Some(me) = view.me() else { continue };
            let rows: Vec<_> = view
                .assists
                .iter()
                .filter(|row| {
                    row.machine == me.name
                        && row.live(now)
                        && !me.logins.contains(&row.account)
                        && !view.rights(&row.account, &me.name).hands
                })
                .cloned()
                .collect();
            if !rows.is_empty() {
                limits.insert(view.hub.clone(), rows);
            }
        }
        // Conversations from before account generations were recorded
        // still resolve their paused account against the current directory.
        let openings = node
            .risk
            .view()
            .pauses
            .values()
            .filter_map(|pause| {
                let Subject::Account { hub, account, .. } = &pause.state.subject else { return None };
                Some(node.link_of(hub).and_then(|link| link.view().account(account).map(|a| a.opened)))
            })
            .collect();
        Self { limits, openings }
    }
}
