//! Tool calls are scoped to a live conversation and a specific turn.
//! The tools process cannot change a device preference.

use super::{leases, room, routing, target};
use crate::{Node, placement};
use fastctx_types::{
    MachineName, ResidentId,
    desktop::{Action, Answer, Issue, Operation},
    ipc::{Failure, Peer},
};
use std::sync::Arc;

pub(crate) async fn perform(
    node: &Arc<Node>,
    peer: &Peer,
    id: ResidentId,
    requested: Option<String>,
    machine: Option<MachineName>,
    action: Action,
) -> Result<Answer, Failure> {
    if !matches!(peer,Peer::Session{host} if host.agent.as_str()=="codex") {
        return Err(routing::denied());
    }
    let (about, _) = node.residents.about(&id).ok_or_else(routing::denied)?;
    let scope = placement::account(node, &about.acting, None)?.ok_or_else(routing::denied)?;
    room(node, &id, &scope)?;
    let (link, view) = routing::owner(node, &scope)?;
    let host = node.codex.of(node, &about)?;
    let thread = about.session.as_deref().ok_or_else(routing::denied)?;
    let turn = host.running_turn(thread).ok_or_else(routing::denied)?;
    if requested.as_ref().is_some_and(|t| t != &turn) {
        return Ok(Issue::Cancelled.answer());
    }
    let current = || host.running_turn(thread).as_deref() == Some(turn.as_str()) && room(node, &id, &scope).is_ok();
    if let Action::Computers { query, offset } = action {
        let reply = routing::available(node, &id, &link, &scope, &view, query, offset).await?;
        return Ok(if current() { reply } else { Issue::Cancelled.answer() });
    }
    let Some(machine) = machine else { return Ok(Issue::InvalidInput.answer()) };
    let pair = match target(node, &view, &scope, &machine) {
        Ok(pair) => pair,
        Err(issue) => return Ok(issue.answer()),
    };
    let slot = match node.desktop.reserve(&id, scope.clone(), machine, pair, turn.clone(), action.starts_session()) {
        Ok(slot) => slot,
        Err(issue) => return Ok(issue.answer()),
    };
    if let Some(previous) = slot.previous {
        leases::release_later(node, &id, previous);
    }
    let g = &slot.binding;
    if slot.opening {
        node.residents.pending_changed(&id);
    }
    if !current() {
        leases::failed(node, &id, g);
        return Ok(Issue::Cancelled.answer());
    }
    let grant = g.id.clone();
    let operation = if slot.opening { Operation::Open { grant, action } } else { Operation::Use { grant, action } };
    let result = routing::send(node, &id, g, operation).await;
    if node.desktop.current(&id).is_none_or(|live| live.id != g.id) || !current() {
        leases::failed(node, &id, g);
        // A late open may have crossed a release while it was in transit.
        if slot.opening {
            leases::release_later(node, &id, g.clone());
        }
        return Ok(Issue::Cancelled.answer());
    }
    match &result {
        Ok(Answer::Observed { .. } | Answer::Windows { .. } | Answer::Apps { .. } | Answer::Launched { .. }) => {}
        Ok(Answer::Unavailable { reason }) if !slot.opening && reason.recoverable() => {}
        Ok(Answer::Unavailable { .. }) | Err(_) => leases::failed(node, &id, g),
        _ => {
            leases::failed(node, &id, g);
            return Ok(Issue::Denied.answer());
        }
    }
    result
}
