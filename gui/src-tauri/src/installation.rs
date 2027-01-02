//! Local node and host integration. Never performed on a remote workspace.

use super::*;

/// Where this computer stands with the World.
#[cfg(desktop)]
#[fastctx_gui_command::command]
pub(crate) async fn setup_state(shell: crate::port::State<'_, Shell>) -> Result<setup::Setup, String> {
    shell.connection.local_program()?;
    crate::port::async_runtime::spawn_blocking(setup::setup).await.map_err(|error| error.to_string())?
}

/// Puts the fastctx this application carries in place for the hosts.
#[cfg(desktop)]
#[fastctx_gui_command::command]
pub(crate) async fn place_fastctx(shell: crate::port::State<'_, Shell>) -> Result<String, String> {
    shell.connection.local_program()?;
    crate::port::async_runtime::spawn_blocking(setup::place).await.map_err(|error| error.to_string())?
}

#[cfg(desktop)]
#[fastctx_gui_command::command]
pub(crate) async fn renewal_state(
    shell: crate::port::State<'_, Shell>,
) -> Result<fastctx_types::renewal::Status, String> {
    shell.connection.local_program()?;
    crate::port::async_runtime::spawn_blocking(renewal::state).await.map_err(|error| error.to_string())?
}

#[cfg(desktop)]
#[fastctx_gui_command::command]
pub(crate) async fn renew_here(shell: crate::port::State<'_, Shell>) -> Result<(), String> {
    shell.connection.local_program()?;
    crate::port::async_runtime::spawn_blocking(renewal::now).await.map_err(|error| error.to_string())?
}

/// Has a system service keep this computer's node, asking once for
/// administrator rights.
#[cfg(desktop)]
#[fastctx_gui_command::command]
pub(crate) async fn keep_here(shell: crate::port::State<'_, Shell>) -> Result<setup::KeptNow, String> {
    // A computer that joined as a device has no node to keep.
    shell.connection.local_program()?;
    setup::keep(&shell.world()).await
}

/// Removes the service that keeps this computer's node.
#[cfg(desktop)]
#[fastctx_gui_command::command]
pub(crate) async fn release_here() -> Result<setup::KeptNow, String> {
    crate::port::async_runtime::spawn_blocking(setup::release).await.map_err(|error| error.to_string())?
}

/// Puts the World's tools into this computer's hosts, or takes them out.
#[cfg(desktop)]
#[fastctx_gui_command::command]
pub(crate) async fn apply_hosts(
    shell: crate::port::State<'_, Shell>,
    codex: bool,
    claude: bool,
    raise: bool,
    into: bool,
    home: Option<std::path::PathBuf>,
) -> Result<Vec<String>, String> {
    shell.connection.local_program()?;
    crate::port::async_runtime::spawn_blocking(move || setup::hosts(codex, claude, raise, into, home))
        .await
        .map_err(|error| error.to_string())?
}
