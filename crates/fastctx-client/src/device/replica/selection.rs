//! Device history follows the same account policy as the desktop. An
//! explicit reader can add a copy without opting other devices in.

use super::Replica;
use crate::history_storage::{Selection, essential};
use fastctx_net::{ids::HubId, link::Link};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Default, PartialEq, Eq)]
pub(super) struct Selected {
    legacy: bool,
    pub(super) on_demand: bool,
    paused: BTreeSet<String>,
    full: BTreeSet<String>,
}

impl Replica {
    pub(super) async fn select(&self, link: &Arc<Link>, after_pull: bool) -> Result<bool, String> {
        let hub = link.hub().clone();
        let (library, reading) = (self.library.clone(), link.clone());
        let (chosen, missing) = fastctx_platform::task::blocking(move || {
            let link = reading;
            let view = link.view();
            // Earlier hubs provide only the original light/whole choice.
            // In light mode their timeline window must still be fetched.
            if !view.storage {
                return Ok((Selected { legacy: true, ..Default::default() }, Vec::new()));
            }
            let selection = Selection::inspect(&library, &link)?;
            let on_demand = view.me().is_some_and(|me| {
                !me.logins.is_empty()
                    && me.logins.iter().all(|name| {
                        let Some(account) = view.account(name).filter(|u| !u.locked) else { return false };
                        let opened = account.opened.as_millisecond();
                        if selection.waiting(name.as_str(), opened) {
                            return false;
                        }
                        selection.preference(name.as_str(), opened).is_none_or(|pref| {
                            pref.policy.history_on(&selection.device) == fastctx_types::storage::History::OnDemand
                                && pref.policy.pinned.get(&selection.device).is_none_or(BTreeSet::is_empty)
                        })
                    })
            });
            let mut selected = Selected { on_demand, ..Default::default() };
            let logins: Vec<_> = view.me().into_iter().flat_map(|m| m.logins.iter().cloned()).collect();
            for scope in library.held_scopes().map_err(|e| e.to_string())? {
                if scope.hub.as_deref() != Some(view.hub.as_str())
                    || !fastctx_types::assets::of_conversation(&scope.key)
                {
                    continue;
                }
                let follow = logins.iter().any(|account| {
                    let Some(owner) = view.account(account).filter(|owner| !owner.locked) else { return false };
                    crate::timeline_copy::read_by(&view.directory, &scope, &logins, Some(account))
                        && selection
                            .follows(&library, &scope.key, account.as_str(), owner.opened.as_millisecond())
                            .unwrap_or(false)
                });
                if follow {
                    selected.full.insert(scope.key);
                } else {
                    selected.paused.insert(scope.key);
                }
            }
            Ok::<_, String>((selected, selection.missing()))
        })
        .await?;
        if !self.current(&hub, link) {
            return Err("the link is no longer the one followed".into());
        }
        let updated = {
            let mut held = self.selections.lock();
            let updated = held.get(&hub) != Some(&chosen);
            held.insert(hub.clone(), chosen);
            updated
        };
        // Fetch only the signed preferences item, even on a light device.
        // Pull changes first so a superseded object cannot block its successor.
        if after_pull && !missing.is_empty() {
            for (scope, object) in missing {
                if let Err(why) = super::objects::fetch_now(self, &hub, link, &scope, object).await {
                    self.call_whole(&hub);
                    return Err(why);
                }
            }
            return Ok(true);
        }
        Ok(updated)
    }

    pub(super) fn paused(&self, hub: &HubId) -> Vec<String> {
        self.selections.lock().get(hub).map(|s| s.paused.iter().cloned().collect()).unwrap_or_default()
    }

    pub(crate) fn skips(&self, hub: &HubId, scope: &str, stream: &str) -> bool {
        fastctx_types::assets::of_conversation(scope)
            && !essential(stream)
            && self
                .selections
                .lock()
                .get(hub)
                .is_none_or(|selection| !selection.legacy && !selection.full.contains(scope))
    }

    pub(super) fn object_limit(&self, hub: &HubId) -> u64 {
        if self.selections.lock().get(hub).is_some_and(|s| !s.full.is_empty()) {
            fastctx_types::asset_peers::OBJECT_BYTES
        } else {
            super::tiers::fetched_at_most(self.tier())
        }
    }

    pub(crate) fn can_follow(&self, hub: &HubId, name: &fastctx_types::MachineName) -> bool {
        self.sources.supports(hub, name)
    }
}
