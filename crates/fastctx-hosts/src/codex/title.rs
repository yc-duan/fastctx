//! A title for a new Codex thread, made the way the official client makes
//! one (`world-agent-logins.md`, 在哪个登录里干活): once a conversation has
//! its first words, a hidden thread that persists nothing and can touch
//! nothing asks a cheap model for a short title. Nothing of the hidden thread
//! is shown; only its token deltas reach the root conversation's ledger. Its
//! answer comes back on its own channel (`State::title_waiters`). The caller asks only when the
//! login wants it and the thread has no name yet, and names the thread with
//! the title only if it still has none by then: the user may have named it
//! while the title was being made.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::items::{self, Read};
use super::{CodexHost, What};
use fastctx_types::session::{Happened, SessionChange};

pub(super) struct Usage {
    root: String,
    model: Option<String>,
    effort: Option<String>,
    service_tier: Option<String>,
    accounting: super::accounting::Accounting,
    requests: super::requests::Requests,
}
impl Usage {
    pub(super) fn new(root: String, model: Option<String>, effort: Option<String>) -> Self {
        let mut accounting = super::accounting::Accounting::default();
        accounting.empty_thread();
        Self { root, model, effort, service_tier: None, accounting, requests: Default::default() }
    }
}

/// The cheap model the official client titles with, when the login can use
/// it; otherwise the thread's current model names itself.
const TITLE_MODEL: &str = "gpt-5.6-luna";

/// The title is at most this many characters, as the official client caps
/// it; counted in characters, not bytes.
const MAX_CHARS: usize = 36;

/// Bound the excerpt of the first message on a character boundary.
const PROMPT_MAX_BYTES: usize = 960;

/// How long a title may take before it is given up on.
const WITHIN: std::time::Duration = std::time::Duration::from_secs(30);

/// How long a title given up on is still heard, its turn interrupted, for
/// what it used to reach the root's ledger.
const LATE: std::time::Duration = std::time::Duration::from_secs(60);

const INSTRUCTIONS: &str = "Name this conversation from its first message. Return a one-line title in the user's language, at most 36 characters. Keep names, code terms and ticket IDs exact. Omit quotation marks, markup and trailing punctuation.";

impl CodexHost {
    pub(super) fn title_usage(&self, thread: &str, method: &str, params: &Value, at: jiff::Timestamp) {
        let counted = {
            let mut state = self.lock();
            let Some(usage) = state.title_usage.get_mut(thread) else { return };
            if method == "model/rerouted" {
                usage.model = params.get("toModel").and_then(Value::as_str).map(str::to_string);
            }
            if method == "thread/settings/updated" {
                usage.service_tier =
                    params.pointer("/threadSettings/serviceTier").and_then(Value::as_str).map(str::to_owned);
            }
            let failed = usage.requests.observe(method, params, at);
            let tokens = (method == "thread/tokenUsage/updated")
                .then(|| usage.accounting.usage(None, &params["tokenUsage"]))
                .flatten();
            let request = if tokens.is_some() {
                Some(usage.requests.finish(at, fastctx_types::usage_calls::CallOutcome::Completed))
            } else {
                failed
            };
            request.map(|request| {
                (
                    usage.root.clone(),
                    json!({ "counted": {
                        "thread": thread, "turn": params.get("turnId").or_else(|| params.pointer("/turn/id")),
                        "model": usage.model, "service_tier": usage.service_tier, "effort": usage.effort, "tokens": tokens, "request": request,
                        "background": true,
                    }}),
                )
            })
        };
        if let Some((root, usage)) = counted {
            self.emit(&root, at, Happened::Changed { turn: None, change: SessionChange::Usage { usage } });
        }
    }

