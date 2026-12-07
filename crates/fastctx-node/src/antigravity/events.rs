//! What an Antigravity conversation tells, applied in order as a host
//! report (`crate::turns::apply`) until its process is gone.

use std::sync::Arc;

use fastctx_hosts::acp::{Conversation, Event};
use fastctx_types::ResidentId;
use fastctx_types::session::{Happened, SessionChange, SessionEvent, TurnTokens};
use serde_json::json;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::Node;

/// How many times what a conversation told is applied before it is given
/// up: a write that failed once may go through the next time.
const TRIES: u32 = 5;

async fn apply(node: &Arc<Node>, id: &ResidentId, event: fastctx_types::session::SessionEvent) {
    for tried in 1..=TRIES {
        match crate::turns::apply(node, id, event.clone()).await {
            Ok(()) => return,
            // Gone with its conversation, it has nowhere to go.
            Err(_) if !node.residents.knows(id) => return,
            Err(error) if tried == TRIES => {
                node.log.line(format_args!("applying what Antigravity told of {id}, given up: {error}"));
            }
            Err(error) => {
                node.log.line(format_args!("applying what Antigravity told of {id}, again in a second: {error}"));
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
}

pub(super) fn listen(
    node: Arc<Node>,
    id: ResidentId,
    conversation: Arc<Conversation>,
    mut events: UnboundedReceiver<Event>,
) {
    fastctx_platform::task::spawn(async move {
        while let Some(event) = events.recv().await {
            match event {
                Event::Happened(event) => {
                    // A fault in telling a turn's usage, or in applying an
                    // event, is told and listening goes on; the event itself
                    // is applied apart from its usage, so a turn still ends.
                    let telling = async {
                        if let Some(usage) = usage_of(&node, &id, &event) {
                            apply(&node, &id, usage).await;
                        }
                    };
                    if let Err(fault) = fastctx_platform::task::guarded(telling).await {
                        node.log
                            .line(format_args!("telling the usage of {id}'s Antigravity stopped on a fault: {fault}"));
                    }
                    if let Err(fault) = fastctx_platform::task::guarded(apply(&node, &id, event)).await {
                        node.log
                            .line(format_args!("applying an event of {id}'s Antigravity stopped on a fault: {fault}"));
                    }
                }
                Event::Gone { why } => {
                    for held in [&node.antigravity.live, &node.antigravity.closing] {
                        let mut held = held.lock();
                        if held.get(&id).is_some_and(|known| Arc::ptr_eq(known, &conversation)) {
                            held.remove(&id);
                        }
                    }
                    node.log.line(format_args!("{id}'s Antigravity process ended ({why})"));
                    break;
                }
            }
        }
    });
}

/// What a turn's end tells of its tokens, told as Codex tells each of its
/// responses' usage, with the conversation's count of them carried on from
/// where it stood: the conversation's page reads what the cache served from
/// it. None for any other event.
fn usage_of(node: &Node, id: &ResidentId, event: &SessionEvent) -> Option<SessionEvent> {
    let Happened::TurnEnded { turn, end } = &event.happened else { return None };
    let TurnTokens::Codex {
        input_tokens,
        cached_input_tokens,
        cache_write_input_tokens,
        output_tokens,
        reasoning_output_tokens,
        total_tokens,
    } = end.facts.as_ref()?.tokens.clone()?
    else {
        return None;
    };
    let counted = match super::spec::update(node, id, |spec| spec.counted = spec.counted.saturating_add(total_tokens)) {
        Ok(spec) => spec.counted,
        Err(failure) => {
            node.log.line(format_args!("counting {id}'s tokens: {}", failure.message));
            return None;
        }
    };
    let usage = json!({
        "total": { "totalTokens": counted },
        "last": {
            "inputTokens": input_tokens,
            "cachedInputTokens": cached_input_tokens,
            "cacheWriteInputTokens": cache_write_input_tokens.unwrap_or(0),
            "outputTokens": output_tokens,
            "reasoningOutputTokens": reasoning_output_tokens,
            "totalTokens": total_tokens,
        },
    });
    Some(SessionEvent {
        at: event.at,
        happened: Happened::Changed { turn: Some(turn.clone()), change: SessionChange::Usage { usage } },
    })
}
