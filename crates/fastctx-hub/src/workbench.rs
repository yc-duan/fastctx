//! Whether one of each machine's logins has the workbench open
//! (`world-layers.md`), as its heartbeats tell: told beside its presence to
//! those who own it, as it changes, and kept while it is away, since nothing
//! but the machine itself changes it.

use fastctx_types::MachineName;

use crate::Hub;

/// `name` told `told` with a heartbeat; none from a release that does not
/// tell it, or a node that does not know yet.
pub(crate) fn heard(hub: &Hub, name: &MachineName, told: Option<bool>) {
    let Some(told) = told else { return };
    let before = hub.workbench.lock().insert(name.clone(), told);
    if before != Some(told) {
        hub.present(name);
    }
}

/// What `name` last told, if it ever did since the hub started.
pub(crate) fn of(hub: &Hub, name: &MachineName) -> Option<bool> {
    hub.workbench.lock().get(name).copied()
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
