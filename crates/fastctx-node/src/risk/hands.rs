//! A holder's asking to pause a subject's use of a login, or to let such a
//! pause go: judged here where the login is here, or asked of the machine
//! the login is on as the account the holder chose, through its hub, and
//! judged by that machine's door (`admission`) and again here, as the pause
//! is written.

use crate::Node;
use crate::admission::Asker;
use fastctx_net::authorization::Action;
use fastctx_types::AgentName;
use fastctx_types::MachineName;
use fastctx_types::access::{HubAccount, Purpose, Written};
use fastctx_types::ipc::Failure;
use fastctx_types::logins::LoginId;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::risk::{PauseAsk, PauseState, Subject};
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
        holds(node, &by, None)?;
        return here(node, &agent, &dir, &by, None, ask).await;
    }
    // The machine of the network it is written with, which is to be the
    // asking account's: a name another hub gives another machine is not it.
    let link = node
        .locate(&machine)?
        .into_iter()
        .find(|link| link.membership().id == by.hub)
        .ok_or_else(|| Failure::not_run(format!("{machine} is not on the network of {}", by.account)))?;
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
/// which judged the asker a holder of this machine: one whose account is
/// logged in on the machine it asks from, not one a machine acts for, judged
/// again as the pause is written.
pub(crate) async fn answer(
    node: &Arc<Node>,
    asker: &Asker,
    agent: AgentName,
    dir: PathBuf,
    ask: PauseAsk,
) -> Result<RemoteReply, Failure> {
    let by = HubAccount { hub: asker.hub.clone(), account: asker.account.clone() };
    holds(node, &by, Some(&asker.machine))?;
    here(node, &agent, &dir, &by, Some(asker.machine.clone()), ask)
        .await
        .map(|pauses| RemoteReply::RiskPauses { pauses })
}

/// Asks, as `by`, that the classifier's automatic pausing of `machine`'s
/// login `dir` of `agent` be turned off, or on: how each subject's use of
/// the login stands then.
pub(crate) async fn ask_auto(
    node: &Arc<Node>,
    machine: Written,
    agent: AgentName,
    dir: PathBuf,
    by: HubAccount,
    off: bool,
) -> Result<Vec<PauseState>, Failure> {
    if node.is_here(&machine) {
        holds(node, &by, None)?;
        return auto_here(node, &agent, &dir, &by, None, off).await;
    }
    let link = node
        .locate(&machine)?
        .into_iter()
        .find(|link| link.membership().id == by.hub)
        .ok_or_else(|| Failure::not_run(format!("{machine} is not on the network of {}", by.account)))?;
    let answered = link
        .call(&machine.name, &by.account, Purpose::Hands, RemoteCall::RiskAuto { agent, dir, off })
        .await
        .map_err(|error| Failure::new(error.to_string()))?;
    crate::elsewhere::moved(node, &machine);
    match answered? {
        RemoteReply::RiskPauses { pauses } => Ok(pauses),
        _ => Err(Failure::new(format!("{machine} answered something other than its pauses"))),
    }
}

/// Answers a holder's asking from another machine to turn a login's
/// automatic pausing off or on, judged here again as it is written.
pub(crate) async fn answer_auto(
    node: &Arc<Node>,
    asker: &Asker,
    agent: AgentName,
    dir: PathBuf,
    off: bool,
) -> Result<RemoteReply, Failure> {
    let by = HubAccount { hub: asker.hub.clone(), account: asker.account.clone() };
    holds(node, &by, Some(&asker.machine))?;
    auto_here(node, &agent, &dir, &by, Some(asker.machine.clone()), off)
        .await
        .map(|pauses| RemoteReply::RiskPauses { pauses })
}

