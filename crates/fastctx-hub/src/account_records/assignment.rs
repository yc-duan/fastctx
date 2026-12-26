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

/// A saved worker survives temporary disconnection. A phone may select a
/// login before registering a computer; in that case choose an updated,
/// connected private machine, not a legacy client that ignores handoffs.
pub(super) fn resolve(hub: &Hub, dir: &Directory, account: &AccountName, choice: &mut Runner) {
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
