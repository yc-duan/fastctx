//! One official ACP process per background thread. No interactive resident,
//! shell, forwarded account MCP servers or shared project working directory.
mod profile;
use super::preferences;
use crate::Node;
use fastctx_hosts::{
    acp::{Conversation, antigravity::session_meta},
    codex::background::{Answer, ArchiveTools, Charge},
};
use fastctx_types::{
    agents::SessionOptions,
    memories::{Runner, problems},
    session::TurnHow,
    usage_calls::{CallOutcome, CallPhase, CallTiming},
};
use jiff::Timestamp;
pub(crate) use profile::release;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

pub(crate) struct Session {
    agent: Arc<Conversation>,
    runner: Runner,
    workspace: profile::Workspace,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.agent.kill();
    }
}

pub(crate) async fn open(
    node: &Arc<Node>,
    runner: &Runner,
    instructions: &str,
    tools: Option<ArchiveTools<'_>>,
) -> Result<Session, String> {
    let (owner, dir) = (node.clone(), runner.dir.clone());
    let archive = tools.map(|t| (t.grant.to_owned(), t.dream));
    let needs_tools = archive.is_some();
    let (launch, workspace) = fastctx_platform::task::blocking(move || profile::prepare(&owner, &dir, archive)).await?;
    let (agent, events) = Conversation::start(launch, Arc::new(|_| {}))
        .await
        .map_err(|_| "could not start the Antigravity background agent")?;
    // Prompt results and usage are on the turn receipt. Do not retain a
    // second queue of stream deltas for a hidden assignment.
    drop(events);
    let session = Session { agent, runner: runner.clone(), workspace };
    let agent = &session.agent;
    let meta =
        session_meta(agent.greeting(), instructions).ok_or("this Antigravity version cannot accept the assignment")?;
    agent.new_session(&session.workspace.0, Some(meta)).await.map_err(|_| {
        if agent.signed_out() { problems::LOGIN } else { "could not open an Antigravity background session" }
    })?;
    if needs_tools {
        session.workspace.ready(agent).await?;
    }
    let options =
        SessionOptions { model: runner.model.clone(), reasoning_effort: runner.effort.clone(), ..Default::default() };
    preferences::apply(node, agent, &options, None).await.map_err(|_| problems::MODEL)?;
    let offered = agent.options();
    for (name, wanted) in [("model", &runner.model), ("thought_level", &runner.effort)] {
        if let Some(wanted) = wanted
            && preferences::current(&offered, name).as_ref() != Some(wanted)
        {
            return Err(problems::MODEL.into());
        }
    }
    let (writer, dir) = (node.clone(), runner.dir.clone());
    fastctx_platform::task::blocking(move || super::models::remember(&writer, &dir, &offered)).await;
    Ok(session)
}
impl Session {
    pub fn loaded(&self) -> bool {
        self.agent.gone().is_none()
    }
    pub fn belongs_to(&self, runner: &Runner) -> bool {
        self.loaded() && &self.runner == runner
    }
    pub fn window(&self) -> Option<u64> {
        self.agent.context().and_then(|(_, n)| n)
    }
    pub fn take_compaction(&self) -> bool {
        false
    }
    pub async fn start(&self, input: &str, schema: Option<Value>) -> Result<Work, String> {
        let structured = schema.is_some();
        let text = match schema {
            Some(shape) => format!(
                "Complete the assigned task. Return exactly one JSON value matching this schema, without Markdown or commentary.\n{shape}\nInput data\n{input}"
            ),
            None => input.to_owned(),
        };
        let started = Timestamp::now();
        let sent = self
            .agent
            .prompt(vec![json!({"type":"text","text":text})])
            .await
            .map_err(|_| "Antigravity could not start the background work")?;
        if sent.joined {
            return Err("the previous background task is still active".into());
        }
        Ok(Work { agent: self.agent.clone(), turn: sent.turn, started, structured, done: false })
    }
}

pub(crate) struct Work {
    agent: Arc<Conversation>,
    turn: String,
    started: Timestamp,
    structured: bool,
    done: bool,
}

impl Work {
    pub async fn steer(&self, input: &str) -> Result<(), String> {
        let sent = self
            .agent
            .prompt_into_running(vec![json!({"type":"text","text":input})])
            .await
            .map_err(|_| "Antigravity could not accept the update")?;
        if sent.is_none_or(|s| s.turn != self.turn) {
            return Err("the task already ended".into());
        }
        Ok(())
    }
    pub async fn stop(&mut self) -> Result<Answer, String> {
        let _ = self.agent.cancel(&self.turn);
        match tokio::time::timeout(Duration::from_secs(5), self.finish()).await {
            Ok(result) => result,
            Err(_) => {
                self.agent.kill_turn(&self.turn);
                Err("Antigravity did not stop in time".into())
            }
        }
    }
    pub async fn finish(&mut self) -> Result<Answer, String> {
        let end = self.agent.turn_end(&self.turn).await.ok_or("the Antigravity background agent closed")?;
        self.done = true;
        let facts = end.facts.unwrap_or_default();
        let model = facts.models.last().cloned().unwrap_or_default();
        let outcome = match end.how {
            TurnHow::Completed => CallOutcome::Completed,
            TurnHow::Interrupted => CallOutcome::Interrupted,
            _ => CallOutcome::Failed,
        };
        let charge = Charge {
            service_tier: None,
            thread: self.agent.session().unwrap_or_default(),
            turn: Some(self.turn.clone()),
            sequence: 1,
            model: model.clone(),
            effort: preferences::current(&self.agent.options(), "thought_level"),
            timing: CallTiming {
                started_at: Some(self.started),
                first_at: None,
                ended_at: Timestamp::now(),
                approximate: true,
            },
            phase: CallPhase::Finished,
            outcome,
            tokens: facts.tokens,
        };
        let mut result =
            if end.how == TurnHow::Completed { Ok(()) } else { Err("Antigravity did not finish the task".into()) };
        let mut text = end.last_message.unwrap_or_default();
        if self.structured {
            let input = text.trim();
            let body = input
                .strip_prefix("```json")
                .or_else(|| input.strip_prefix("```"))
                .and_then(|v| v.strip_suffix("```"))
                .unwrap_or(input)
                .trim();
            text = body.to_owned();
            if text.len() > 32 * 1024 || serde_json::from_str::<Value>(&text).is_err() {
                result = Err("Antigravity did not return the requested JSON".into());
            }
        }
        Ok(Answer { model, charges: vec![Arc::new(charge)], result, text })
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if !self.done {
            self.agent.kill_turn(&self.turn);
        }
    }
}
