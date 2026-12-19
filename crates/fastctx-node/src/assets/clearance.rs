//! Admit a new holder only after a full pass at the requested revision.
//! A local reader can finish without a directory change. Report such a
//! delay to the driver's retry loop, as the next periodic pass may be
//! minutes away. Another network or an unresolved write needs user action.

use super::{Assets, Proposal, session::blocking};
use crate::Node;
use fastctx_content::v2::Unrooted;
use fastctx_net::link::Link;
use fastctx_types::access::HubId;
use fastctx_types::assets::{self as wire, Reply, Request};
use std::sync::Arc;

/// The holding revision this machine's shares wait at, by the hub's view.
pub(super) fn waiting_revision(link: &Link) -> Option<u64> {
    let view = link.view();
    let me = link.name();
    let me = view.directory.canonical(&me).clone();
    view.directory.shares.iter().filter(|share| share.machine == me).filter_map(|share| share.pending).max()
}

/// The hub verifies that the attestation still covers the waiting shares.
pub(super) async fn cleared(
    node: &Arc<Node>,
    assets: &Assets,
    hub: &HubId,
    link: &Arc<Link>,
    revision: u64,
) -> Result<(), String> {
    let me = link.name();
    let view = link.view();
    let me = view.directory.canonical(&me).clone();
    // What was said is the revision and who waited at it: a new share at a
    // revision said before is said again.
    let waiting: Vec<String> = view
        .directory
        .shares
        .iter()
        .filter(|share| share.machine == me && share.pending.is_some())
        .map(|share| share.account.to_string())
        .collect();
    let said = (revision, waiting);
    if assets.cleared.lock().get(hub) == Some(&said) {
        return Ok(());
    }
    if !crate::replicas::cleanup::started(node) {
        return Err("record cleanup has not started yet".into());
    }
    if let Some(why) = elsewhere(assets, hub).await? {
        node.log.line(format_args!("whole access to this machine through {hub} waits: {why}"));
        return Ok(());
    }

    // Keep new work stores out until the hub acknowledges the clearance.
    // In-memory timeline windows can be rebuilt from their seams.
    let _held_off = crate::timeline::spill::hold_off();
    crate::timeline::forget_windows();
    if crate::timeline::spill::kept() > 0 {
        return Err("a reading is kept on disk".into());
    }
    // New viewers cannot reuse an old cut. The last reader releases it.
    crate::cut_history::advance();
    node.cut_histories.clear();
    let world = node.world.path().to_path_buf();
    let clear = fastctx_platform::task::spawn_blocking(move || crate::cut_history::cleared(&world))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("removing histories cut for viewers: {error}"))?;
    if !clear {
        return Err("a history cut for a viewer is still read".into());
    }
    let left = assets.spill_dir();
    fastctx_platform::task::blocking(move || crate::timeline::spill::clear(&left))
        .await
        .map_err(|error| format!("removing what a reading kept on disk: {error}"))?;
    crate::replicas::publication::prune(node).await?;
    let root = node.root.clone();
    fastctx_platform::task::blocking(move || fastctx_client::cache::Cache::under(&root)?.clear_last_pages())
        .await
        .map_err(|error| format!("clearing cached timeline pages: {error}"))?;
    // No object fetched off the passes is put from here until this ends, and
    // none asked for before it is kept after it (`objects::asked`): what
    // was cleared does not come back behind the word that it is.
    let _clearing = assets.clearing.write().await;
    assets.cleared_times.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    // What ended is purged whole, and the objects only it held go now, not
    // after the grace: the new holder finds none of it on the disk.
    let library = &assets.library;
    for _ in 0..100_000 {
        if !blocking(library, |library| library.purging()).await? {
            break;
        }
        blocking(library, |library| library.purge()).await?;
    }
    if blocking(library, |library| library.purging()).await? {
        return Err("purging ended holdings is still in progress".into());
    }
    match blocking(library, |library| library.clear_unrooted()).await? {
        Some(Unrooted::Refused(count)) => {
            node.log.line(format_args!("whole access to this machine through {hub} waits: {count} refused write(s) kept for their user, who sends them again or drops them"));
            return Ok(());
        }
        Some(Unrooted::InUse) => return Err("unreferenced objects are still in use".into()),
        None => {}
    }
    if crate::attachments::kept_here::passing(node) {
        return Err("an attachment is being read".into());
    }
    // Said only if, after all that, still nothing of another network's is
    // here and no other network came meanwhile.
    if elsewhere(assets, hub).await?.is_some() || waiting_revision(link) != Some(revision) {
        return Ok(());
    }
    let proof = assets.sign_cleared(me.as_str(), revision);
    let Reply::Cleared { activated } = link.assets(Request::Cleared { revision, proof: proof.into() }).await? else {
        return Err("the hub did not take this machine's word that it cleared".into());
    };
    assets.cleared.lock().insert(hub.clone(), said);
    if activated > 0 {
        node.log.line(format_args!("cleared for {activated} share(s) of this machine; they are in force now"));
    }
    Ok(())
}

/// What of another hub's this machine has, if anything: a driver for it, a
/// scope it described still held here, or one this machine began for it.
async fn elsewhere(assets: &Assets, hub: &HubId) -> Result<Option<String>, String> {
    if assets.drivers.lock().keys().any(|other| other != hub) {
        return Ok(Some("this machine is on another network as well".into()));
    }
    let library = &assets.library;
    for (scope, descriptor) in blocking(library, |library| library.described_scopes()).await? {
        let theirs = serde_json::from_slice::<wire::Descriptor>(&descriptor)
            .map_or(true, |descriptor| descriptor.hub != hub.as_str());
        if !theirs {
            continue;
        }
        let key = scope.clone();
        if blocking(library, move |library| library.holding(&key)).await?.is_some() {
            return Ok(Some(format!("it holds {scope}, another network's")));
        }
    }
    for (scope, proposal) in blocking(library, |library| library.provisionals()).await? {
        let theirs = proposal
            .as_deref()
            .and_then(|proposal| serde_json::from_slice::<Proposal>(proposal).ok())
            .is_none_or(|proposal| proposal.hub != hub.as_str());
        if theirs {
            return Ok(Some(format!("it began {scope} for another network")));
        }
    }
    Ok(None)
}
