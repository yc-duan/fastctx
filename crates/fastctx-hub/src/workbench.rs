//! Whether one of each machine's logins has the workbench open
//! (`world-layers.md`), as its heartbeats tell: told beside its presence to
//! those who own it, as it changes, and kept while it is away, since nothing
//! but the machine itself changes it.

use fastctx_types::MachineName;

use crate::Hub;
use fastctx_net::sign::PublicKey;

/// The last report is a display hint while offline, never a live grant.
pub(crate) struct Report {
    key: PublicKey,
    generation: u64,
    workbench: Option<bool>,
    desktop_target: Option<bool>,
}

pub(crate) fn opened(hub: &Hub, name: &MachineName, key: PublicKey, generation: u64, desktop_target: Option<bool>) {
    let mut reports = hub.workbench.lock();
    let workbench = reports.get(name).filter(|r| r.key == key).and_then(|r| r.workbench);
    reports.insert(name.clone(), Report { key, generation, workbench, desktop_target });
}

/// `name` told `told` with a heartbeat; none from a release that does not
/// tell it, or a node that does not know yet.
pub(crate) fn heard(hub: &Hub, name: &MachineName, generation: u64, told: Option<bool>) {
    let Some(told) = told else { return };
    let before = {
        let mut reports = hub.workbench.lock();
        let Some(report) = reports.get_mut(name).filter(|r| r.generation == generation) else { return };
        report.workbench.replace(told)
    };
    if before != Some(told) {
        hub.present(name);
    }
}

/// A name alone does not identify the computer that made a report.
pub(crate) fn of(hub: &Hub, member: &fastctx_net::directory::Member) -> (Option<bool>, Option<bool>) {
    hub.workbench
        .lock()
        .get(&member.name)
        .filter(|r| r.key == member.key)
        .map(|r| (r.workbench, r.desktop_target))
        .unwrap_or_default()
}

/// `name`'s session `generation` told with a heartbeat the numbers its
/// answers to others stand at (`fastctx_types::numbers`): told beside its
/// presence to whoever may ask it for each kind, as they move, so one keeping
/// what it answered asks again then and not before. None from a release that
/// does not tell them.
pub(crate) fn numbers_heard(
    hub: &Hub,
    name: &MachineName,
    generation: u64,
    told: Option<fastctx_types::numbers::Numbers>,
) {
    let Some(told) = told else { return };
    let previous = {
        let mut sessions = hub.sessions();
        let Some(session) = sessions.get_mut(name).filter(|session| session.generation == generation) else {
            return;
        };
        session.numbers.replace(told)
    };
    if previous != Some(told) {
        hub.present_numbers(name, previous.unwrap_or_default(), told);
    }
}
