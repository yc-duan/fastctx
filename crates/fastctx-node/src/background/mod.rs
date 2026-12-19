//! Sandboxed single-purpose Codex threads. Background features do not
//! share prompts, thread history, credentials, tool grants, or switches.

mod cards;
mod continuity;
mod plans;
mod revisions;
mod sketch;
mod summarize;

const OBSOLETE: &str = "the plan or assignment has changed";

use crate::{Node, leases::Registry};
use fastctx_hosts::codex::background::{self, Background};
use fastctx_net::{
    background::{Assignment, assignment},
    link::Link,
};
use fastctx_types::{
    ResidentId,
    access::{Acting, HubAccount},
    background::Role,
    memories::Runner,
};
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tokio::sync::Semaphore;

pub(crate) use plans::follow;

pub(crate) struct Tasks {
    /// Duplicate requests for a single work item share its saved answer.
    pub reviews: Registry<(HubAccount, ResidentId), Semaphore>,
    slots: Semaphore,
    idle_summaries: Arc<Semaphore>,
}

impl Default for Tasks {
    fn default() -> Self {
        Self { reviews: Registry::default(), slots: Semaphore::new(4), idle_summaries: Arc::new(Semaphore::new(4)) }
    }
}

pub(crate) fn available(node: &Node, runner: &Runner) -> bool {
    crate::logins::workbench::known(node, "codex", &runner.dir) == Some(true)
        && crate::risk::born_refusal(node, &Acting::Here, &"codex".parse().expect("agent"), Some(&runner.dir), &[])
            .is_none()
}

pub(crate) async fn current(node: &Node, link: &Arc<Link>, assigned: &Assignment, role: Role) -> bool {
    let account = &assigned.account;
    if !node.link_of(&account.hub).is_some_and(|l| Arc::ptr_eq(&l, link))
        || !assigned.here(link)
        || role == Role::Plan && !link.view().conversation_plans
        || !available(node, &assigned.settings.runner)
    {
        return false;
    }
    assignment(link, &account.account, role).await.is_ok_and(|active| active.as_ref() == Some(assigned))
}

pub(crate) struct Session<'a> {
    node: &'a Arc<Node>,
    link: &'a Arc<Link>,
    assigned: &'a Assignment,
    role: Role,
    thread: Background,
    plan: Option<(fastctx_types::Address, u64)>,
    painting: Option<Arc<cards::Painting>>,
    _slot: tokio::sync::SemaphorePermit<'a>,
}

impl<'a> Session<'a> {
    pub(crate) async fn open(
        node: &'a Arc<Node>,
        link: &'a Arc<Link>,
        assigned: &'a Assignment,
        role: Role,
        instructions: &str,
    ) -> Result<Self, String> {
        Self::acquire(node, link, assigned, role, instructions, None).await
    }

    async fn acquire(
        node: &'a Arc<Node>,
        link: &'a Arc<Link>,
        assigned: &'a Assignment,
        role: Role,
        instructions: &str,
        prior: Option<Background>,
    ) -> Result<Self, String> {
        let slot = node.background.slots.acquire().await.map_err(|_| "the node is stopping")?;
        let runner = &assigned.settings.runner;
        let (checking, dir) = (node.clone(), runner.dir.clone());
        fastctx_platform::task::blocking(move || crate::logins::listed(&checking, "codex", Some(&dir)))
            .await
            .map_err(|_| "the selected login is not installed")?;
        if !current(node, link, assigned, role).await {
            return Err("the selected workbench login is not available".into());
        }
        let login = node.codex.home(Some(&runner.dir)).map_err(|_| "Codex is not available")?;
        let thread = match prior {
            Some(thread) if thread.belongs_to(&login) => thread,
            _ => login
                .open_background(background::Assignment {
                    selected: runner.model.as_deref(),
                    effort: runner.effort.as_deref(),
                    instructions,
                    usage: crate::usage::live_usage(node, &assigned.account, &runner.dir, role.purpose()),
                    tools: None,
                })
                .await
                .map_err(|error| {
                    if error.contains("GPT model") {
                        "the selected GPT model or effort is unavailable"
                    } else {
                        "could not start a restricted Codex thread"
                    }
                })?,
        };
        Ok(Self { node, link, assigned, role, thread, plan: None, painting: None, _slot: slot })
    }

