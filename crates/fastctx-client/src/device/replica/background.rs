//! A phone with no visible page and only on-demand history need not
//! revisit every old conversation for every new one. Notifications and
//! revocations remain immediate and independent of this download loop.

use super::{Called, REVOKED, Replica, Tier, blocking, listing, pass, standing};
use fastctx_net::{ids::HubId, link::Link};
use std::{
    collections::BTreeSet,
    sync::{Arc, atomic::Ordering},
};

impl Replica {
    /// Delay non-urgent hints until the next regular pass. Returning to
    /// the app never waits for the timer, even if no push was received.
    pub fn set_background(&self, background: bool) {
        if self.background.swap(background, Ordering::AcqRel) && !background {
            let hubs: Vec<_> = self.links.lock().keys().cloned().collect();
            for hub in hubs {
                if self.on_demand(&hub) {
                    self.revisit(&hub);
                } else {
                    self.wake(&hub).notify_one();
                }
            }
        }
    }

    /// A phone may have missed direct updates. Catch up when visible,
    /// without running a new full scan for every change of mobile network.
    pub(crate) fn reachability(&self, link: &Arc<Link>, reconnected: bool) {
        if self.on_demand(link.hub())
            && self.current(link.hub(), link)
            && (reconnected || (!self.background.load(Ordering::Acquire) && self.sources.returned(link)))
        {
            self.revisit(link.hub());
        }
    }

    pub(super) fn revisit(&self, hub: &HubId) {
        self.called.lock().entry(hub.clone()).or_default().revisit = true;
        self.wake(hub).notify_one();
    }

    pub(super) fn quiet(&self, hub: &HubId) -> bool {
        self.background.load(Ordering::Acquire) && self.on_demand(hub)
    }

    pub(super) fn on_demand(&self, hub: &HubId) -> bool {
        self.tier() == Tier::Light && self.selections.lock().get(hub).is_some_and(|s| s.on_demand)
    }

    /// Only a completed full pass can yield the starting position.
    /// Unknown owners, changed access, missing policy or incomplete work
    /// return true, requesting the normal full pass immediately.
    pub(super) async fn pass_background(
        &self,
        hub: &HubId,
        link: &Arc<Link>,
        called: Called,
        cursor: &mut Option<listing::Cursor>,
    ) -> Result<bool, String> {
        let Some(previous) = cursor.take() else { return Ok(true) };
        let key = pass::open(self, hub, link).await?;
        if !self.current(hub, link) || self.called.lock().get(hub).is_some_and(|c| c.whole) {
            return Ok(true);
        }
        let (theirs, device) = (hub.as_str().to_string(), self.device());
        let network = blocking(&self.library, move |lib| lib.join(&theirs, &device, false)).await?;
        let Some(listed) = listing::discover(self, hub, link, &key, &network, Some(&previous)).await? else {
            return Ok(true);
        };
        if listed.cursor.is_none() {
            return Ok(true);
        }
        let mut inspect = called.facts;
        inspect.extend(listed.scopes);
        if !inspect.is_empty() {
            self.select(link, false).await?;
            if !self.on_demand(hub) {
                return Ok(true);
            }
            let theirs = hub.as_str().to_string();
            let owners: BTreeSet<_> = blocking(&self.library, move |lib| lib.feeds_of(&theirs))
                .await?
                .into_iter()
                .map(|mark| mark.owner)
                .collect();
            for scope in inspect {
                let name = scope.clone();
                let Some((holding, owner)) = blocking(&self.library, move |lib| {
                    let Some(held) = lib.held_listing(&name)? else { return Ok(None) };
                    Ok(lib.holding(&name)?.zip(standing::owner_of(&held.description)))
                })
                .await?
                else {
                    return Ok(true);
                };
                if !owners.contains(&owner) {
                    return Ok(true);
                }
                match pass::pull(self, hub, link, &key, &scope, holding).await {
                    Ok(false) => blocking(&self.library, move |lib| lib.pulled(&scope, holding)).await?,
                    Ok(true) => return Ok(true),
                    Err(why) if why.starts_with(REVOKED) => return Ok(true),
                    Err(why) => return Err(why),
                }
            }
        }
        // Advance by the normal feed, never by a new high-water mark:
        // this pass has deliberately not visited the unchanged scopes.
        let more = self.pass_moved(hub, link, called.moved, Some(key)).await?;
        if more || self.select(link, true).await? {
            return Ok(true);
        }
        self.expire(link).await?;
        self.upkeep().await?;
        *cursor = listed.cursor;
        Ok(false)
    }
}
