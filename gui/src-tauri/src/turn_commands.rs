//! A missing confirmation can leave an opening or a stop in progress.
//! Keep this distinct from an action known to have failed.

use crate::port::ipc::JavaScriptChannelId;
use fastctx_client::Error;
use fastctx_types::{AgentName, TownName};
use serde::Serialize;

use crate::{Shell, Spoken, machine, resident};

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum TurnError {
    Known(String),
    Unconfirmed { unconfirmed: bool, message: String },
}

impl From<Error> for TurnError {
    fn from(error: Error) -> Self {
        let uncertain = error.is_unconfirmed();
        let message = error.to_string();
        if uncertain { Self::Unconfirmed { unconfirmed: true, message } } else { Self::Known(message) }
    }
}

#[allow(clippy::too_many_arguments)]
#[fastctx_gui_command::command]
pub(super) async fn open(
    shell: crate::port::State<'_, Shell>,
    agent: String,
    town: Option<String>,
    machine_name: Option<String>,
    text: String,
    model: Option<String>,
    effort: Option<String>,
    attachments: Option<Vec<fastctx_types::attachments::Attachment>>,
    choices: Option<fastctx_types::agents::Choices>,
    waiting: Option<JavaScriptChannelId>,
    webview: crate::port::Webview,
) -> Result<Spoken, TurnError> {
    let agent = AgentName::try_from(agent.as_str()).map_err(|e| TurnError::Known(e.to_string()))?;
    let town = town.map(TownName::try_from).transpose().map_err(|e| TurnError::Known(e.to_string()))?;
    let options = fastctx_types::agents::SessionOptions { model, reasoning_effort: effort, ..Default::default() };
    let said = shell
        .world()
        .open_with_progress(
            agent,
            town,
            machine(machine_name).map_err(TurnError::Known)?,
            text,
            options,
            attachments.unwrap_or_default(),
            choices.unwrap_or_default(),
            waiting.map(|id| {
                let channel = id.channel_on(webview);
                move || {
                    let _ = channel.send(());
                }
            }),
        )
        .await?;
    Ok(Spoken { to: said.to, landed: said.landed, delivery: said.delivery })
}

/// Stops the turn a resident is running; says whether one was. Seeing no
/// turn, `words` are the ids of the words on their way the stop is for.
#[fastctx_gui_command::command]
pub(super) async fn stop(
    shell: crate::port::State<'_, Shell>,
    resident_id: String,
    machine_name: Option<String>,
    turn: Option<String>,
    words: Option<Vec<String>>,
) -> Result<bool, TurnError> {
    let words =
        words.map(|words| words.iter().filter_map(|id| id.parse::<fastctx_types::NoticeId>().ok()).collect::<Vec<_>>());
    let (_, stopped) = shell
        .world()
        .stop(
            resident(resident_id).map_err(TurnError::Known)?,
            machine(machine_name).map_err(TurnError::Known)?,
            turn,
            words,
        )
        .await?;
    Ok(stopped)
}