    pub(super) fn window(&self) -> usize {
        self.thread.window.unwrap_or(128_000).min(1_048_576) as usize
    }

    pub(crate) async fn ask(&mut self, input: &str, schema: Value) -> Result<String, String> {
        let Self { node, link, assigned, role, .. } = *self;
        let mut status = link.subscribe();
        let mut changes = link.record_changes();
        let mut views = node.views.subscribe();
        if !current(node, link, assigned, role).await {
            return Err("the background assignment changed".into());
        }
        if let Some((owner, revision)) = &self.plan
            && (!fastctx_net::background::pending(link, assigned, &owner.resident, *revision).await?
                || !fastctx_net::memories::private(&link.view(), &assigned.account.account, &owner.machine))
        {
            return Err(OBSOLETE.into());
        }
        let mut turn = self.thread.start(input, Some(schema)).await.map_err(|_| "Codex could not start this task")?;
        let deadline = tokio::time::sleep(Duration::from_secs(180));
        tokio::pin!(deadline);
        let mut check = tokio::time::interval(Duration::from_secs(2));
        check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut obsolete = false;
        let answer = loop {
            tokio::select! {
                answer=turn.finish()=>break answer?,
                ()=&mut deadline=>break turn.stop().await?,
                _=status.changed()=>break turn.stop().await?,
                _=check.tick()=>{},
                result=views.changed()=>if result.is_err(){break turn.stop().await?},
                result=changes.recv()=>match result {
                    Ok(Some(change)) if change.account==assigned.account.account &&
                        self.plan.as_ref().is_some_and(|(owner,version)|change.metadata.key==owner.resident.as_str()
                            && (change.metadata.kind==fastctx_types::plan::KIND && (change.metadata.deleted || self.painting.is_none() && change.metadata.version!=*version)
                                || change.metadata.kind==fastctx_types::owned_records::KIND && change.metadata.deleted))=>{
                            obsolete=true;
                            break turn.stop().await?
                        },
                    Ok(Some(change)) if change.account!=assigned.account.account
                        || change.metadata.kind!=fastctx_types::background::SETTINGS
                        || change.metadata.key!=role.key()
                        || !change.metadata.deleted && change.metadata.version<=assigned.version=>continue,
                    // A directory refresh calls for a local permission check.
                    // It does not itself revoke this turn.
                    Ok(None)=>{},
                    _=>break turn.stop().await?,
                },
            }
            // A newer plan supersedes the text immediately. The artist can
            // finish the same scene until the new summary replaces it.
            if self.painting.as_ref().is_some_and(|p| p.cancelled())
                || self.plan.as_ref().is_some_and(|(owner, _)| {
                    !fastctx_net::memories::private(&link.view(), &assigned.account.account, &owner.machine)
                })
            {
                obsolete = true;
                break turn.stop().await?;
            }
            if !assigned.here(link)
                || role == Role::Plan && !link.view().conversation_plans
                || !available(node, &assigned.settings.runner)
            {
                break turn.stop().await?;
            }
        };
        let (ledger, account, dir) = (node.clone(), assigned.account.clone(), assigned.settings.runner.dir.clone());
        let output = fastctx_platform::task::blocking(move || {
            crate::usage::background(&ledger, &account, &dir, &answer, role.purpose())
                .map_err(|_| "could not save background usage".to_string())?;
            if obsolete {
                return Err(OBSOLETE.to_string());
            }
            answer.result?;
            Ok::<_, String>(answer.text)
        })
        .await?;
        if !current(node, link, assigned, role).await {
            return Err("the background assignment changed".into());
        }
        Ok(output)
    }
}
