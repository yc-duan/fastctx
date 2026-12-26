//! Resolve the actual login where it runs, under the originating account.
//! Keep the birth evidence for as long as this host can receive work.
use crate::{Node, assists, homes, logins, purges, turn_slots};
use fastctx_types::{
    AgentName,
    access::{Acting, HubAccount},
    logins::LoginId,
    memories::{Runner, problems},
    residents::BornAs,
};
use std::{
    path::PathBuf,
    sync::{Arc, Weak},
};

pub(super) struct Permit {
    node: Weak<Node>,
    pub account: HubAccount,
    pub runner: Runner,
    acting: Acting,
    agent: AgentName,
    home: Option<PathBuf>,
    born: Vec<BornAs>,
    id: Option<LoginId>,
}

impl Permit {
    pub async fn read(node: &Arc<Node>, account: &HubAccount, runner: &Runner) -> Result<Arc<Self>, String> {
        let agent = runner.host.name().parse::<AgentName>().expect("a workbench host");
        let acting = Acting::one(account.hub.clone(), account.account.clone());
        let (owner, account, runner) = (node.clone(), account.clone(), runner.clone());
        let inspect = acting.clone();
        assists::preparing(node, &acting, move || {
            let home = homes::listed(&owner, agent.as_str(), Some(&runner.dir))?;
            logins::workbench::may_start(&owner, &inspect, agent.as_str(), home.as_deref())?;
            let born = assists::born_as(&owner, &inspect, &agent, home.as_deref())?;
            let id = runner.host.codex().then(|| logins::ids::codex_born(&owner, home.as_deref())).flatten();
            assists::evidenced(&born, id.as_ref())?;
            Ok(Arc::new(Self {
                node: Arc::downgrade(&owner),
                account: account.clone(),
                runner: runner.clone(),
                acting: inspect.clone(),
                agent: agent.clone(),
                home,
                born,
                id,
            }))
        })
        .await
        .map_err(|_| problems::WORKBENCH.into())
    }

    pub fn assisted(&self) -> bool {
        self.born.iter().any(|b| b.assisted)
    }

    pub fn current(&self, node: &Node) -> bool {
        let Some(link) = node.link_of(&self.account.hub) else { return false };
        let view = link.view();
        link.view_current()
            && view
                .account(&self.account.account)
                .is_some_and(|a| !a.locked && self.born.iter().all(|b| b.generation == a.opened))
            && fastctx_net::memories::routing::execution(&view, &self.account.account, &self.runner)
                .is_some_and(|m| m.name == view.me)
            && self.assisted() == self.runner.via.as_ref().is_some_and(|via| via.grant.is_some())
            && logins::workbench::known(node, self.agent.as_str(), &self.runner.dir) == Some(true)
            && crate::risk::born_refusal(node, &self.acting, &self.agent, self.home.as_deref(), &self.born).is_none()
    }

    pub async fn turn(self: &Arc<Self>, model: Option<String>) -> Result<Option<turn_slots::Reservation>, String> {
        self.authorize(model, true).await
    }

    pub async fn ongoing(self: &Arc<Self>, model: Option<String>) -> Result<(), String> {
        self.authorize(model, false).await.map(|_| ())
    }

    async fn authorize(
        self: &Arc<Self>,
        model: Option<String>,
        starting: bool,
    ) -> Result<Option<turn_slots::Reservation>, String> {
        let Some(node) = self.node.upgrade() else { return Err(problems::WORKBENCH.into()) };
        let permit = self.clone();
        fastctx_platform::task::blocking(move || {
            let a = &permit.account;
            let dir = &permit.runner.dir;
            let home = permit.home.as_deref();
            if !permit.current(&node)
                || !homes::listed(&node, permit.agent.as_str(), Some(dir)).is_ok_and(|current| current == permit.home)
                || assists::still_born_as(&node, &permit.acting, &permit.agent, home, &permit.born).is_err()
                || purges::closed(&node, &permit.born)
            {
                return Err(problems::WORKBENCH.to_owned());
            }
            if !permit.runner.host.codex() {
                return Ok(None);
            }
            if logins::ids::codex_born(&node, home) != permit.id {
                return Err(problems::LOGIN.into());
            }
            if let Some(grant) = permit.runner.via.as_ref().and_then(|via| via.grant.as_ref()) {
                let link = node.link_of(&a.hub).ok_or(problems::WORKBENCH)?;
                let view = link.view();
                let rule = homes::assistance(&node, &view, &a.account, &view.me, &permit.agent, home)
                    .map_err(|_| problems::WORKBENCH)?
                    .filter(|r| r.grants().any(|g| g == grant))
                    .ok_or(problems::WORKBENCH)?;
                if !crate::usage::background_allowed(&node, a, dir, model.as_deref().ok_or(problems::MODEL)?, rule) {
                    return Err(problems::LIMIT.into());
                }
            }
            if !starting {
                return Ok(None);
            }
            let slot = turn_slots::reserve(&node, &permit.agent, dir).ok_or(problems::BUSY)?;
            if !permit.current(&node) {
                return Err(problems::WORKBENCH.into());
            }
            Ok(Some(slot))
        })
        .await
    }
}