    /// Makes a title for `thread` from `user_text`; `None` when the model
    /// gave none of the shape asked for. The thread is not named here. The
    /// model is asked only where `may_ask` says so as it is asked.
    pub async fn make_title(
        self: &Arc<Self>,
        thread: &str,
        user_text: &str,
        may_ask: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<Option<String>, String> {
        let user_text = user_text.trim();
        if user_text.is_empty() {
            return Ok(None);
        }
        let server = self.server().await?;
        let custom = self.provider().custom;
        let (model, cwd) = {
            let mut state = self.lock();
            let (cwd, current) = state
                .threads
                .get(thread)
                .map(|entry| (entry.spec.as_ref().map(|spec| spec.cwd.clone()), entry.model.clone()))
                .unwrap_or_default();
            let lists_luna = !custom
                && state.catalog.as_ref().is_some_and(|models| models.iter().any(|offer| offer.id == TITLE_MODEL));
            (if lists_luna { Some(TITLE_MODEL.to_string()) } else { current }, cwd)
        };
        let cwd = cwd.unwrap_or_else(|| self.workdir.clone());
        let (config, base) = super::background::config::restricted(&server, &cwd, None).await?;
        let started = server
            .request(
                "thread/start",
                json!({
                    "cwd": cwd,
                    "model": model,
                    "sandbox": "read-only",
                    "ephemeral": true,
                    "threadSource": "thread_title",
                    "environments": [],
                    "config": config,
                    "baseInstructions": base,
                    "developerInstructions": INSTRUCTIONS,
                }),
            )
            .await?;
        let temp = started
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .ok_or("the hidden title thread started without an id")?
            .to_string();
        if let Err(error) = super::background::config::ready(&server, &temp, None).await {
            let _ = server.request("thread/unsubscribe", json!({ "threadId": temp })).await;
            return Err(error);
        }
        if !may_ask() {
            let _ = server.request("thread/unsubscribe", json!({ "threadId": temp })).await;
            return Err(NOT_ASKED.to_string());
        }
        let luna = !custom && model.as_deref() == Some(TITLE_MODEL);
        let effort = if luna {
            Some("low".to_string())
        } else {
            started.get("reasoningEffort").and_then(Value::as_str).map(str::to_string)
        };
        let mut usage = Usage::new(thread.to_string(), model.clone(), effort);
        usage.service_tier = started.get("serviceTier").and_then(Value::as_str).map(str::to_owned);
        self.lock().title_usage.insert(temp.clone(), usage);
        let answer = self.ask_title(&server, &temp, user_text, luna).await;
        if self.lock().title_waiters.contains_key(&temp) {
            // Given up on and interrupted: its end is still heard a while,
            // so what it used is counted, then the thread is let go.
            let host = self.clone();
            tokio::spawn(async move {
                let until = tokio::time::Instant::now() + LATE;
                while host.lock().title_waiters.contains_key(&temp) && tokio::time::Instant::now() < until {
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
                {
                    let mut state = host.lock();
                    state.title_waiters.remove(&temp);
                    state.title_usage.remove(&temp);
                }
                if let Ok(server) = host.server().await {
                    let _ = server.request("thread/unsubscribe", json!({ "threadId": temp })).await;
                }
            });
            return Ok(clean(&answer?));
        }
        self.lock().title_usage.remove(&temp);
        // The hidden thread is let go however the turn went: with no
        // subscriber and no running turn, the app-server unloads it.
        let _ = server.request("thread/unsubscribe", json!({ "threadId": temp })).await;
        Ok(clean(&answer?))
    }

    /// Runs the one titling turn and waits for its end on a channel of its
    /// own, so the hidden thread's notifications never reach the node.
    async fn ask_title(
        &self,
        server: &super::server::AppServer,
        temp: &str,
        user_text: &str,
        luna: bool,
    ) -> Result<String, String> {
        let (sender, answered) = oneshot::channel();
        self.lock().title_waiters.insert(temp.to_string(), sender);
        let result = async {
            let mut prompt = user_text.to_string();
            truncate(&mut prompt, PROMPT_MAX_BYTES);
            let mut params = json!({
                "threadId": temp,
                "environments": [],
                "input": [{ "type": "text", "text": prompt, "textElements": [] }],
                "outputSchema": output_schema(),
            });
            if luna {
                params["effort"] = json!("low");
            }
            let started = server.request("turn/start", params).await?;
            match tokio::time::timeout(WITHIN, answered).await {
                Ok(Ok(result)) => Ok(result),
                Ok(Err(_)) => Err("the title turn's channel closed".to_string()),
                Err(_) => {
                    // It stops spending; its waiter stays for its end.
                    let turn = started.pointer("/turn/id").cloned().unwrap_or(Value::Null);
                    let _ = server.request("turn/interrupt", json!({ "threadId": temp, "turnId": turn })).await;
                    Err(TIMED_OUT.to_string())
                }
            }
        }
        .await;
        match result {
            Err(why) if why == TIMED_OUT => Err(why),
            result => {
                self.lock().title_waiters.remove(temp);
                result.and_then(|answer| answer)
            }
        }
    }
}

const TIMED_OUT: &str = "the title turn did not finish in time";
const NOT_ASKED: &str = "the model was not asked for a title: its asker said not to as it was to be asked";

/// The last message of a completed title turn, from the turn's own items.
pub(super) fn read_turn_message(params: &Value) -> Option<String> {
    if params.pointer("/turn/status").and_then(Value::as_str) != Some("completed") {
        return None;
    }
    params.pointer("/turn/items").and_then(Value::as_array)?.iter().rev().find_map(|item| {
        match items::read(item, true) {
            Read::Item(entry) => match entry.what {
                What::Message { text } => Some(text),
                _ => None,
            },
            _ => None,
        }
    })
}

/// The shape the model must answer in: one short title.
fn output_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "title": { "type": "string", "minLength": 1, "maxLength": MAX_CHARS } },
        "required": ["title"],
        "additionalProperties": false,
    })
}

/// A title from the model's answer: the JSON object's `title`, trimmed of
/// quotes and trailing punctuation, its whitespace collapsed, cut to length.
/// `None` when the answer is not the shape asked for or comes to nothing.
fn clean(answer: &str) -> Option<String> {
    let answer = answer.trim_start();
    if !answer.starts_with('{') {
        return None;
    }
    let title = serde_json::from_str::<Value>(answer).ok()?.get("title")?.as_str()?.to_string();
    let title = title.trim().trim_matches(|c| "\"'`\u{201c}\u{201d}\u{2018}\u{2019}".contains(c));
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = title.trim_end_matches(['.', '?', '!']).trim_end();
    if title.is_empty() {
        return None;
    }
    Some(title.chars().take(MAX_CHARS).collect())
}

/// Shortens `text` to at most `bytes`, on a character boundary.
fn truncate(text: &mut String, bytes: usize) {
    if text.len() <= bytes {
        return;
    }
    let mut end = bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
}
