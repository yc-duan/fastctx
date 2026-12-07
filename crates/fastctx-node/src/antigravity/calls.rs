//! Which of Antigravity's tool calls a request to the World's tools answers.
//!
//! Antigravity names none of its calls to an MCP server: the request carries
//! its conversation (`antigravity.google/conversation_id` in `_meta`) and no
//! call. The call is found among those its conversation told of and has not
//! ended, by its tool and its input, so a run's facts stand on its tool item
//! as they do on Codex's and Claude Code's (`crate::run_facts::attach`).

use std::sync::Arc;
use std::time::Duration;

use fastctx_types::{ResidentId, ipc::Failure, run::RunRequest};
use serde_json::Value;

use crate::Node;

/// The World's `run`, as Antigravity names the tool of its global MCP server.
const RUN: &str = "mcp_fastctx_run";

/// How long a call not told of yet is waited for: Antigravity tells of a
/// call and makes it at once, and the two reach the node apart.
const TOLD_WITHIN: Duration = Duration::from_secs(2);

/// The id of the call of `run` with `request` that the Antigravity
/// conversation `id` made in its running turn and no run took before, now
/// taken; none for a conversation of another agent, or one not running here.
/// A stop of that turn while the call was looked for reached no job yet:
/// the run is refused rather than started after it.
pub(crate) async fn run_call(
    node: &Arc<Node>,
    id: &ResidentId,
    request: &RunRequest,
) -> Result<Option<String>, Failure> {
    let Some((about, _)) = node.residents.about(id) else { return Ok(None) };
    if about.host.agent.as_str() != super::HOST {
        return Ok(None);
    }
    let Some(conversation) = node.antigravity.live(id) else { return Ok(None) };
    let turn = node.residents.now(id).and_then(|now| now.turn);
    let call = conversation.take_call(RUN, |input| same_run(input, request), TOLD_WITHIN).await;
    if let Some(turn) = turn {
        let (reading, whose) = (node.clone(), id.clone());
        let stopped = fastctx_platform::task::blocking(move || crate::stops::requested_turn(&reading, &whose, &turn))
            .await
            .map_err(|error| Failure::new(format!("reading whether the turn was stopped: {error}")))?;
        if stopped {
            return Err(Failure::not_run("its turn was stopped before the script began"));
        }
    }
    Ok(call)
}

/// Whether a call's input, as Antigravity told it, is the one `request` came
/// with: its script, where it starts and how long it is waited for.
fn same_run(input: &Value, request: &RunRequest) -> bool {
    input.get("command").and_then(Value::as_str) == Some(request.script.as_str())
        && input.get("cwd").and_then(Value::as_str) == request.cwd.as_deref()
        && input.get("wait").and_then(Value::as_u64) == request.wait.map(u64::from)
}
