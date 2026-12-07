//! The host of a conversation whose turns the node starts itself with the
//! words in hand: a Codex thread in its login's app-server, or an
//! Antigravity conversation's own process. Either takes words as a new turn,
//! or into the turn it runs.

use std::sync::Arc;

use fastctx_hosts::codex::{CodexHost, Input, SendError, Sent};
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::residents::About;
use serde_json::json;

use crate::Node;

pub(crate) enum ThreadHost {
    Codex { host: Arc<CodexHost>, thread: String },
    Antigravity { node: Arc<Node>, resident: ResidentId },
}

impl ThreadHost {
    /// The host of `about`, whose session is `thread`.
    pub(crate) async fn of(node: &Arc<Node>, about: &About, thread: &str) -> Result<Self, Failure> {
        if about.host.agent.as_str() == crate::antigravity::HOST {
            return Ok(Self::Antigravity { node: node.clone(), resident: about.id.clone() });
        }
        // Finding its host may read its host mode from its disk.
        let (finding, about) = (node.clone(), about.clone());
        let host = fastctx_platform::task::blocking(move || finding.codex.of(&finding, &about)).await?;
        Ok(Self::Codex { host, thread: thread.to_string() })
    }

    pub(crate) fn running_turn(&self) -> Option<String> {
        match self {
            Self::Codex { host, thread } => host.running_turn(thread),
            Self::Antigravity { node, resident } => node.antigravity.running_turn(resident),
        }
    }

    /// Hands `input` over: a turn starts with it, or it goes into the one
    /// running. `client` names the World's message where the host keeps it.
    pub(crate) async fn send(&self, input: Input, client: Option<String>) -> Result<Sent, SendError> {
        match self {
            Self::Codex { host, thread } => host.send(thread, input, client).await,
            Self::Antigravity { node, resident } => match node.antigravity.live(resident) {
                Some(conversation) => conversation.prompt(crate::antigravity::blocks(&input)).await,
                None => Err(SendError::NotSent("its Antigravity process is not running".to_string())),
            },
        }
    }

    /// Hands `text` into the turn running, none being started for it: `None`
    /// where no turn runs.
    pub(crate) async fn send_to_running(
        &self,
        text: String,
        client: Option<String>,
    ) -> Result<Option<Sent>, SendError> {
        match self {
            Self::Codex { host, thread } => host.send_to_running(thread, text, client).await,
            Self::Antigravity { node, resident } => match node.antigravity.live(resident) {
                Some(conversation) => {
                    conversation.prompt_into_running(vec![json!({ "type": "text", "text": text })]).await
                }
                None => Ok(None),
            },
        }
    }
}
