//! Computer access is a property of the destination. Only the conversation
//! home can bind a live Codex turn to a desktop, and both ends check the
//! account again on every call.

mod actions;
mod leases;
mod routing;
pub(crate) use actions::perform;
use leases::{Grant, Pair};
pub(crate) use leases::{retire, turn_ended};
#[cfg(windows)]
mod device;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod station;
mod watch;
#[cfg(windows)]
mod worker;
#[cfg(windows)]
pub use worker::run_desktop_worker;

use crate::{Node, placement};
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    MachineName, ResidentId,
    access::{Acting, HubAccount, Written},
    desktop::{Active, Answer, Control, Issue, Operation},
    ipc::Failure,
};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Service {
    grants: Mutex<HashMap<ResidentId, Grant>>,
    changes: std::sync::atomic::AtomicU32,
    #[cfg(windows)]
    station: station::Station,
    #[cfg(windows)]
    setup: setup::Setup,
}

fn fresh() -> Result<String, Failure> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|_| Failure::new("could not open an isolated desktop session"))?;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn room(node: &Node, id: &ResidentId, scope: &HubAccount) -> Result<(), Failure> {
    node.residents.active(id)?;
    let (about, _) = node.residents.about(id).ok_or_else(routing::denied)?;
    if about.host.agent.as_str() != "codex"
        || !about.world_started
        || about.native_resumed
        || crate::assists::host::kept(node, id)? == Some(true)
        || placement::account(node, &about.acting, None)?.as_ref() != Some(scope)
    {
        return Err(routing::denied());
    }
    crate::logins::workbench::works(node, &about)?;
    let born = about.born_as.as_deref().ok_or_else(routing::denied)?;
    if born.iter().any(|v| v.assisted || v.grant.is_some()) {
        return Err(routing::denied());
    }
    crate::assists::still_born_as(node, &about.acting, &about.host.agent, about.home.as_deref(), born)
}

pub(crate) async fn user(
    node: &Arc<Node>,
    id: ResidentId,
    machine: Option<Written>,
    request: Control,
) -> Result<Answer, Failure> {
    if let Some(remote) = machine.filter(|m| !node.is_here(m)) {
        return routing::user(node, id, remote, request).await;
    }
    let (about, _) = node.residents.about(&id).ok_or_else(routing::denied)?;
    let scope = placement::account(node, &about.acting, None)?.ok_or_else(routing::denied)?;
    control(node, id, scope, node.machine(), request).await
}

pub(crate) async fn control(
    node: &Arc<Node>,
    id: ResidentId,
    scope: HubAccount,
    from: MachineName,
    request: Control,
) -> Result<Answer, Failure> {
    if let Control::InUse { ticket } = request {
        return Ok(if watch::current(node, &id, &scope, &from, &ticket) { Answer::InUse } else { Answer::Closed });
    }
    if let Control::Withdraw { ticket } = request {
        if node.desktop.current(&id).is_some_and(|g| g.machine == from && g.scope == scope && g.id == ticket)
            && node.desktop.take(&id, &ticket).is_some()
        {
            node.residents.pending_changed(&id);
        }
        return Ok(Answer::Closed);
    }
    let (link, view) = routing::owner(node, &scope)?;
    let sender = view.member(&from).ok_or_else(routing::denied)?;
    if sender.managed
        || !sender.logins.contains(&scope.account)
        || (sender.kind.is_computer() && !placement::owned(Some(sender), &scope.account))
        || sender.kind == fastctx_types::accounts::MemberKind::Web
    {
        return Err(routing::denied());
    }
    room(node, &id, &scope)?;
    let (machine, access) = match request {
        Control::Read => {
            let active = node
                .desktop
                .current(&id)
                .filter(|g| g.scope == scope && g.live(&view))
                .map(|g| Active { machine: g.machine });
            let computers = routing::computers(node, &link, &view, &scope);
            return Ok(Answer::Panel { computers, active });
        }
        Control::Setup { machine } => (machine, None),
        Control::Access { machine, enabled } => (machine, Some(enabled)),
        Control::Withdraw { .. } | Control::InUse { .. } => unreachable!(),
    };
    if let Err(reason) = target(node, &view, &scope, &machine) {
        return Ok(reason.answer());
    }
    if let Some(enabled) = access {
        let before = node.desktop.current(&id).filter(|g| g.machine == machine && g.scope == scope);
        let response = routing::preference(node, &id, &link, &scope, &machine, enabled).await?;
        if matches!(response, Answer::Updated { enabled: false })
            && let Some(old) = before
        {
            leases::failed(node, &id, &old);
        }
        Ok(response)
    } else {
        routing::setup(node, &id, &link, &scope, &machine).await
    }
}

fn target(
    node: &Node,
    view: &fastctx_net::directory::View,
    scope: &HubAccount,
    machine: &MachineName,
) -> Result<Pair, Issue> {
    let member = view.member(machine).ok_or(Issue::NoAccess)?;
    if member.managed || !member.kind.is_computer() || !placement::owned(Some(member), &scope.account) {
        return Err(Issue::NoAccess);
    }
    if !member.online {
        return Err(Issue::Offline);
    }
    if node.is_me(machine) {
        if !cfg!(windows) {
            return Err(Issue::WindowsOnly);
        }
    } else {
        match member.desktop_target {
            Some(true) if view.computer_use => {}
            Some(false) => return Err(Issue::WindowsOnly),
            _ => return Err(Issue::Older),
        }
    }
    Pair::live(view, scope, machine).ok_or(Issue::NoAccess)
}

pub(crate) async fn execute(
    node: &Arc<Node>,
    resident: ResidentId,
    scope: HubAccount,
    from: MachineName,
    operation: Operation,
) -> Result<Answer, Failure> {
    let (link, view) = routing::owner(node, &scope)?;
    let origin = view.member(&from).ok_or_else(routing::denied)?;
    if !origin.online || origin.managed || !origin.kind.is_computer() || !placement::owned(Some(origin), &scope.account)
    {
        return Err(routing::denied());
    }
    let acting = Acting::one(scope.hub.clone(), scope.account.clone());
    node.authorize_here(&acting)?;
    #[cfg(windows)]
    {
        let pair = Pair::live(&view, &scope, &from).ok_or_else(routing::denied)?;
        let holder = station::Holder { scope, origin: from, pair, resident };
        Ok(node.desktop.station.run(node, &link, holder, operation).await)
    }
    #[cfg(not(windows))]
    {
        let _ = (resident, operation, link);
        Ok(Issue::WindowsOnly.answer())
    }
}
