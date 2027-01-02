//! What a holder of a machine asks of the pauses on its logins, and its
//! reading of the archive of a conversation sealed there
//! (`agent-pause-risk-control`): each done by the node of that machine.

use std::path::PathBuf;

use fastctx_types::access::HubAccount;
use fastctx_types::risk::{ArchiveRead, PauseAsk, PauseEvent, PauseState};

use crate::Shell;

/// Pauses a subject's use of a login on a machine, or lets its pause go, as
/// `by`: how each subject's use of the login stands then.
#[fastctx_gui_command::command]
pub(crate) async fn risk_pause(
    shell: crate::port::State<'_, Shell>,
    machine_name: String,
    agent_name: String,
    dir: PathBuf,
    by: HubAccount,
    ask: PauseAsk,
) -> Result<Vec<PauseState>, String> {
    let machine = machine_name.parse().map_err(|error| format!("{error}"))?;
    let agent = fastctx_types::AgentName::try_from(agent_name).map_err(|error| error.to_string())?;
    shell.world().risk_pause(machine, agent, dir, by, ask).await.map_err(|error| error.to_string())
}

/// Reads the archive of the conversation `resident`, sealed on a machine,
/// as `by`.
#[fastctx_gui_command::command]
pub(crate) async fn risk_archive(
    shell: crate::port::State<'_, Shell>,
    machine_name: String,
    resident: String,
    by: HubAccount,
) -> Result<ArchiveRead, String> {
    let machine = machine_name.parse().map_err(|error| format!("{error}"))?;
    let resident = resident.parse().map_err(|error| format!("{error}"))?;
    shell.world().risk_archive(machine, resident, by).await.map_err(|error| error.to_string())
}

/// Reads the pauses Claude's safety classifier set on a login of a machine,
/// each with the conversations sealed in it, as `by`.
#[fastctx_gui_command::command]
pub(crate) async fn risk_events(
    shell: crate::port::State<'_, Shell>,
    machine_name: String,
    agent_name: String,
    dir: PathBuf,
    by: HubAccount,
) -> Result<Vec<PauseEvent>, String> {
    let machine = machine_name.parse().map_err(|error| format!("{error}"))?;
    let agent = fastctx_types::AgentName::try_from(agent_name).map_err(|error| error.to_string())?;
    shell.world().risk_events(machine, agent, dir, by).await.map_err(|error| error.to_string())
}

/// Turns the automatic pausing Claude's safety classifier sets off on a login
/// of a machine, or on again, as `by`: how each subject's use of the login
/// stands then.
#[fastctx_gui_command::command]
pub(crate) async fn risk_auto(
    shell: crate::port::State<'_, Shell>,
    machine_name: String,
    agent_name: String,
    dir: PathBuf,
    by: HubAccount,
    off: bool,
) -> Result<Vec<PauseState>, String> {
    let machine = machine_name.parse().map_err(|error| format!("{error}"))?;
    let agent = fastctx_types::AgentName::try_from(agent_name).map_err(|error| error.to_string())?;
    shell.world().risk_auto(machine, agent, dir, by, off).await.map_err(|error| error.to_string())
}
