//! Each model stays on the computer that owns its login. Only the
//! coordinator sees account records and holds publication authority.
use super::charged::Charged;
use super::{Answer, permit::Permit, policy, remote};
use crate::{Node, antigravity::background as acp};
use fastctx_hosts::codex::background::{self as codex, ArchiveTools};
use fastctx_types::{
    access::HubAccount,
    background::Job,
    memories::{Host, Runner, problems},
};
use std::sync::Arc;

pub(crate) struct Background {
    pub window: Option<u64>,
    inner: Session,
}

enum Session {
    Here(Box<Local>),
    Away(remote::Client),
}

pub(super) struct Local {
    pub permit: Arc<Permit>,
    pub job: Job,
    host: HostSession,
}

enum HostSession {
    Codex(Arc<codex::Background>),
    Antigravity(acp::Session),
}

pub(crate) struct Work {
    inner: Turn,
}

enum Turn {
    Codex(Charged),
    Antigravity(acp::Work),
    Away(remote::Pending),
}

impl Background {
    pub async fn open(
        node: &Arc<Node>,
        account: &HubAccount,
        runner: &Runner,
        job: Job,
        grant: Option<&str>,
        previous: Option<Self>,
    ) -> Result<Self, String> {
        if !super::available(node, account, runner) {
            return Err(problems::WORKBENCH.into());
        }
        if runner.via.is_some() {
            let client = remote::Client::open(node, account, runner, job, grant).await?;
            return Ok(Self { window: client.window, inner: Session::Away(client) });
        }
        if let Some(old) = previous
            && let Session::Here(local) = &old.inner
            && local.job == job
            && local.permit.account == *account
            && &local.permit.runner == runner
            && local.permit.current(node)
            && local.belongs_to(node, runner)
        {
            return Ok(old);
        }
        let local = Local::open(node, account, runner, job, grant).await?;
        Ok(Self { window: local.window(), inner: Session::Here(Box::new(local)) })
    }

    // An idle cache must not hold an open network stream. All turns of
    // one operation (including a long plan and its corrections) stay together.
    pub fn loaded(&self) -> bool {
        match &self.inner {
            Session::Here(local) => local.loaded(),
            Session::Away(_) => false,
        }
    }
    pub fn take_compaction(&mut self) -> bool {
        match &mut self.inner {
            Session::Here(local) => local.take_compaction(),
            Session::Away(c) => c.take_compaction(),
        }
    }
    pub async fn compaction(&self) {
        match &self.inner {
            Session::Here(local) => local.compaction().await,
            Session::Away(c) => c.compaction().await,
        }
    }
    pub async fn start(&mut self, input: &str) -> Result<Work, String> {
        match &mut self.inner {
            Session::Here(local) => local.start(input).await,
            Session::Away(c) => Ok(Work { inner: Turn::Away(c.start(input).await?) }),
        }
    }
}

impl Local {
    pub async fn open(
        node: &Arc<Node>,
        account: &HubAccount,
        runner: &Runner,
        job: Job,
        grant: Option<&str>,
    ) -> Result<Self, String> {
        let permit = Permit::read(node, account, runner).await?;
        if !permit.current(node) {
            return Err(problems::WORKBENCH.into());
        }
        let instructions = policy::instructions(job)?;
        let tools = match (grant, job.archive()) {
            (Some(grant), Some(dream)) => Some(ArchiveTools { binary: &node.fastctx, root: &node.root, grant, dream }),
            (None, None) => None,
            _ => return Err("the background tool policy does not match this task".into()),
        };
        let host = match runner.host {
            Host::Codex => {
                let owner = node.clone();
                let dir = runner.dir.clone();
                let assisting = permit.assisted();
                let login = fastctx_platform::task::blocking(move || owner.codex.session(Some(&dir), assisting))
                    .await
                    .map_err(|_| problems::LOGIN)?;
                let session = login
                    .open_background(codex::Assignment {
                        selected: runner.model.as_deref(),
                        effort: runner.effort.as_deref(),
                        instructions: &instructions,
                        usage: crate::usage::live_usage(node, account, &runner.dir, job.purpose()),
                        tools,
                    })
                    .await
                    .map_err(|e| if e == problems::MODEL { problems::MODEL } else { problems::LOGIN })?;
                HostSession::Codex(Arc::new(session))
            }
            Host::Antigravity => HostSession::Antigravity(acp::open(node, runner, &instructions, tools).await?),
        };
        if !permit.current(node) {
            return Err(problems::WORKBENCH.into());
        }
        Ok(Self { permit, job, host })
    }

    fn belongs_to(&self, node: &Node, runner: &Runner) -> bool {
        match &self.host {
            HostSession::Codex(c) => node.codex.existing(&runner.dir).is_some_and(|login| c.belongs_to(&login)),
            HostSession::Antigravity(a) => a.belongs_to(runner),
        }
    }
    fn loaded(&self) -> bool {
        match &self.host {
            HostSession::Codex(c) => c.loaded(),
            HostSession::Antigravity(a) => a.loaded(),
        }
    }
    pub fn window(&self) -> Option<u64> {
        match &self.host {
            HostSession::Codex(c) => c.window,
            HostSession::Antigravity(a) => a.window(),
        }
    }
    pub fn take_compaction(&mut self) -> bool {
        match &mut self.host {
            HostSession::Codex(c) => c.take_compaction(),
            HostSession::Antigravity(a) => a.take_compaction(),
        }
    }
    pub async fn compaction(&self) {
        match &self.host {
            HostSession::Codex(c) => c.compaction().await,
            HostSession::Antigravity(_) => std::future::pending().await,
        }
    }
    pub fn model(&self) -> Option<String> {
        match &self.host {
            HostSession::Codex(c) => c.selected_model(),
            HostSession::Antigravity(_) => None,
        }
    }

    pub async fn start(&mut self, input: &str) -> Result<Work, String> {
        let slot = self.permit.turn(self.model()).await?;
        let schema = policy::schema(self.job);
        let inner = match &mut self.host {
            HostSession::Codex(c) => {
                Charged::start(c, slot.ok_or(problems::BUSY)?, input, schema).await.map(Turn::Codex)
            }
            HostSession::Antigravity(a) => a.start(input, schema).await.map(Turn::Antigravity),
        }
        .map_err(|_| problems::UNFINISHED)?;
        Ok(Work { inner })
    }
}

impl Work {
    pub async fn finish(&mut self) -> Result<Answer, String> {
        match &mut self.inner {
            Turn::Codex(w) => w.finish().await.map(Answer::from),
            Turn::Antigravity(w) => w.finish().await.map(Answer::from),
            Turn::Away(w) => w.finish().await,
        }
    }
    pub async fn stop(&mut self) -> Result<Answer, String> {
        match &mut self.inner {
            Turn::Codex(w) => w.stop().await.map(Answer::from),
            Turn::Antigravity(w) => w.stop().await.map(Answer::from),
            Turn::Away(w) => w.stop().await,
        }
    }
    pub async fn steer(&self, input: &str) -> Result<(), String> {
        match &self.inner {
            Turn::Codex(w) => w.steer(input).await,
            Turn::Antigravity(w) => w.steer(input).await,
            Turn::Away(w) => w.steer(input).await,
        }
    }
}