/// Turns automatic pausing off or on here, as `by`, asking from this
/// machine or `from`.
async fn auto_here(
    node: &Arc<Node>,
    agent: &AgentName,
    dir: &Path,
    by: &HubAccount,
    from: Option<MachineName>,
    off: bool,
) -> Result<Vec<PauseState>, Failure> {
    crate::logins::known(node, agent, dir)?;
    if agent.as_str() != "claude" {
        return Err(Failure::refused(
            "only Claude's safety classifier pauses by itself; this login has no automatic pausing to turn off or on",
        ));
    }
    let login = {
        let (node, agent, dir) = (node.clone(), agent.clone(), dir.to_path_buf());
        fastctx_platform::task::blocking(move || crate::logins::ids::of(&node, &agent, &dir))
            .await
            .map_err(|error| Failure::new(format!("naming the login: {error}")))?
    };
    let still = {
        let (node, by) = (node.clone(), by.clone());
        move || holds(&node, &by, from.as_ref())
    };
    node.risk.set_auto(node, agent, dir, login, by.clone(), off, still.clone()).await?;
    // What it answers with is read now, by one who may read it now.
    still()?;
    Ok(node.risk.pauses_at(agent.as_str(), dir))
}

/// Whether `by` holds this machine by the hub's current view and is logged
/// in where it asks from: on this machine, or on the machine `from` of its
/// network. One who manages the machine with its owner, or a super
/// administrator by role alone, holds nothing (`Action::Hold`).
pub(super) fn holds(node: &Node, by: &HubAccount, from: Option<&MachineName>) -> Result<(), Failure> {
    let link = node
        .link_of(&by.hub)
        .ok_or_else(|| Failure::not_run(format!("this computer is not on the network of {}", by.account)))?;
    let view = crate::authorization::current_view(&link)?;
    let asking_from = from.unwrap_or(&view.me);
    if !view.directory.logged_in(asking_from, &by.account) {
        return Err(Failure::not_run(format!("{} is not logged in on {asking_from}", by.account)));
    }
    view.authorize(&by.account, Action::Hold(&view.me)).map_err(Failure::from)
}

/// Leaves of the pauses on each of this machine's own `logins` those its
/// caller, `acting`, may see (`pauses_seen`): this computer's own user sees
/// every one where the computer is in no network, and none where it is in
/// one and none of its accounts is known now.
pub(crate) fn pauses_seen_by(
    node: &Node,
    acting: &fastctx_types::access::Acting,
    logins: &mut fastctx_types::logins::MachineLogins,
) {
    let accounts = crate::logins::idle::accounts_of(node, acting);
    if accounts.is_empty() && !node.links().is_empty() {
        for side in [&mut logins.codex, &mut logins.claude] {
            for login in &mut side.listed {
                login.pauses.clear();
                login.auto_off = false;
            }
        }
        return;
    }
    pauses_seen(node, &accounts, logins);
}

/// Leaves of the pauses on each login of `logins` those any of `accounts`
/// may see: every one, where one of them holds this machine, or where none
/// is named, as for this computer's own user; else those of their own
/// accounts as opened now, and those of their names set where an opening
/// was not known. One who manages the machine with its owner, or works on it
/// by a role alone, holds nothing (`Action::Hold`).
pub(crate) fn pauses_seen(node: &Node, accounts: &[HubAccount], logins: &mut fastctx_types::logins::MachineLogins) {
    if accounts.is_empty() {
        return;
    }
    let mut own: Vec<(HubAccount, Option<jiff::Timestamp>)> = Vec::new();
    for by in accounts {
        let Some(view) = node.link_of(&by.hub).and_then(|link| crate::authorization::current_view(&link).ok()) else {
            continue;
        };
        if view.authorize(&by.account, Action::Hold(&view.me)).is_ok() {
            return;
        }
        own.push((by.clone(), view.directory.account(&by.account).map(|it| it.opened)));
    }
    let seen = |pause: &PauseState| match &pause.subject {
        Subject::Account { hub, account, opened } => {
            own.iter().any(|(by, now)| by.hub == *hub && by.account == *account && (opened.is_none() || opened == now))
        }
        Subject::Here => false,
    };
    for side in [&mut logins.codex, &mut logins.claude] {
        for login in &mut side.listed {
            login.pauses.retain(|pause| seen(pause));
            login.auto_off = false;
        }
    }
}

