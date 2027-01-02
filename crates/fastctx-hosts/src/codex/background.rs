//! Hidden, long-lived Codex threads. A thread belongs to one account,
//! assignment and project. It is ephemeral so withdrawing access never
//! leaves a second transcript that a different assignment could resume.

pub(super) mod config;

use super::{CodexHost, ServerUse, accounting::Accounting, requests::Requests, server::AppServer};
use fastctx_types::{
    memories::{model_id, problems},
    usage_calls::CallOutcome,
};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::sync::oneshot;

mod usage;
use usage::Batch;
pub use usage::{Charge, Usage};

pub const CONGESTED: &str = "Codex exhausted its retries for too many requests.";

pub struct Answer {
    pub model: String,
    pub charges: Vec<Arc<Charge>>,
    pub text: String,
    pub result: Result<(), String>,
}

type Receipt = (String, String, Result<(), String>);

#[derive(Default)]
pub(super) struct Pending {
    send: Option<oneshot::Sender<Receipt>>,
    accounting: Accounting,
    requests: Requests,
    model: String,
    service_tier: Option<String>,
    usage: Option<Usage>,
    thread: String,
    turn: Option<String>,
    effort: Option<String>,
    charges: Batch,
    compacted: bool,
    refresh: Arc<tokio::sync::Notify>,
    text: String,
}

impl Pending {
    pub(super) fn observe(&mut self, method: &str, params: &Value, at: Timestamp) {
        if method == "thread/compacted"
            || (method == "item/completed"
                && params.pointer("/item/type").and_then(Value::as_str) == Some("contextCompaction"))
        {
            self.compacted = true;
            self.refresh.notify_one();
        }
        if method == "item/completed"
            && params["item"]["type"] == "agentMessage"
            && let Some(text) = params["item"]["text"].as_str()
        {
            // The final structured reply is small. Never keep an oversized
            // response or use an earlier progress message in its place.
            self.text = if text.len() <= 32 * 1024 { text.to_owned() } else { String::new() };
        }
        if method == "turn/started" {
            self.turn = params.pointer("/turn/id").and_then(Value::as_str).map(str::to_owned);
        }
        if method == "thread/settings/updated" {
            self.service_tier =
                params.pointer("/threadSettings/serviceTier").and_then(Value::as_str).map(str::to_owned);
        }
        let failure = self.requests.observe(method, params, at);
        let tokens = (method == "thread/tokenUsage/updated")
            .then(|| self.accounting.usage(None, &params["tokenUsage"]))
            .flatten();
        if let Some(request) =
            if tokens.is_some() { Some(self.requests.finish(at, CallOutcome::Completed)) } else { failure }
        {
            let turn = params.get("turnId").or_else(|| params.pointer("/turn/id")).and_then(Value::as_str);
            let charge = Arc::new(Charge {
                service_tier: self.service_tier.clone(),
                thread: self.thread.clone(),
                turn: turn.map(str::to_owned).or_else(|| self.turn.clone()),
                model: self.model.clone(),
                effort: self.effort.clone(),
                sequence: request.sequence,
                timing: request.timing,
                phase: request.phase,
                outcome: request.outcome,
                tokens,
            });
            // A late usage notification still belongs to the thread,
            // but must not be carried forward into the next turn.
            if self.send.is_some() {
                self.charges.push(charge.clone());
            }
            if let Some(usage) = &self.usage {
                let _ = usage.try_send(charge);
            }
        }
        if method == "model/rerouted"
            && let Some(model) = params["toModel"].as_str()
        {
            self.model = model.to_string();
        }
        if method == "turn/completed"
            && let Some(send) = self.send.take()
        {
            let result = match params["turn"]["status"].as_str() {
                Some("completed") if model_id(&self.model) => Ok(()),
                Some("completed") => Err(problems::MODEL.into()),
                Some("interrupted") => Err("Codex stopped the background task".into()),
                _ => {
                    let info = params.pointer("/turn/error/codexErrorInfo");
                    let kind =
                        info.and_then(|v| v.as_str().or_else(|| v.as_object()?.keys().next().map(String::as_str)));
                    Err(match kind {
                        Some("responseTooManyFailedAttempts")
                            if info
                                .and_then(|v| v.pointer("/responseTooManyFailedAttempts/httpStatusCode"))
                                .and_then(Value::as_u64)
                                == Some(429) =>
                        {
                            CONGESTED
                        }
                        Some("usageLimitExceeded") => problems::LIMIT,
                        Some("unauthorized") => problems::LOGIN,
                        _ => "Codex could not complete the background task",
                    }
                    .into())
                }
            };
            let _ = send.send((self.model.clone(), std::mem::take(&mut self.text), result));
        }
    }
}

