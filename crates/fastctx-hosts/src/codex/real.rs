//! What goes to a Codex app-server and what comes from it, for the lab's
//! record of what truly happened (`fastctx_platform::real_order`): told as
//! each message is about to be written to its socket, and as each is read.

use fastctx_platform::real_order::{self, text};
use serde_json::Value;

fn string(value: &Value, path: &[&str]) -> String {
    let mut at = value;
    for name in path {
        at = &at[*name];
    }
    match at {
        Value::String(found) => text(found),
        Value::Number(found) => found.to_string(),
        _ => "null".into(),
    }
}

/// The marks a drill put in words (`#w12`), as a JSON array.
fn marks(serialized: &str) -> String {
    let (mut found, mut rest) = (Vec::<String>::new(), serialized);
    while let Some(at) = rest.find("#w") {
        let digits: String = rest[at + 2..].chars().take_while(char::is_ascii_digit).collect();
        let mark = format!("\"#w{digits}\"");
        if !digits.is_empty() && !found.contains(&mark) && found.len() < 8 {
            found.push(mark);
        }
        rest = &rest[at + 2..];
    }
    format!("[{}]", found.join(","))
}

/// A message is about to be written to the app-server.
pub(super) fn sent(message: &str) {
    if !real_order::on() {
        return;
    }
    let Ok(value) = serde_json::from_str::<Value>(message) else { return };
    let params = &value["params"];
    let turn = match (&params["turnId"], &params["expectedTurnId"]) {
        (Value::String(turn), _) | (_, Value::String(turn)) => text(turn),
        _ => "null".into(),
    };
    real_order::told(
        "host-sent",
        &format!(
            "\"method\":{},\"id\":{},\"thread\":{},\"turn\":{turn},\"client\":{},\"marks\":{}",
            string(&value, &["method"]),
            string(&value, &["id"]),
            string(params, &["threadId"]),
            string(params, &["clientUserMessageId"]),
            marks(message)
        ),
    );
}

/// A message was read from the app-server.
pub(super) fn received(message: &[u8]) {
    if !real_order::on() {
        return;
    }
    let Ok(value) = serde_json::from_slice::<Value>(message) else { return };
    let params = &value["params"];
    let turn = [&params["turn"]["id"], &params["turnId"], &value["result"]["turn"]["id"], &value["result"]["turnId"]]
        .into_iter()
        .find_map(|turn| turn.as_str())
        .map_or("null".to_string(), text);
    let item = &params["item"];
    real_order::told(
        "host-told",
        &format!(
            "\"method\":{},\"id\":{},\"thread\":{},\"turn\":{turn},\"item\":{},\"client\":{},\"status\":{},\"failed\":{},\"marks\":{}",
            string(&value, &["method"]),
            string(&value, &["id"]),
            string(params, &["threadId"]),
            string(item, &["type"]),
            string(item, &["clientId"]),
            string(params, &["turn", "status"]),
            !value["error"].is_null(),
            marks(&String::from_utf8_lossy(message))
        ),
    );
}
