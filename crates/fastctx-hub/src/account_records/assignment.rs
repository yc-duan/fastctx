//! The worker that keeps private records and the computer offering a
//! workbench are independent registrations. Only the former may publish.
use crate::Hub;
use fastctx_net::{
    directory::{Directory, Member},
    memories::{private, routing, runner},
    storage,
};
use fastctx_types::{
    AccountName,
    memories::{Runner, Settings, Station},
};

/// A disabled setting normally ignores the supplied runner. Only the
/// named receiver, with the old computer's signature for that very login,
/// can move a dormant selection. The switch and all other fields stay put.
pub(super) fn dormant(
    access: &super::memories::Access<'_>,
    offer: Option<serde_json::Value>,
    previous: &Runner,
    next: &mut Runner,
) -> Result<(), String> {
    let Some(offer) = offer else {
        next.clone_from(previous);
        return Ok(());
    };
    let proof: fastctx_net::sign::Signed = serde_json::from_value(offer).map_err(|_| "invalid handoff")?;
    let store = access.hub.store();
    let dir = &store.book.directory;
    let ticket = fastctx_net::login_transfer::Ticket::verified(&proof, &store.hub.id, dir)?;
    ticket.check_home(&next.dir)?;
    let target = dir.member(access.from).ok_or("the receiver left the network")?;
    if previous.via.is_some()
        || !previous.host.codex()
        || ticket.agent.as_str() != previous.host.name()
        || ticket.owner != *access.account
        || ticket.target.key != target.key
        || ticket.target.name != *access.from
        || dir.member(&ticket.source.name).is_none_or(|m| storage::id(m) != previous.device)
        || !ticket.homes.contains(&Some(previous.dir.clone()))
    {
        return Err("that handoff is not for this disabled workbench assignment".into());
    }
    let mut moved = previous.clone();
    moved.dir.clone_from(&next.dir);
    moved.machine.clone_from(&target.name);
    moved.device = storage::id(target);
    authorize(dir, access.account, &moved)?;
    *next = moved;
    Ok(())
}

/// An existing assistance can follow its exact grant to a migrated login.
/// The grant is unique to its holder and beneficiary. A new assistance,
/// even to the same provider, does not revive a saved runner.
fn relocated(dir: &Directory, account: &AccountName, choice: &mut Runner) {
    let Some(via) = choice.via.as_ref() else { return };
    let Some(grant) = via.grant.as_ref() else { return };
    if routing::execution(dir, account, choice).is_some() {
        return;
    }
    let mut choices = dir.assists.iter().filter(|row| {
        &row.account == account && row.agent.as_str() == choice.host.name() && row.grants().any(|g| g == grant)
    });
    let Some(row) = choices.next() else { return };
    if choices.next().is_some() {
        return;
    }
    let Some(place) = row.home.as_ref() else { return };
    let Some(device) = dir.member(&row.machine) else { return };
    let Some(operation) = place
        .file_name()
        .and_then(|v| v.to_str())
        .and_then(|leaf| leaf.strip_prefix(choice.host.name()))
        .and_then(|v| v.strip_prefix('-'))
    else {
        return;
    };
    if !fastctx_net::login_transfer::valid_operation(operation)
        || !place.parent().is_some_and(|p| p.ends_with("local-homes"))
        || device.home.as_ref() != Some(&via.owner)
    {
        return;
    }
    let mut next = choice.clone();
    next.dir.clone_from(place);
    next.machine.clone_from(&device.name);
    next.device = storage::id(device);
    if let Some(via) = &mut next.via {
        via.default_login = false;
    }
    if routing::execution(dir, account, &next).is_some() {
        *choice = next;
    }
}

/// A saved worker survives temporary disconnection. A phone may select a
/// login before registering a computer; in that case choose an updated,
/// connected private machine, not a legacy client that ignores handoffs.
pub(super) fn resolve(hub: &Hub, dir: &Directory, account: &AccountName, choice: &mut Runner) {
    relocated(dir, account, choice);
    if let Some(target) = dir
        .member(&choice.machine)
        .filter(|m| storage::id(m) == choice.device)
        .or_else(|| dir.machines().find(|m| storage::id(m) == choice.device))
    {
        choice.machine = target.name.clone();
    }
    let Some(via) = &mut choice.via else { return };
    if let Some(saved) = &mut via.keeper
        && let Some(member) = runner(dir, account, &saved.device)
    {
        saved.machine = member.name.clone();
        return;
    }
    let candidates = dir
        .machines()
        .filter(|m| private(dir, account, &m.name) && storage::id(m) != choice.device)
        .collect::<Vec<_>>();
    let available = {
        let sessions = hub.sessions();
        candidates
            .into_iter()
            .filter(|m| sessions.get(&m.name).is_some_and(|s| s.key == m.key && s.task_handoff))
            .min_by_key(|m| (m.added, &m.name))
    };
    via.keeper = available.map(|m| Station { device: storage::id(m), machine: m.name.clone() });
}

pub(super) fn resolve_all(hub: &Hub, dir: &Directory, account: &AccountName, settings: &mut Settings) {
    resolve(hub, dir, account, &mut settings.runner);
    for worker in settings.by_project.values_mut() {
        resolve(hub, dir, account, worker);
    }
}

/// Publication holds a directory guard. Check only the immutable snapshot,
/// without taking the session lock or reading an account record.
pub(super) fn authorize<'a>(dir: &'a Directory, account: &AccountName, choice: &Runner) -> Result<&'a Member, String> {
    choice.validate()?;
    let target = routing::execution(dir, account, choice).ok_or(routing::UNAVAILABLE)?;
    if let Some(via) = &choice.via
        && let Some(station) = &via.keeper
        && runner(dir, account, &station.device).is_none()
    {
        return Err("choose a private computer owned by this account to hold the assignment".into());
    }
    Ok(target)
}

pub(super) fn assign(hub: &Hub, dir: &Directory, account: &AccountName, choice: &mut Runner) -> Result<(), String> {
    resolve(hub, dir, account, choice);
    let target = authorize(dir, account, choice)?;
    choice.machine = target.name.clone();
    if choice.via.is_some() {
        let keeper = runner(dir, account, choice.worker());
        let sessions = hub.sessions();
        if std::iter::once(target)
            .chain(keeper)
            .any(|m| sessions.get(&m.name).is_some_and(|s| s.key != m.key || !s.task_handoff))
        {
            return Err(fastctx_types::memories::UPGRADE.into());
        }
    }
    Ok(())
}
