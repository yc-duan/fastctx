//! History requires the build's support, the acting account's opt-in, and
//! an open workbench in the conversation's login.

use crate::{Node, town::caller::Caller};
use fastctx_types::{ResidentId, access::Acting, ipc::Failure, residents::About};

/// Said where this build does not offer history.
const UNOFFERED: &str = "history is not enabled in this release";
/// Said when the account or the login does not offer history.
const CLOSED: &str =
    "history is off for this conversation; enable history for its account and open the workbench in this login";

/// Whether the conversation `about` is offered history.
pub(crate) fn to(node: &Node, about: &About) -> bool {
    open_to(node, &about.acting, about.host.agent.as_str(), about.home.as_deref())
}

/// Whether the conversation `id` is offered history: as its record says,
/// or, while it is being born and its record is not written yet, as its
/// birth does, so that what it is first told already holds its history.
pub(crate) fn to_conversation(node: &Node, id: &ResidentId) -> bool {
    match node.residents.about(id) {
        Some((about, _)) => to(node, &about),
        None => crate::here::born_in(node, id)
            .is_some_and(|(acting, agent, home)| open_to(node, &acting, &agent, home.as_deref())),
    }
}

fn open_to(node: &Node, acting: &Acting, agent: &str, home: Option<&std::path::Path>) -> bool {
    let enabled = if node.connected_anywhere() {
        // Another login on the same computer cannot opt this conversation
        // into notes. Resolve Here the same way as its working copies.
        crate::placement::account(node, acting, None)
            .ok()
            .flatten()
            .is_some_and(|account| super::switch::enabled(node, &account))
    } else {
        super::switch::alone(node)
    };
    enabled && crate::logins::workbench::is_open(node, acting, agent, home)
}

/// Refuses `caller` history where it is not offered. A conversation of
/// another machine was offered it there, where its login is known.
pub(crate) fn check(node: &Node, caller: &Caller) -> Result<(), Failure> {
    if !fastctx_platform::history() {
        return Err(Failure::not_run(UNOFFERED));
    }
    match caller {
        Caller::Resident(address) if node.is_me(&address.machine) => match node.residents.about(&address.resident) {
            Some((about, _)) if to(node, &about) => Ok(()),
            _ => Err(Failure::refused(CLOSED)),
        },
        _ => Ok(()),
    }
}
