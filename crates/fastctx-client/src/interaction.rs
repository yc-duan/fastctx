//! Bound a user's wait for an input receipt, including connection, admission
//! and any forwarding. A timeout never means the operation was not run.
//! These calls own their connection, so a late reply cannot reach a later call.

use std::time::Duration;

use fastctx_types::composer::Request;
use fastctx_types::ipc::Failure;
use fastctx_types::{Call, MachineName, Reply};

use crate::{CallError, Error, World};

// Leave time within the two-minute interaction budget to show the result.
const CONFIRM: Duration = Duration::from_secs(105);
const OPEN_FOLLOW: Duration = Duration::from_secs(300);

enum Action {
    Open,
    ReadDraft,
    UpdateDraft,
    Send,
    Stop,
}

impl Action {
    fn unconfirmed(&self, within: Duration) -> Error {
        let what = match self {
            Self::Open => "opening the conversation",
            Self::ReadDraft => "reading the draft",
            Self::UpdateDraft => "updating the composer",
            Self::Send => "sending the message",
            Self::Stop => "stopping the turn",
        };
        let mut message = format!("No confirmation of {what} within {} seconds.", within.as_secs());
        match self {
            Self::Open => message
                .push_str(" It may still open. Check recent conversations before sending the first message again."),
            Self::ReadDraft => {}
            _ => message.push_str(" The outcome is unknown. Check the conversation before repeating the action."),
        }
        CallError::Failed(Failure::unanswered(message)).into()
    }
}

pub(crate) async fn call(world: &World, call: Call) -> Result<(Reply, MachineName), Error> {
    let action = match &call {
        Call::Open { .. } => Action::Open,
        Call::Composer { request: Request::Read, .. } => Action::ReadDraft,
        Call::Composer { .. } => Action::UpdateDraft,
        Call::Talk { .. } => Action::Send,
        Call::Stop { .. } => Action::Stop,
        _ => return world.exchange(call).await,
    };
    tokio::time::timeout(CONFIRM, world.exchange(call)).await.map_err(|_| action.unconfirmed(CONFIRM))?
}

/// An app can show the missing confirmation while keeping the original
/// opening alive for the final answer. Never start a second conversation.
pub(crate) async fn follow_opening(
    world: &World,
    call: Call,
    waiting: impl FnOnce(),
) -> Result<(Reply, MachineName), Error> {
    let began = tokio::time::Instant::now();
    let mut opening = Box::pin(world.exchange(call));
    if let Ok(result) = tokio::time::timeout_at(began + CONFIRM, &mut opening).await {
        return result;
    }
    waiting();
    tokio::time::timeout_at(began + OPEN_FOLLOW, opening).await.map_err(|_| Action::Open.unconfirmed(OPEN_FOLLOW))?
}
