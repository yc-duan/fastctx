//! Upload a live scope at a time. A commit arriving during its upload
//! leaves one more turn for that scope, without queuing another task.
use super::{Assets, direct, driver, session};
use crate::Node;
use fastctx_types::access::HubId;
use std::sync::{Arc, Weak};
use std::time::Duration;

/// Every local writer marks its scope in the library. Timeline production
/// can finish before the draft, attachments, job output or other streams
/// alongside it are written, and those streams can also change alone.
pub(crate) fn start(node: &Arc<Node>) {
    let weak = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || watch(weak.clone()));
}

async fn watch(node: Weak<Node>) {
    let Some(mut moves) = node.upgrade().and_then(|node| node.assets.as_ref().map(|a| a.library.watch_moves())) else {
        return;
    };
    loop {
        moves.borrow_and_update();
        let Some(here) = node.upgrade() else { return };
        let Some(assets) = here.assets.as_ref() else { return };
        // Leave each scope visible to the periodic pass until a sender
        // takes responsibility for it, even if looking up its hub fails.
        let pending = assets.library.committed();
        if !pending.is_empty() {
            assets.uploads.lock().extend(pending.iter().cloned());
            for scope in pending {
                let key = scope.clone();
                match session::blocking(&assets.library, move |library| library.hub_of(&key)).await {
                    Ok(Some(name)) => match HubId::try_from(name) {
                        Ok(hub) => committed(&here, &hub, &scope),
                        Err(why) => here.log.line(format_args!("the hub of {scope}: {why}")),
                    },
                    Ok(None) => {
                        assets.uploads.lock().remove(&scope);
                    }
                    Err(why) => here.log.line(format_args!("looking up the hub of {scope}: {why}")),
                }
            }
        }
        drop(here);
        if moves.changed().await.is_err() {
            return;
        }
        // Gather a burst of adjacent commits under one scope lookup.
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn committed(node: &Arc<Node>, hub: &HubId, scope: &str) {
    let Some(assets) = node.assets.as_ref() else { return };
    assets.lively(scope);
    if assets.committing.lock().insert(scope.to_string(), true).is_some() {
        return;
    }
    let (weak, hub, scope) = (Arc::downgrade(node), hub.clone(), scope.to_string());
    fastctx_platform::lasting::spawn(move || {
        let (weak, scope, hub) = (weak.clone(), scope.clone(), hub.clone());
        async move {
            loop {
                let Some(node) = weak.upgrade() else { return };
                let Some(assets) = node.assets.as_ref() else { return };
                let done = send(&node, assets, &hub, &scope).await;
                {
                    let mut committing = assets.committing.lock();
                    if done.is_ok() && committing.get(&scope) == Some(&true) {
                        continue;
                    }
                    committing.remove(&scope);
                }
                if let Err(why) = done {
                    // New scopes need a descriptor. Failed sends, including
                    // those interrupted by a change of ownership, need the
                    // driver's normal release, retry and recovery logic.
                    assets.uploads.lock().insert(scope);
                    session::wake(&node, &hub, why);
                }
                return;
            }
        }
    });
}

async fn send(node: &Arc<Node>, assets: &Assets, hub: &HubId, scope: &str) -> Result<(), &'static str> {
    // Room before the scope's turn: a sender waiting behind slow uploads of
    // other scopes holds no turn, so a pass or a report never waits on it.
    let _room = assets.quick.acquire().await.map_err(|_| "committed")?;
    let turning = assets.turn_of(scope);
    let _turn = turning.lock().await;
    let session = assets.current.lock().get(hub).copied();
    let (Some(link), Some((session, key))) = (node.link_of(hub).filter(|link| link.keeps_asset_lines()), session)
    else {
        return Err("committed_no_line");
    };
    assets.committing.lock().insert(scope.to_string(), false);
    assets.uploads.lock().remove(scope);
    let name = scope.to_string();
    if !session::blocking(&assets.library, move |library| library.is_live(&name)).await.unwrap_or(false) {
        return Err("committed_new");
    }
    // Upload already sends the missing objects of a frame before it retries
    // the frame. Objects ordered here and kept here never go to the hub.
    session::upload(assets, hub, &link, &key, session, scope).await.map_err(|_| "committed")?;
    fastctx_platform::readings::counter("sync.committed.sent").add(1);
    driver::later(assets, hub, (!direct::kept_by_machines(&link, scope)).then_some(scope));
    Ok(())
}