/// The subject `asked` names as things stand: an account to be paused is
/// the account of its name opened now, refused where the asker saw one
/// opened before it; an account let go is the one the asker saw, exactly as
/// named where it was let go `as_seen`, or the one of its name opened now
/// where the asker named none, unless a pause on `login` holds the name
/// itself, as one set where its opening was not known does. A letting go
/// that named no opening, where the account's opening cannot be read now, is
/// of the one pause in force of its name, refused where there are several,
/// and as it was named where there is none, so one done before is answered
/// as done. A pause on the name itself let go as the holder saw it, by its
/// `version`, is that one, whatever else holds.
fn subject(
    node: &Node,
    login: &LoginId,
    asked: &Subject,
    pause: bool,
    version: Option<u64>,
    as_seen: bool,
) -> Result<Subject, Failure> {
    let Subject::Account { hub, account, opened } = asked else { return Ok(Subject::Here) };
    // Let go as the holder saw it: that pause and no other, though it was let
    // go meanwhile and another of the same name holds.
    if !pause && (opened.is_some() || as_seen) {
        return Ok(asked.clone());
    }
    // A pause on the name itself, set where its opening was not known, is
    // the one meant unless a pause of an opening of it holds too, and the
    // holder did not say it by the version they saw.
    if !pause && let Some(named) = node.risk.view().pauses.get(&super::key(login, asked)) {
        if version.is_some_and(|version| version == named.state.version) {
            return Ok(asked.clone());
        }
        let view = node.risk.view();
        let opened_too = view.pauses.values().any(|kept| {
            kept.login == *login
                && kept.state.paused
                && matches!(&kept.state.subject, Subject::Account { hub: of, account: named, opened: Some(_) } if of == hub && named == account)
        });
        if !opened_too {
            return Ok(asked.clone());
        }
        return Err(Failure::not_run(format!(
            "{account} is paused here by name and as opened, and which is meant was not said; asked again by the pause seen"
        )));
    }
    let unread = || -> Result<Subject, Failure> {
        let view = node.risk.view();
        let held: Vec<&Subject> = view
            .pauses
            .values()
            .filter(|kept| kept.login == *login && kept.state.paused)
            .map(|kept| &kept.state.subject)
            .filter(|subject| matches!(subject, Subject::Account { hub: of, account: named, .. } if of == hub && named == account))
            .collect();
        match held.as_slice() {
            [] => Ok(asked.clone()),
            [one] => Ok((*one).clone()),
            _ => Err(Failure::not_run(format!(
                "{account} is paused here as opened more than once, and which is meant cannot be read now; asked again later, or by the pause seen"
            ))),
        }
    };
    let view = match node.link_of(hub).map(|link| crate::authorization::current_view(&link)) {
        Some(Ok(view)) => view,
        _ if !pause => return unread(),
        Some(Err(failure)) => return Err(failure),
        None => return Err(Failure::not_run(format!("this computer is not on the network of {account}"))),
    };
    let Some(now) = view.directory.account(account).map(|it| it.opened) else {
        if !pause {
            return unread();
        }
        return Err(Failure::not_run(format!("{account} is no account of its network")));
    };
    if opened.is_some_and(|seen| seen != now) {
        return Err(Failure::not_run(format!(
            "{account} was opened anew since it was seen: the account asked to be paused is no more"
        )));
    }
    Ok(Subject::Account { hub: hub.clone(), account: account.clone(), opened: Some(now) })
}

/// Pauses or lets go here, as `by`, asking from this machine or `from`.
async fn here(
    node: &Arc<Node>,
    agent: &AgentName,
    dir: &Path,
    by: &HubAccount,
    from: Option<MachineName>,
    ask: PauseAsk,
) -> Result<Vec<PauseState>, Failure> {
    crate::logins::known(node, agent, dir)?;
    let login = {
        let (node, agent, dir) = (node.clone(), agent.clone(), dir.to_path_buf());
        fastctx_platform::task::blocking(move || crate::logins::ids::of(&node, &agent, &dir))
            .await
            .map_err(|error| Failure::new(format!("naming the login: {error}")))?
    };
    let still = {
        let (node, by, asked, pause, login) = (node.clone(), by.clone(), ask.subject.clone(), ask.pause, login.clone());
        let (version, as_seen) = (ask.version, ask.as_seen);
        move || {
            holds(&node, &by, from.as_ref())?;
            subject(&node, &login, &asked, pause, version, as_seen)
        }
    };
    node.risk.change(node, agent, dir, login, by.clone(), ask, still).await
}
