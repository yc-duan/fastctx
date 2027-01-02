//! Re-enable a deliberately removed installation only after the editor's
//! native confirmation. A partly erased installation must finish removal.
use fastctx_install::{apply, uninstall};
use fastctx_platform::uninstall_gate::Gate;
use serde::Deserialize;

#[derive(Deserialize)]
struct Removal {
    installation: uninstall::Installation,
    plan: fastctx_types::uninstall::Plan,
}

/// The editor may not have initiated this uninstall. Only the validated
/// local checkpoint can say which plan is safe to resume.
pub(super) fn pending(root: &std::path::Path) -> Result<Option<bool>, String> {
    let marker = root.join("uninstalled.json");
    if !marker.try_exists().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let raw = fastctx_platform::durable_file::read_bounded(&marker, 64 << 20).map_err(|e| e.to_string())?;
    let removal: Removal = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    removal.installation.validate().map_err(|e| e.to_string())?;
    if removal.installation.root != root
        || removal.installation.home != fastctx_platform::user_home().map_err(|e| e.to_string())?
    {
        return Err("This removal belongs to another installation.".into());
    }
    Ok(Some(removal.plan.everything))
}

pub(super) fn run() -> Result<(), String> {
    fastctx_client::window::use_window_lifetime().map_err(|e| e.to_string())?;
    let places = crate::setup::places()?;
    let root = &places.root;
    let marker = root.join("uninstalled.json");
    let progress = root.join("uninstall-progress.json");
    if !marker.try_exists().map_err(|e| e.to_string())? && !progress.try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let _gate = Gate::try_acquire(root).map_err(|e| e.to_string())?.ok_or("Uninstall is still in progress.")?;
    if let Some(everything) = pending(root)? {
        if everything {
            return Err("A complete removal was interrupted. Review and finish that removal first.".into());
        }
        uninstall::delete_file(&marker).map_err(|e| e.to_string())?;
    }
    if !places.installed().is_file() {
        crate::setup::place()?;
    }
    apply::restore_withdrawn(&places).map_err(|e| e.to_string())?;
    uninstall::delete_file(&progress).map_err(|e| e.to_string())
}
