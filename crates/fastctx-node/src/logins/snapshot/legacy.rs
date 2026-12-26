//! The older reply is persisted with the projection, including file existence.
use super::part;
use crate::{Node, agents};
use fastctx_hosts::inventory::walk;
use fastctx_types::{
    agents::{AgentProgram, AgentsReply, Fact, ProgramSource},
    logins::MachineLogins,
};
use std::{collections::HashMap, sync::Arc, time::Duration};

pub(super) async fn project(node: &Arc<Node>, value: &MachineLogins) -> AgentsReply {
    let reading = value.clone();
    match part(node, "projecting the older login reply", Duration::from_secs(2), move || {
        Ok(agents::reply(reading, |login| {
            if login.launcher.is_none()
                && let Some(fastctx_types::logins::Drift::Changed { reason, .. }) = &login.drift
                && reason.starts_with("reading the login's program failed:")
            {
                return Fact::failed(reason);
            }
            Fact::known(login.launcher.as_ref().map(|launcher| AgentProgram {
                path: launcher.path.clone(),
                source: if launcher.desktop_app { ProgramSource::DesktopApp } else { ProgramSource::Path },
                exists: fastctx_platform::disk::is_file(&launcher.path),
            }))
        }))
    })
    .await
    {
        Ok(reply) => reply,
        Err(error) => agents::reply(value.clone(), |_| Fact::failed(&error.message)),
    }
}

pub(super) fn overlay(value: &MachineLogins, prior: Option<&AgentsReply>) -> AgentsReply {
    let Some(prior) = prior else {
        return agents::reply(value.clone(), |_| {
            Fact::unavailable("the program's existence has not been projected yet")
        });
    };
    let mut reply = prior.clone();
    reply.machine = value.machine.clone();
    if let Some(scan) = &value.scan {
        reply.checked_at = scan.started_at;
    }
    let mut rows = HashMap::new();
    for agent in crate::logins::WORKBENCH {
        let Some(side) = value.of(agent) else { continue };
        rows.extend(side.listed.iter().chain(&side.candidates).map(|login| ((agent, walk::key(&login.dir)), login)));
    }
    for facts in &mut reply.agents {
        if facts.agent.as_str() == crate::antigravity::HOST {
            facts.limits = Fact::unavailable("no current usage reading");
        }
        let Some(home) = &facts.home else { continue };
        if let Some(login) = rows.get(&(facts.agent.as_str(), walk::key(&home.dir))) {
            let (identity, account) = agents::identity_facts(login);
            facts.login = identity;
            facts.account = account;
            facts.limits = login.limits.clone();
            facts.drift = login.drift.clone();
            facts.workbench = login.workbench;
        }
    }
    reply
}

/// Reuse the workbench's actual program check; do not stat files in a picker.
pub(super) fn programs(value: &mut MachineLogins, projected: &AgentsReply) {
    let rows = projected
        .agents
        .iter()
        .filter_map(|row| {
            let key = (row.agent.as_str(), walk::key(&row.home.as_ref()?.dir));
            let usable = match &row.program {
                Fact::Known { value } => value.as_ref().is_some_and(|v| v.exists),
                _ => true,
            };
            Some((key, usable))
        })
        .collect::<HashMap<_, _>>();
    for (name, side) in [("codex", &mut value.codex), ("claude", &mut value.claude)]
        .into_iter()
        .chain(value.others.iter_mut().map(|(k, v)| (k.as_str(), v)))
    {
        for login in &mut side.listed {
            login.program_ready = rows.get(&(name, walk::key(&login.dir))).copied();
        }
    }
}
