//! Watches the record files Claude Code keeps of the logins this machine's
//! conversations work in for what Claude's safety classifier did
//! (`fastctx_hosts::claude::classifier`): each event seals the conversation
//! it was done in (`Risk::seal`) and pauses each of its subjects on its login
//! (`Risk::trip`); a host's word that a turn ended in a refusal does so at
//! once (`refused`). Each pass reads on a thread that may block, at most a
//! bounded amount, and makes good after it what the pass before left: words
//! of the host not taken in whole, what waits for a sealed conversation not
//! refused yet, and seals not kept in every way yet.

mod acting;
mod events;
mod files;
mod join;
mod observer;
mod watch;

pub(crate) use acting::Report;
pub(super) use events::line_id;
pub(crate) use join::Joining;

use crate::Node;
use fastctx_types::ResidentId;
use std::sync::Arc;
use std::time::Duration;

/// The conversation the event `id` was done in, where its record says.
pub(super) fn resident_of(world: &fastctx_types::layout::WorldDir, id: &str) -> std::io::Result<Option<ResidentId>> {
    Ok(events::event(world, id)?.and_then(|event| event.resident))
}

/// How often the watched files are looked at.
const PASS_EVERY: Duration = Duration::from_secs(2);

/// Watches while the node runs; a pass takes in the ledger first, where it
/// could not be taken in at start, and the first makes good what follows
/// each seal kept.
pub(crate) fn watch(node: &Arc<Node>) {
    let weak = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let weak = weak.clone();
        async move {
            let mut observer = observer::Observer::default();
            let mut resumed = false;
            loop {
                tokio::time::sleep(PASS_EVERY).await;
                let Some(node) = weak.upgrade() else { return };
                node.risk.settle_late(&node).await;
                if !resumed {
                    node.risk.resume_seals(&node).await;
                    resumed = true;
                }
                let working = node.clone();
                let (back, found) = fastctx_platform::task::blocking(move || {
                    let found = observer.pass(&working);
                    (observer, found)
                })
                .await;
                observer = back;
                acting::act_on(&node, &mut observer, found).await;
                acting::reported_again(&node).await;
                node.risk.make_good(&node).await;
                lab_seals(&node).await;
                lab_autos(&node).await;
            }
        }
    });
}

/// Seals the conversations a drill asks to be sealed (`lab::seals_asked`),
/// and pauses their subjects on their logins, as an event would, for a
/// drill of what follows a seal: none outside a drill.
async fn lab_seals(node: &Arc<Node>) {
    for id in fastctx_platform::lab::seals_asked() {
        let Ok(resident) = id.parse::<ResidentId>() else { continue };
        if node.residents.sealed(&resident).is_some() {
            continue;
        }
        let Some((about, _)) = node.residents.about(&resident) else { continue };
        let Some(dir) = crate::usage::login_dir(node, &about) else { continue };
        let agent = about.host.agent.clone();
        let (working, kind, place) = (node.clone(), agent.clone(), dir.clone());
        let login = fastctx_platform::task::blocking(move || crate::logins::ids::of(&working, &kind, &place)).await;
        let login = match login {
            Ok(login) => login,
            Err(error) => {
                node.log.line(format_args!("sealing {resident} as a drill asked: {error}"));
                continue;
            }
        };
        let event = format!("lab-{resident}");
        if let Err(failure) = node.risk.seal(node, &resident, &login, &event).await {
            node.log.line(format_args!("sealing {resident} as a drill asked: {}", failure.message));
            continue;
        }
        for subject in crate::risk::subjects_of(node, &about) {
            if let Err(failure) = node.risk.trip(node, &agent, &dir, login.clone(), subject, &event).await {
                node.log.line(format_args!("pausing for the drill's seal of {resident}: {}", failure.message));
            }
        }
    }
}

/// Sets the classifier's automatic pausing of logins as a drill asks
/// (`lab::autos_asked`), as a holder would, for a drill with no hub to ask
/// through: none outside a drill.
async fn lab_autos(node: &Arc<Node>) {
    for (login, agent, dir, off) in fastctx_platform::lab::autos_asked() {
        if node.risk.view().auto.get(&login).is_some_and(|set| set.off) == off {
            continue;
        }
        let by = serde_json::json!({ "hub": "w-0000000000000001", "account": "lab" });
        let (Ok(id), Ok(agent), Ok(by)) = (
            fastctx_types::logins::LoginId::try_from(login),
            agent.parse::<fastctx_types::AgentName>(),
            serde_json::from_value::<fastctx_types::access::HubAccount>(by),
        ) else {
            continue;
        };
        if let Err(failure) = node.risk.set_auto(node, &agent, &dir, id, by, off, || Ok(())).await {
            node.log.line(format_args!("setting automatic pausing as a drill asked: {}", failure.message));
        }
    }
}

/// The host told that a turn ended in a refusal (`Report`): the
/// conversation is sealed and each of its subjects paused on its login at
/// once, for an event the records of the same turn join.
pub(crate) async fn refused(node: &Arc<Node>, report: Report) {
    acting::reported(node, report).await;
}

/// The record file the event `id` was read in, and the ids of its records,
/// their own or their lines' (`line_id`), where it is kept: what its archive
/// is to hold.
pub(super) fn evidence_of(
    world: &fastctx_types::layout::WorldDir,
    id: &str,
) -> std::io::Result<Option<(Option<String>, Vec<String>)>> {
    Ok(events::event(world, id)?.map(|event| (event.file, event.evidence.into_iter().collect())))
}
