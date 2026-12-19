//! Apply account defaults to a new ACP session, in the order in which
//! the host reveals the choices available for the selected model.

use fastctx_hosts::acp::Conversation;
use fastctx_types::agents::SessionOptions;
use fastctx_types::ipc::Failure;
use serde_json::{Map, Value, json};

use crate::Node;

fn option<'a>(options: &'a Value, key: &str) -> Option<&'a Value> {
    options.as_array()?.iter().find(|item| item["id"] == key || item["category"] == key)
}

pub(super) fn identifier<'a>(options: &'a Value, key: &'a str) -> &'a str {
    option(options, key).and_then(|item| item["id"].as_str()).unwrap_or(key)
}

pub(super) fn current(options: &Value, key: &str) -> Option<String> {
    option(options, key)?["currentValue"].as_str().map(str::to_owned)
}

fn available(options: &Value, key: &str, value: &str) -> bool {
    option(options, key)
        .is_some_and(|item| super::control::flatten(&item["options"]).iter().any(|choice| choice["value"] == value))
}

/// Explicit choices must succeed. Account defaults can outlive a login or
/// model and are used only when the current session offers them.
pub(super) async fn apply(
    node: &Node,
    conversation: &Conversation,
    options: &SessionOptions,
    defaults: Option<&Map<String, Value>>,
) -> Result<Option<String>, Failure> {
    let preferred = |key: &str| defaults?.get(key)?.as_str();
    let mut mode = None;
    for (key, explicit) in
        [("model", options.model.as_deref()), ("thought_level", options.reasoning_effort.as_deref()), ("mode", None)]
    {
        let Some(value) = explicit.or_else(|| preferred(key)) else { continue };
        let offered = conversation.options();
        if key == "thought_level"
            && explicit.is_none()
            && let Some(model) = preferred("model")
            && current(&offered, "model").as_deref() != Some(model)
        {
            continue;
        }
        if current(&offered, key).as_deref() != Some(value) {
            if explicit.is_none() && !available(&offered, key, value) {
                continue;
            }
            if let Err(error) = conversation.set_option(identifier(&offered, key), json!(value)).await {
                if explicit.is_some() {
                    return Err(Failure::not_run(format!("Antigravity did not take {key} {value}: {error}")));
                }
                node.log.line(format_args!("Antigravity could not apply the account's {key}: {error}"));
                continue;
            }
        }
        if key == "mode" {
            mode = current(&conversation.options(), key);
        }
    }
    Ok(mode)
}
