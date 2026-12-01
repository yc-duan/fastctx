//! The sidecar file: what is paused here, as a whole, published at once
//! (`risk-view.json` in the world's directory). A node reads it before it
//! recovers anything, so what it holds from its first moment is at least
//! what it held when it stopped.

use super::View;
use fastctx_types::layout::WorldDir;
use std::io;
use std::path::PathBuf;

fn path(world: &WorldDir) -> PathBuf {
    world.path().join("risk-view.json")
}

/// What the sidecar holds; nothing paused where there is none yet.
pub(super) fn read(world: &WorldDir) -> io::Result<View> {
    match fastctx_platform::disk::read(path(world)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(View::default()),
        Err(error) => Err(error),
    }
}

/// Publishes `view` whole, durably.
pub(super) fn publish(world: &WorldDir, view: &View) -> io::Result<()> {
    let bytes = serde_json::to_vec(view).map_err(io::Error::other)?;
    fastctx_platform::publish(&path(world), &bytes, fastctx_platform::Permissions::Private)
}
