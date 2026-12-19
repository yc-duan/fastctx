//! A single assignment surface for the two workbench hosts. Each host
//! executes locally and owns its own cancellation and accounting boundaries.
use crate::{Node, antigravity::background as acp};
use fastctx_hosts::codex::background::{self as codex, Answer, ArchiveTools};
use fastctx_types::{
    access::HubAccount,
    memories::{Host, Runner, problems},
};
use serde_json::Value;
use std::sync::Arc;

pub(crate) struct Background {
    pub window: Option<u64>,
    inner: Session,
}
enum Session {
    Codex(codex::Background),
    Antigravity(acp::Session),
}
pub(crate) enum Work {
    Codex(codex::Work),
    Antigravity(acp::Work),
}

impl Background {
    pub async fn open(
        node: &Arc<Node>,
        account: &HubAccount,
        runner: &Runner,
        purpose: &'static str,
        instructions: &str,
        tools: Option<ArchiveTools<'_>>,
        previous: Option<Self>,
    ) -> Result<Self, String> {
        if !super::available(node, runner) {
            return Err(problems::WORKBENCH.into());
        }
        let (checking, dir, host) = (node.clone(), runner.dir.clone(), runner.host);
        fastctx_platform::task::blocking(move || crate::logins::listed(&checking, host.name(), Some(&dir)))
            .await
            .map_err(|_| problems::LOGIN)?;
        let inner = match host {
            Host::Codex => {
                let login = node.codex.home(Some(&runner.dir)).map_err(|_| problems::LOGIN)?;
                if let Some(old) = previous
                    && matches!(&old.inner,Session::Codex(c) if c.belongs_to(&login))
                {
                    return Ok(old);
                }
                let session = login
                    .open_background(codex::Assignment {
                        selected: runner.model.as_deref(),
                        effort: runner.effort.as_deref(),
                        instructions,
                        usage: crate::usage::live_usage(node, account, &runner.dir, purpose),
                        tools,
                    })
                    .await
                    .map_err(|error| {
                        if error == problems::MODEL {
                            problems::MODEL
                        } else {
                            "could not start a restricted Codex thread"
                        }
                    })?;
                Session::Codex(session)
            }
            Host::Antigravity => {
                if let Some(old) = previous
                    && matches!(&old.inner,Session::Antigravity(c) if c.belongs_to(runner))
                {
                    return Ok(old);
                }
                Session::Antigravity(acp::open(node, runner, instructions, tools).await?)
            }
        };
        let window = match &inner {
            Session::Codex(c) => c.window,
            Session::Antigravity(c) => c.window(),
        };
        Ok(Self { inner, window })
    }
    pub fn loaded(&self) -> bool {
        match &self.inner {
            Session::Codex(c) => c.loaded(),
            Session::Antigravity(a) => a.loaded(),
        }
    }
    pub fn take_compaction(&mut self) -> bool {
        match &mut self.inner {
            Session::Codex(c) => c.take_compaction(),
            Session::Antigravity(a) => a.take_compaction(),
        }
    }
    pub async fn compaction(&self) {
        match &self.inner {
            Session::Codex(c) => c.compaction().await,
            Session::Antigravity(_) => std::future::pending().await,
        }
    }
    pub async fn start(&mut self, input: &str, schema: Option<Value>) -> Result<Work, String> {
        match &mut self.inner {
            Session::Codex(c) => c.start(input, schema).await.map(Work::Codex),
            Session::Antigravity(a) => a.start(input, schema).await.map(Work::Antigravity),
        }
    }
}
impl Work {
    pub async fn finish(&mut self) -> Result<Answer, String> {
        match self {
            Self::Codex(w) => w.finish().await,
            Self::Antigravity(w) => w.finish().await,
        }
    }
    pub async fn stop(&mut self) -> Result<Answer, String> {
        match self {
            Self::Codex(w) => w.stop().await,
            Self::Antigravity(w) => w.stop().await,
        }
    }
    pub async fn steer(&self, input: &str) -> Result<(), String> {
        match self {
            Self::Codex(w) => w.steer(input).await,
            Self::Antigravity(w) => w.steer(input).await,
        }
    }
}
