//! A large timeline starts at its signed recent page. Older frames are
//! verified in order and yield to other scopes between batches.

use super::{
    Assets, direct,
    session::{DeviceKeys, blocking},
};
use fastctx_content::v2::{Backfilled, RawFrame, WINDOW_ITEMS};
use fastctx_net::link::Link;
use fastctx_types::{MachineName, access::HubId, asset_lines::FRAMES};
use std::sync::Arc;

pub(super) async fn begin(
    assets: &Assets,
    hub: &HubId,
    link: &Arc<Link>,
    machine: &MachineName,
    scope: &str,
    holding: i64,
    next: u64,
) -> Result<u64, String> {
    if next <= WINDOW_ITEMS as u64 {
        return Ok(0);
    }
    let key = link.view().member(machine).ok_or_else(|| format!("unknown source {machine}"))?.key;
    let page = direct::window(assets, hub, link, machine, scope).await?;
    let scope = scope.to_string();
    let library = assets.library.clone();
    fastctx_platform::task::blocking(move || {
        fastctx_client::history_window::install(&library, &scope, holding, key, *page).map(|n| n.unwrap_or(0))
    })
    .await
}

pub(super) async fn fill(
    assets: &Assets,
    hub: &HubId,
    link: &Arc<Link>,
    machine: &MachineName,
    scope: &str,
    holding: i64,
) -> Result<bool, String> {
    let name = scope.to_string();
    let Some(start) =
        blocking(&assets.library, move |library| fastctx_client::history_window::start(library, &name, holding))
            .await?
    else {
        return Ok(true);
    };
    if assets.copies.skips(scope, "timeline") {
        return Ok(false);
    }
    let frames = direct::frames(assets, hub, link, machine, scope, "timeline", start.at, FRAMES).await?;
    if frames.is_empty() {
        return Err(format!("{}no older frames for {scope}", direct::UNREACHED));
    }
    let mut progressed = false;
    for frame in frames {
        let name = scope.to_string();
        let bytes = frame.header.0.len() + frame.body.0.len() + frame.signature.0.len();
        let raw =
            RawFrame { header: frame.header.0, signature: frame.signature.0, body: frame.body.0, objects: Vec::new() };
        match blocking(&assets.library, move |library| library.import_backfill(&name, raw, &DeviceKeys, holding))
            .await?
        {
            Backfilled::Whole => return Ok(true),
            Backfilled::Applied { .. } => progressed = true,
            Backfilled::Already => {}
            Backfilled::Gap { from } => {
                progressed |= from != start.at;
                break;
            }
            Backfilled::Restarted => {
                return Err(format!("earlier frames of {scope} do not chain to the source window"));
            }
        }
        fastctx_platform::readings::counter("sync.timeline_backfilled_bytes").add(bytes as u64);
    }
    if !progressed {
        return Err(format!("{}no progress on the earlier frames of {scope}", direct::UNREACHED));
    }
    Ok(false)
}