pub struct Assignment<'a> {
    pub selected: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub instructions: &'a str,
    pub usage: Usage,
    pub tools: Option<ArchiveTools<'a>>,
}

pub struct ArchiveTools<'a> {
    pub binary: &'a Path,
    pub root: &'a Path,
    pub grant: &'a str,
    pub dream: bool,
}

pub struct Background {
    pub window: Option<u64>,
    refresh: Arc<tokio::sync::Notify>,
    host: Arc<CodexHost>,
    server: Arc<AppServer>,
    thread: String,
    effort: Option<String>,
}

impl CodexHost {
    pub async fn open_background(self: &Arc<Self>, assignment: Assignment<'_>) -> Result<Background, String> {
        // An assisting login already has its own isolated app-server.
        // Apply the same restricted task policy inside that server.
        let server = self.server().await?;
        let list = self.models(&server).await?;
        let provider = self.provider();
        let chosen = list
            .iter()
            .filter(|m| model_id(&m.id) && assignment.selected.is_none_or(|requested| m.id == requested))
            .min_by_key(|m| (provider.custom || (!m.id.contains("mini") && !m.id.contains("luna")), !m.default))
            .ok_or(problems::MODEL)?;
        let effort = match assignment.effort {
            Some(effort) if chosen.efforts.iter().any(|e| e == effort) => Some(effort.to_owned()),
            Some(_) => return Err(problems::MODEL.into()),
            None if provider.custom => None,
            None => chosen.efforts.iter().find(|e| *e == "low").cloned(),
        };
        let (mut config, base) = config::restricted(&server, &self.workdir, assignment.tools.as_ref()).await?;
        let window = super::models::maximum(&self.codex_home, &provider, &chosen.id);
        if let Some(tokens) = window {
            config["model_context_window"] = json!(tokens);
            config["model_auto_compact_token_limit"] = json!(tokens.saturating_mul(4) / 5);
        }
        let archive_instructions = assignment
            .tools
            .as_ref()
            .map(|_| format!("{}\n\n{}", assignment.instructions, super::SCRIPT_OUTPUT.trim_end()));
        let start = server
            .request(
                "thread/start",
                json!({
                    "cwd":self.workdir, "model":chosen.id, "sandbox":"read-only", "approvalPolicy":"never",
                    "environments":[], "ephemeral":true, "config":config,
                    "baseInstructions":base, "developerInstructions":archive_instructions.as_deref().unwrap_or(assignment.instructions),
                }),
            )
            .await?;
        let thread = start
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .ok_or("Codex started a background thread without an id")?
            .to_string();
        let refresh = Arc::new(tokio::sync::Notify::new());
        let archive = Background {
            window,
            refresh: refresh.clone(),
            thread: thread.clone(),
            host: self.clone(),
            effort,
            server: Arc::clone(&server),
        };
        if start.get("model").and_then(Value::as_str).is_some_and(|id| id != chosen.id) {
            return Err(problems::MODEL.into());
        }
        let mut pending = Pending {
            service_tier: start.get("serviceTier").and_then(Value::as_str).map(str::to_owned),
            model: chosen.id.clone(),
            effort: archive.effort.clone(),
            thread: thread.clone(),
            usage: Some(assignment.usage),
            refresh,
            ..Default::default()
        };
        pending.accounting.empty_thread();
        self.lock().background.insert(thread, pending);
        config::ready(&server, &archive.thread, assignment.tools.as_ref().map(|a| a.dream)).await?;
        Ok(archive)
    }
}

