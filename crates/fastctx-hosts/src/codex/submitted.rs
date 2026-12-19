//! Which turn took words the World sent, found by the id it sent them under
//! (`clientUserMessageId`): Codex keeps it with the words in the thread's
//! record, and reads that record without loading the thread.

use std::collections::HashSet;
use std::sync::Arc;

use fastctx_types::session::TurnEnd;
use serde_json::{Value, json};

use super::CodexHost;

/// The turn some words went into, and how it ended as the thread's record
/// says; no end while the record says it runs.
pub struct Submitted {
    pub turn: String,
    pub end: Option<TurnEnd>,
}

impl CodexHost {
    /// Read only the indicated turn. An empty or incompatible listing cannot
    /// establish that a submission was absent, even if the RPC succeeded.
    pub async fn received_in_turn(
        self: &Arc<Self>,
        thread: &str,
        turn: &str,
        wanted: &HashSet<String>,
    ) -> Result<HashSet<String>, String> {
        let server = self.server().await?;
        let mut request = json!({"threadId":thread,"turnId":turn,"sortDirection":"desc","limit":100});
        let mut seen = HashSet::new();
        let mut identified = false;
        loop {
            let page = server.request("thread/items/list", request.clone()).await?;
            for entry in super::compaction_history::data(&page)? {
                if entry["turnId"].as_str() != Some(turn) {
                    return Err("Codex listed an item from a different turn".into());
                }
                let item = &entry["item"];
                if item["type"] != "userMessage" {
                    continue;
                }
                if let Some(client) = item["clientId"].as_str().and_then(|id| id.strip_prefix(super::WORLD_CLIENT)) {
                    identified = true;
                    if wanted.contains(client) {
                        seen.insert(client.to_owned());
                    }
                }
            }
            if seen.len() == wanted.len() || !super::compaction_history::advance(&mut request, &page)? {
                break;
            }
        }
        identified.then_some(seen).ok_or_else(|| "Codex did not identify any submissions in this turn".into())
    }

    /// The turn of `thread` that took the words sent as `client`; none when
    /// the thread's record has no words sent so.
    pub async fn submitted(self: &Arc<Self>, thread: &str, client: &str) -> Result<Option<Submitted>, String> {
        let server = self.server().await?;
        let mut turn: Option<String> = None;
        let mut said = None;
        super::history::each_page(
            &server,
            "thread/items/list",
            json!({"threadId": thread, "sortDirection": "asc"}),
            &mut |entry| {
                let item = &entry["item"];
                let of = entry.get("turnId").and_then(Value::as_str);
                match item.get("type").and_then(Value::as_str) {
                    Some("userMessage")
                        if turn.is_none() && item.get("clientId").and_then(Value::as_str) == Some(client) =>
                    {
                        turn = of.map(str::to_string);
                    }
                    Some("agentMessage") if turn.is_some() && of == turn.as_deref() => {
                        said = item.get("text").and_then(Value::as_str).map(str::to_string);
                    }
                    _ => {}
                }
                Ok(())
            },
        )
        .await
        .map_err(|error| error.to_string())?;
        let Some(turn) = turn else { return Ok(None) };
        let mut end = None;
        super::history::each_page(
            &server,
            "thread/turns/list",
            json!({"threadId": thread, "sortDirection": "asc", "itemsView": "notLoaded"}),
            &mut |entry| {
                if entry.get("id").and_then(Value::as_str) != Some(turn.as_str()) {
                    return Ok(());
                }
                let status = entry.get("status").and_then(Value::as_str);
                end = (status != Some("inProgress")).then(|| TurnEnd {
                    facts: None,
                    error: entry.get("error").filter(|error| !error.is_null()).cloned(),
                    how: super::turn_how(status),
                    reason: entry.pointer("/error/message").and_then(Value::as_str).map(str::to_string),
                    duration_ms: entry.get("durationMs").and_then(Value::as_u64),
                    last_message: said.take(),
                });
                Ok(())
            },
        )
        .await
        .map_err(|error| error.to_string())?;
        Ok(Some(Submitted { turn, end }))
    }
}
