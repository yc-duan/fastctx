//! A holder's asking to pause a subject's use of a login, or to let such a
//! pause go: judged here where the login is here, or asked of the machine
//! the login is on as the account the holder chose, through its hub, and
//! judged by that machine's door (`admission`).

use crate::Node;
use crate::admission::Asker;
use fastctx_net::authorization::Action;
use fastctx_types::AgentName;
use fastctx_types::access::{HubAccount, Purpose, Written};
use fastctx_types::ipc::Failure;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::risk::{Cause, PauseAsk, PauseState, Subject};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Asks, as `by`, that `machine`'s login `dir` of `agent` be paused for a
/// subject or let go, as `ask` says: how each subject's use of it stands.
pub(crate) async fn ask(
    node: &Arc<Node>,
    machine: Written,
    agent: AgentName,
    dir: PathBuf,
    by: HubAccount,
    ask: PauseAsk,
) -> Result<Vec<PauseState>, Failure> {
    if node.is_here(&machine) {
        // The account is logged in here and holds this machine, judged now
        // and again as the pause is written.
        holds(node, &by, true)?;
        let judged = by.clone();
        let still = {
            let node = node.clone();
            move || holds(&node, &judged, true)
        };
        return here(node, &agent, &dir, &by, ask, still).await;
    }
    let link = node
        .link_of(&by.hub)
        .ok_or_else(|| Failure::not_run(format!("this computer is not on the network of {}", by.account)))?;
    let answered = link
        .call(&machine.name, &by.account, Purpose::Hands, RemoteCall::RiskPause { agent, dir, ask })
        .await
        .map_err(|error| Failure::new(error.to_string()))?;
    // What it says of its logins once changed is asked again (`elsewhere`).
    crate::elsewhere::moved(node, &machine);
    match answered? {
        RemoteReply::RiskPauses { pauses } => Ok(pauses),
        _ => Err(Failure::new(format!("{machine} answered something other than its pauses"))),
    }
}

/// Answers a holder's asking from another machine, let in by the door,
/// which judged the asker a holder of this machine; judged again as the
/// pause is written.
pub(crate) async fn answer(
    node: &Arc<Node>,
    asker: &Asker,
    agent: AgentName,
    dir: PathBuf,
    ask: PauseAsk,
) -> Result<RemoteReply, Failure> {
    let by = HubAccount { hub: asker.hub.clone(), account: asker.account.clone() };
    let still = {
        let (node, by) = (node.clone(), by.clone());
        move || holds(&node, &by, false)
    };
    here(node, &agent, &dir, &by, ask, still).await.map(|pauses| RemoteReply::RiskPauses { pauses })
}

/// Whether `by` holds this machine by the hub's current view, and, where
/// `logged_in`, is logged in on it: one who manages it with its owner, or
/// a super administrator by role alone, holds nothing (`Action::Hold`).
fn holds(node: &Node, by: &HubAccount, logged_in: bool) -> Result<(), Failure> {
    let link = node
        .link_of(&by.hub)
        .ok_or_else(|| Failure::not_run(format!("this computer is not on the network of {}", by.account)))?;
    let view = crate::authorization::current_view(&link)?;
    if logged_in && !view.directory.logged_in(&view.me, &by.account) {
        return Err(Failure::not_run(format!("{} is not logged in on this computer", by.account)));
    }
    view.authorize(&by.account, Action::Hold(&view.me)).map_err(Failure::from)
}

/// Pauses or lets go here, as `by`.
async fn here(
    node: &Arc<Node>,
    agent: &AgentName,
    dir: &Path,
    by: &HubAccount,
    ask: PauseAsk,
    still: impl Fn() -> Result<(), Failure>,
) -> Result<Vec<PauseState>, Failure> {
    crate::logins::known(node, agent, dir)?;
    let login = {
        let (node, agent, dir) = (node.clone(), agent.clone(), dir.to_path_buf());
        fastctx_platform::task::blocking(move || crate::logins::ids::of(&node, &agent, &dir))
            .await
            .map_err(|error| Failure::new(format!("naming the login: {error}")))?
    };
    // An account is paused as the account of its name opened now.
    let subject = match &ask.subject {
        Subject::Here => Subject::Here,
        Subject::Account { hub, account, .. } => {
            let link = node
                .link_of(hub)
                .ok_or_else(|| Failure::not_run(format!("this computer is not on the network of {account}")))?;
            let opened = link.view().directory.account(account).map(|it| it.opened);
            let Some(opened) = opened else {
                return Err(Failure::not_run(format!("{account} is no account of its network")));
            };
            Subject::Account { hub: hub.clone(), account: account.clone(), opened: Some(opened) }
        }
    };
    let cause = Cause::Holder { hub: by.hub.clone(), account: by.account.clone(), op: ask.op.clone() };
    node.risk.change(node, agent, dir, login, subject, ask, cause, still).await
}
