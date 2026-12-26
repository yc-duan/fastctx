//! A previous phone's local tier is needed on earlier hubs. Current
//! hubs select conversation history from the account storage policy.

use fastctx_client::World;
use fastctx_client::device::Device;
use fastctx_client::device::replica::Tier;
use std::path::PathBuf;

const FILE: &str = "replica.json";

#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    tier: String,
}

fn path(device: &Device) -> PathBuf {
    device.directory().join(FILE)
}

fn named(name: &str) -> Option<Tier> {
    match name {
        "light" => Some(Tier::Light),
        "whole" => Some(Tier::Whole),
        _ => None,
    }
}

/// The tier the user chose, light where none was chosen or it cannot be
/// read.
fn chosen(device: &Device) -> Tier {
    fastctx_platform::disk::read(path(device))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok())
        .and_then(|kept| named(&kept.tier))
        .unwrap_or(Tier::Light)
}

/// Starts keeping the copy, as the chosen tier holds, beside the device's
/// connection: it follows each link the device has from now on.
pub(super) async fn start(world: World) {
    let Some(device) = world.device().cloned() else { return };
    let tier = chosen(&device);
    let started = device.clone();
    match tokio::task::spawn_blocking(move || started.replicate(tier)).await {
        // A tier chosen while the copy was opening holds from now on
        // (codex-f92d833e phone #12).
        Ok(Ok(replica)) => {
            replica.set_tier(chosen(&device));
            // The service survives an Activity. Use the current visibility
            // even on a cold service restart, before any WebView exists.
            let mut visible = super::visibility();
            loop {
                replica.set_background(!*visible.borrow_and_update());
                if visible.changed().await.is_err() {
                    return;
                }
            }
        }
        Ok(Err(error)) => eprintln!("keeping this phone's copy of the World: {error}"),
        Err(error) => eprintln!("keeping this phone's copy of the World: {error}"),
    }
}
