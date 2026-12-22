//! What the accounts logged in on this computer are to a machine: whose it
//! is, which of them it is in the hands of, and which of them a login of an
//! agent there assists.

use std::path::Path;

use fastctx_types::access::HubAccount;
use fastctx_types::accounts::{AssistSeen, HubAccounts, Level, PlanSeen};
use fastctx_types::world::WorldNow;
use fastctx_types::{AgentName, MachineName};

/// Every account this computer is logged in to, hub by hub.
pub fn logins(world: &WorldNow) -> Vec<HubAccount> {
    world
        .accounts
        .hubs
        .iter()
        .flat_map(|hub| hub.logins.iter().map(|account| HubAccount { hub: hub.hub.clone(), account: account.clone() }))
        .collect()
}

/// Whether `login` is one of this computer's.
pub fn mine(world: &WorldNow, login: &HubAccount) -> bool {
    world.accounts.hubs.iter().any(|hub| hub.hub == login.hub && hub.logins.contains(&login.account))
}

/// The hub `login` is an account of, as this computer's accounts see it.
pub fn hub<'a>(world: &'a WorldNow, login: &HubAccount) -> Option<&'a HubAccounts> {
    world.accounts.hubs.iter().find(|hub| hub.hub == login.hub)
}

/// The login `machine` is its account's own under: this computer's on a hub
/// it is registered on, or the one that registered another.
pub fn owner(world: &WorldNow, machine: &MachineName) -> Option<HubAccount> {
    logins(world).into_iter().find(|login| {
        world.nodes.hubs.iter().filter(|hub| hub.hub == login.hub).any(|hub| {
            if *machine == world.here {
                hub.home.as_ref() == Some(&login.account)
            } else {
                hub.machines.iter().any(|node| node.name == *machine && node.owner.as_ref() == Some(&login.account))
            }
        })
    })
}

/// The login `machine` is in the hands of: its owner's first, or one it is
/// shared with whole, who manages it as its owner does. A visitor's machine
/// is in its owner's hands alone.
pub fn holder(world: &WorldNow, machine: &MachineName) -> Option<HubAccount> {
    if let Some(owner) = owner(world, machine) {
        return Some(owner);
    }
    if *machine == world.here {
        return None;
    }
    logins(world).into_iter().find(|login| {
        let Some(hub) = hub(world, login) else { return false };
        let owner = world
            .nodes
            .hubs
            .iter()
            .filter(|nodes| nodes.hub == login.hub)
            .flat_map(|nodes| nodes.machines.iter())
            .find(|node| node.name == *machine)
            .and_then(|node| node.owner.as_ref());
        let visitors = owner.is_some_and(|owner| {
            hub.accounts.iter().any(|account| account.name == *owner && account.level == Level::Visitor)
        });
        !visitors && hub.shares.iter().any(|share| share.machine == *machine && share.account == login.account)
    })
}

/// Whether `login` is its hub's super administrator, and not locked.
pub fn is_super(world: &WorldNow, login: &HubAccount) -> bool {
    hub(world, login).is_some_and(|hub| {
        hub.accounts
            .iter()
            .any(|account| account.name == login.account && account.level == Level::Super && !account.locked)
    })
}

/// Whether the login given as `home` (its directory, none for the default
/// one) is the one a machine says as `dir`: written alike, but for case and
/// slashes on a machine that writes paths either way.
pub fn same_home(home: Option<&Path>, dir: Option<&Path>) -> bool {
    let plain = |path: &Path| path.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    match (home, dir) {
        (Some(home), Some(dir)) => plain(home) == plain(dir),
        (None, None) => true,
        _ => false,
    }
}

/// The assistances of one login of `agent` on `machine`, each with the hub
/// that keeps it; `home` is the login's directory, none for the default one.
pub fn assists<'a>(
    world: &'a WorldNow,
    machine: &MachineName,
    agent: &AgentName,
    home: Option<&Path>,
) -> Vec<(&'a HubAccounts, &'a AssistSeen)> {
    world
        .accounts
        .hubs
        .iter()
        .flat_map(|hub| hub.assists.iter().map(move |assist| (hub, assist)))
        .filter(|(_, assist)| {
            assist.machine == *machine && assist.agent == *agent && same_home(assist.home.as_deref(), home)
        })
        .collect()
}

/// Whether one assisted manages the login with its owner: as the hub says,
/// and, where it keeps no such word yet, one given no limit.
pub fn manages(assist: &AssistSeen) -> bool {
    assist.manages.unwrap_or(
        assist.agent.as_str() == "claude"
            && assist.share.is_none()
            && assist.weekly.is_none()
            && assist.daily.is_none(),
    )
}

/// The account of this computer the login assists, and how.
pub fn lent<'a>(
    world: &'a WorldNow,
    machine: &MachineName,
    agent: &AgentName,
    home: Option<&Path>,
) -> Option<(HubAccount, &'a AssistSeen)> {
    assists(world, machine, agent, home).into_iter().find_map(|(hub, assist)| {
        let login = HubAccount { hub: hub.hub.clone(), account: assist.account.clone() };
        hub.logins.contains(&assist.account).then_some((login, assist))
    })
}

/// The plan the hub's super administrator set on a login that names none.
pub fn plan<'a>(
    world: &'a WorldNow,
    machine: &MachineName,
    agent: &AgentName,
    home: Option<&Path>,
) -> Option<&'a PlanSeen> {
    world
        .accounts
        .hubs
        .iter()
        .flat_map(|hub| hub.plans.iter())
        .find(|plan| plan.machine == *machine && plan.agent == *agent && same_home(plan.home.as_deref(), home))
}

/// Whether the network's administrator allowed direct connections to
/// `machine`.
pub fn allows_direct(world: &WorldNow, machine: &MachineName) -> bool {
    world
        .accounts
        .hubs
        .iter()
        .any(|hub| hub.members.iter().any(|member| member.name == *machine && !member.direct.is_empty()))
}