impl Background {
    /// A thread stays with the host that created it, even if a login is
    /// removed and later added again at the same path.
    pub fn belongs_to(&self, login: &Arc<CodexHost>) -> bool {
        Arc::ptr_eq(&self.host, login) && self.loaded()
    }

    pub fn selected_model(&self) -> Option<String> {
        self.host.lock().background.get(&self.thread).map(|p| p.model.clone())
    }

    pub fn loaded(&self) -> bool {
        let state = self.host.lock();
        state.background.contains_key(&self.thread)
            && state.server.as_ref().is_some_and(|(server, _)| Arc::ptr_eq(&self.server, server))
    }

    /// A host summary may omit tool replies and topic handles. The
    /// caller can restate its directory without replacing the thread.
    pub async fn compaction(&self) {
        self.refresh.notified().await
    }

    pub fn take_compaction(&self) -> bool {
        self.host.lock().background.get_mut(&self.thread).is_some_and(|pending| std::mem::take(&mut pending.compacted))
    }

    pub async fn start(&self, input: &str, schema: Option<Value>) -> Result<Work, String> {
        let (send, receive) = oneshot::channel();
        let charges = Batch::default();
        let server = {
            let mut state = self.host.lock();
            let pending = state.background.get_mut(&self.thread).ok_or("the Codex background thread closed")?;
            if pending.send.is_some() {
                return Err("the Codex background thread is still working".into());
            }
            pending.send = Some(send);
            pending.turn = None;
            pending.text.clear();
            pending.charges = charges.clone();
            state.server_users += 1;
            ServerUse::new(self.server.clone(), self.host.clone())
        };
        // Codex derives tools again at turn start, independently of thread creation.
        let mut params =
            json!({"threadId":self.thread,"environments":[],"input":[{"type":"text","text":input,"textElements":[]}]});
        if let Some(schema) = schema {
            params["outputSchema"] = schema;
        }
        if let Some(effort) = &self.effort {
            params["effort"] = json!(effort);
        }
        let started = server.request("turn/start", params).await?;
        let turn = started["turn"]["id"].as_str().ok_or("the background turn has no identity")?.to_string();
        Ok(Work { server, thread: self.thread.clone(), turn, charges, receive, done: false })
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        self.host.lock().background.remove(&self.thread);
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let (server, thread) = (self.server.clone(), self.thread.clone());
        fastctx_platform::task::spawn(async move {
            let _ = server.request("thread/unsubscribe", json!({"threadId":thread})).await;
        });
    }
}

/// Retain the server generation only while there is work in flight.
pub struct Work {
    server: ServerUse,
    thread: String,
    turn: String,
    charges: Batch,
    receive: oneshot::Receiver<Receipt>,
    done: bool,
}

impl Work {
    pub fn ended(&self) -> bool {
        self.done
    }

    pub async fn steer(&self, input: &str) -> Result<(), String> {
        let params = json!({"threadId":self.thread, "expectedTurnId":self.turn,
            "input":[{"type":"text","text":input,"textElements":[]}]});
        let result = self.server.request("turn/steer", params).await?;
        if result["turnId"].as_str() != Some(&self.turn) {
            return Err("the background turn ended before accepting words".into());
        }
        Ok(())
    }

    pub async fn finish(&mut self) -> Result<Answer, String> {
        let received = (&mut self.receive).await;
        self.done = true;
        match received {
            Ok((model, text, result)) => Ok(Answer { model, charges: self.charges.take(), text, result }),
            Err(_) => self.charges.interrupted("the Codex background thread closed"),
        }
    }

    pub async fn stop(&mut self) -> Result<Answer, String> {
        let stop = async {
            let _ = self.server.request("turn/interrupt", json!({"threadId":self.thread,"turnId":self.turn})).await;
            self.finish().await
        };
        match tokio::time::timeout(Duration::from_secs(5), stop).await {
            Ok(answer) => answer,
            Err(_) => self.charges.interrupted("the Codex background turn did not stop"),
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if self.done || tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let (server, thread, turn) = (Arc::clone(&self.server), self.thread.clone(), self.turn.clone());
        fastctx_platform::task::spawn(async move {
            let _ = server.request("turn/interrupt", json!({"threadId":thread, "turnId":turn})).await;
        });
    }
}
