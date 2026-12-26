//! The continuation of a settled holdings listing is valid only for
//! this follower, its access basis, the hub's epoch and our revocations.

use super::{Replica, blocking, pass::ask};
use fastctx_content::v2::Network;
use fastctx_net::{
    ids::HubId,
    link::{Link, Status},
    sign::PublicKey,
};
use fastctx_types::assets::{self as wire, HoldingsAt, Reply, Request};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct Cursor {
    through: HoldingsAt,
    basis: String,
    epoch: String,
    before: u64,
    started: Instant,
    connected: Option<jiff::Timestamp>,
}

impl Cursor {
    /// A pushed head is only a hint. Direct writers do not replay it
    /// in the hub's change feed if our connection was interrupted.
    pub(super) fn continuous(&self, link: &Link) -> bool {
        matches!(link.status(), Status::Online { since, .. } if self.connected == Some(since))
    }

    // The hub gives every removal and re-signing a new epoch. A complete
    // listing is still a safety net for missed direct-source hints.
    pub(super) fn recent(&self) -> bool {
        self.started.elapsed() < Duration::from_secs(6 * 60 * 60)
    }
}

pub(super) struct Listing {
    pub scopes: BTreeSet<String>,
    pub cursor: Option<Cursor>,
}

/// Verify every descriptor before installing it. An interrupted or
/// inconsistent listing must not advance a feed or publish a cursor.
pub(super) async fn discover(
    replica: &Replica,
    hub: &HubId,
    link: &Arc<Link>,
    key: &PublicKey,
    network: &Network,
    previous: Option<&Cursor>,
) -> Result<Option<Listing>, String> {
    let library = &replica.library;
    let (revoked, device) = (replica.revoked.clone(), replica.device());
    let before = blocking(library, move |lib| revoked.before_listing(lib, &device)).await?;
    if previous.is_some_and(|cursor| cursor.before != before) {
        return Ok(None);
    }
    let started = previous.map_or_else(Instant::now, |c| c.started);
    let connected = match previous {
        Some(cursor) => cursor.connected,
        None => match link.status() {
            Status::Online { since, .. } => Some(since),
            _ => None,
        },
    };
    let mut listed = BTreeSet::new();
    let mut after = previous.map(|c| c.through.clone());
    let mut stamp = previous.map(|c| (c.basis.clone(), c.epoch.clone()));
    let mut unsettled = false;
    loop {
        let Reply::Holdings { scopes, next, through, basis, epoch } =
            ask(replica, link, Request::Holdings { after: after.clone() }).await?
        else {
            return Err("the hub did not list what this device may hold".into());
        };
        let received = (basis, epoch);
        unsettled |= received.0.is_empty() || stamp.as_ref().is_some_and(|initial| initial != &received);
        if unsettled && previous.is_some() {
            return Ok(None);
        }
        stamp.get_or_insert(received);
        for held in scopes {
            if !replica.pins.heard(hub, key, &held.descriptor.fact.0, &held.descriptor.word.0) {
                return Err(format!("the descriptor of {} is not the hub's", held.scope));
            }
            let read: wire::Descriptor =
                serde_json::from_slice(&held.descriptor.fact.0).map_err(|error| error.to_string())?;
            if read.scope != held.scope || read.hub != hub.as_str() {
                return Err(format!("the hub listed another scope than {}", held.scope));
            }
            let (scope, fact, network) = (held.scope.clone(), held.descriptor.fact.0, network.clone());
            let holds = held.holds.join("\n");
            let readers = serde_json::json!({ "of": held.readers,"frozen":held.frozen }).to_string();
            let revoked = replica.revoked.clone();
            let installed = blocking(library, move |lib| {
                let current = lib.held_listing(&scope)?;
                let install = current.as_ref().map(|v| v.description.as_slice()) != Some(fact.as_slice());
                let allow = install
                    || current
                        .as_ref()
                        .is_none_or(|v| v.allowed.as_deref() != Some(&holds) || v.readers.as_deref() != Some(&readers));
                if !allow && !revoked.contains(&scope) {
                    return Ok(true);
                }
                revoked.install(&scope, before, || {
                    if install {
                        lib.install_on(&network, &scope, fact, read.seq as i64)?;
                    }
                    if allow {
                        lib.allow(&scope, &holds, &readers)?;
                    }
                    Ok(())
                })
            })
            .await?;
            if installed {
                listed.insert(held.scope);
            } else {
                replica.call_whole(hub);
                unsettled = true;
            }
        }

        if let Some(next) = next {
            after = Some(next);
        } else {
            after = through.or(after);
            break;
        }
    }
    if unsettled || replica.revoked.revision() != before {
        return Ok(None);
    }
    let cursor = match (after, stamp) {
        (Some(through), Some((basis, epoch))) if !epoch.is_empty() => {
            Some(Cursor { through, basis, epoch, before, started, connected })
        }
        _ => None,
    };
    Ok(Some(Listing { scopes: listed, cursor }))
}
