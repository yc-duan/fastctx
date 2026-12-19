//! Integrations are withdrawn before program or restoration data can go.
//! A checkpoint keeps the identities it started with, even after receipts
//! disappear. An older checkpoint can still lack configuration adapters.
use crate::{Action, Request, Step};
use fastctx_install::{agents, apply};
use fastctx_types::uninstall::Item;
use std::collections::BTreeSet;

fn connected(places: &apply::Places) -> anyhow::Result<Vec<apply::AgentIntegration>> {
    Ok(apply::uninstall_agents(places)?
        .into_iter()
        .map(|(name, home)| apply::AgentIntegration { name, home })
        .collect())
}

fn planned(request: &Request) -> BTreeSet<String> {
    request
        .steps
        .iter()
        .filter_map(|step| match &step.action {
            Action::Agent(agent) => Some(agent.id()),
            _ => None,
        })
        .collect()
}

/// Insert missing withdrawals before deleting their receipts or executable.
/// Keep all existing step ids: progress may already refer to any of them.
pub(crate) fn include(request: &mut Request, places: &apply::Places) -> anyhow::Result<()> {
    let mut known = planned(request);
    let at = request
        .steps
        .iter()
        .position(|step| matches!(step.action, Action::Programs | Action::Path))
        .unwrap_or(request.steps.len());
    let mut pending = Vec::new();
    for integration in connected(places)? {
        let id = integration.id();
        if !known.insert(id.clone()) {
            continue;
        }
        let title = agents::find(&integration.name).map_or(integration.name.as_str(), |agent| agent.title);
        let item = Item {
            id,
            kind: "agent".into(),
            what: format!("Withdraw the {title} integration"),
            location: Some(format!("{title} · {}", integration.home.display())),
            admin: false,
        };
        pending.push(Step { item, action: Action::Agent(integration) });
    }
    request.plan.steps.splice(at..at, pending.iter().map(|step| step.item.clone()));
    request.steps.splice(at..at, pending);
    Ok(())
}

/// Called while configuration writers are excluded. An interrupted removal
/// may already have retired some receipts. Only a fresh plan needs an
/// exact match, including connections the user withdrew after preview.
pub(crate) fn check(request: &Request, places: &apply::Places, resuming: bool) -> anyhow::Result<()> {
    anyhow::ensure!(
        !places.root.join("applied-files-pending.json").try_exists()?,
        "an interrupted connection change still needs to be settled before uninstall"
    );
    let expected = planned(request);
    let actual: BTreeSet<_> = connected(places)?.iter().map(apply::AgentIntegration::id).collect();
    let hosts = apply::integrations(places)?;
    let expected_hosts = request
        .steps
        .iter()
        .filter_map(|step| match &step.action {
            Action::Host(host) => Some(host),
            _ => None,
        })
        .collect::<Vec<_>>();
    anyhow::ensure!(
        actual.is_subset(&expected)
            && hosts.iter().all(|home| expected_hosts.contains(&home))
            && (resuming || (actual == expected && expected_hosts.iter().all(|home| hosts.contains(home)))),
        "the removal list changed; review it again"
    );
    Ok(())
}

pub(crate) fn remember(request: &Request, places: &apply::Places) -> anyhow::Result<()> {
    if !request.plan.everything {
        let mut hosts = Vec::new();
        let mut agents = Vec::new();
        for step in &request.steps {
            match &step.action {
                Action::Host(home) => hosts.push(home.clone()),
                Action::Agent(agent) => agents.push(agent.clone()),
                _ => {}
            }
        }
        apply::remember_withdrawn(places, &hosts)?;
        apply::remember_agents(places, &agents)?;
    }
    Ok(())
}
