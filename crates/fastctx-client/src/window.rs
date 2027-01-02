//! A frontend may lend its lifetime to a node it starts. Existing nodes and
//! nodes kept by the system are never put under the frontend's control.

use fastctx_types::ipc::Peer;
use std::sync::atomic::{AtomicBool, Ordering};

static WINDOW: AtomicBool = AtomicBool::new(false);

/// For a dedicated editor process, before opening any connections. This
/// affects provenance on a new launch, never the identity sent in Hello.
pub fn use_window_lifetime() -> std::io::Result<()> {
    if !matches!(crate::command_peer()?, Peer::Command { resident: None, session: None }) {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "an editor requires the local user"));
    }
    WINDOW.store(true, Ordering::Release);
    Ok(())
}

pub(super) fn temporary() -> bool {
    WINDOW.load(Ordering::Acquire)
}
