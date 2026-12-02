//! Watches the record files Claude Code keeps of the logins this machine's
//! conversations work in for what Claude's safety classifier did
//! (`fastctx_hosts::claude::classifier`), and pauses each subject of the
//! conversation it was done in on its login (`Risk::trip`) and seals that
//! conversation (`Risk::seal`); a host's word that a turn ended in a refusal
//! does so at once (`refused`). Each pass reads on a thread that may block,
//! at most a bounded amount of each file.

mod events;
mod files;

pub(crate) use events::Lately;

use crate::Node;
use fastctx_types::ResidentId;
use fastctx_types::residents::About;
use std::sync::Arc;
use std::time::Duration;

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
            let mut observer = events::Observer::default();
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
                events::pause_for(&node, &mut observer, found).await;
                lab_seals(&node).await;
            }
        }
    });
}

/// Seals the conversations a drill asks to be sealed (`lab::seals_asked`),
/// as an event would, for a drill of what follows a seal: none outside a
/// drill.
async fn lab_seals(node: &Arc<Node>) {
    for id in fastctx_platform::lab::seals_asked() {
        let Ok(resident) = id.parse::<ResidentId>() else { continue };
        if node.residents.sealed(&resident).is_some() {
            continue;
        }
        let Some((about, _)) = node.residents.about(&resident) else { continue };
        let Some(dir) = crate::usage::login_dir(node, &about) else { continue };
        let (working, agent) = (node.clone(), about.host.agent.clone());
        let login = fastctx_platform::task::blocking(move || crate::logins::ids::of(&working, &agent, &dir)).await;
        let sealed = match login {
            Ok(login) => node.risk.seal(node, &resident, &login, &format!("lab-{resident}")).await,
            Err(error) => Err(fastctx_types::ipc::Failure::new(error.to_string())),
        };
        if let Err(failure) = sealed {
            node.log.line(format_args!("sealing {resident} as a drill asked: {}", failure.message));
        }
    }
}

/// The host told that the turn `turn` of `resident`, which ended at
/// `ended`, ended in a refusal, of `category` where it said: each subject of
/// the conversation is paused on its login and the conversation sealed at
/// once, for an event the records of the same turn join.
pub(crate) async fn refused(
    node: &Arc<Node>,
    resident: &ResidentId,
    about: &About,
    turn: &str,
    category: Option<String>,
    ended: jiff::Timestamp,
) {
    events::reported(node, resident, about, turn, category, ended).await;
}
