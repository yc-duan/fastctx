//! Two independently authorized hops: the user's interface to the
//! conversation, then the conversation to its owner's interactive desktop.

use super::Grant;
use crate::{
    Node,
    authorization::{self, current_view},
    placement,
};
use fastctx_net::{directory::View, link::Link};
use fastctx_types::{
    MachineName, ResidentId,
    access::{Acting, HubAccount, Purpose, Written},
    desktop::{Answer, Computer, Control, Issue, Operation},
    ipc::Failure,
    remote::{RemoteCall, RemoteReply},
};
use std::sync::Arc;

pub(super) fn denied() -> Failure {
    Failure::refused(
        "Computer Use needs your own Fastctx Codex conversation and a computer registered and signed in to the same account",
    )
}

pub(super) fn owner(node: &Node, scope: &HubAccount) -> Result<(Arc<Link>, Arc<View>), Failure> {
    let link = node.link_of(&scope.hub).ok_or_else(denied)?;
    let view = current_view(&link)?;
    if view.account(&scope.account).is_none_or(|a| a.locked)
        || !placement::owned(view.me(), &scope.account)
        || view.me().is_none_or(|m| m.managed || !m.kind.is_computer())
    {
        return Err(denied());
    }
    Ok((link, view))
}

pub(super) fn computers(node: &Node, link: &Link, view: &View, scope: &HubAccount) -> Vec<Computer> {
    let mut options = Vec::new();
    for m in view.machines().filter(|m| m.kind.is_computer() && !m.managed && placement::owned(Some(m), &scope.account))
    {
        let supported = if node.is_me(&m.name) {
            if !cfg!(windows) {
                continue;
            }
            true
        } else {
            match m.desktop_target {
                Some(true) => view.computer_use,
                Some(false) => continue,
                // Legacy facts may explain why an older Windows node
                // needs an update. They can never make it selectable.
                None => {
                    let machine = Written { name: m.name.clone(), hub: Some(link.hub_name()) };
                    if crate::facts::cached(node, &machine).is_none_or(|f| f.os != "windows") {
                        continue;
                    }
                    false
                }
            }
        };
        options.push(Computer { name: m.name.clone(), online: m.online, supported });
    }
    options.sort_by(|a, b| {
        b.online.cmp(&a.online).then_with(|| b.supported.cmp(&a.supported)).then_with(|| a.name.cmp(&b.name))
    });
    options
}

async fn supported(node: &Node, link: &Link, to: &MachineName, scope: &HubAccount) -> Result<bool, Failure> {
    if !link.view().computer_use {
        return Ok(false);
    }
    let facts = crate::facts::declared(node, link, to, &scope.account).await.map_err(authorization::call_failure)??;
    Ok(matches!(facts,RemoteReply::Facts(facts) if facts.computer_use))
}

pub(super) async fn user(
    node: &Arc<Node>,
    resident: ResidentId,
    to: Written,
    request: Control,
) -> Result<Answer, Failure> {
    let speakers = node.speakers(&Acting::Here, &to, Purpose::Agents).map_err(authorization::call_failure)?;
    for (link, account) in speakers {
        let scope = HubAccount { hub: link.membership().id, account };
        let Ok((_, view)) = owner(node, &scope) else { continue };
        if !placement::owned(view.member(&to.name), &scope.account) {
            continue;
        }
        if !supported(node, &link, &to.name, &scope).await? {
            return Ok(Issue::Older.answer());
        }
        let call = RemoteCall::Desktop { resident, request };
        let result =
            link.call(&to.name, &scope.account, Purpose::Agents, call).await.map_err(authorization::call_failure)??;
        return match result {
            RemoteReply::Desktop(answer) => Ok(*answer),
            _ => Err(Failure::new("the conversation did not answer the Computer Use request")),
        };
    }
    Err(denied())
}

#[cfg(windows)]
pub(super) async fn ended(node: &Arc<Node>, holder: super::station::Holder, ticket: String) {
    let Ok((link, view)) = owner(node, &holder.scope) else { return };
    if super::Pair::live(&view, &holder.scope, &holder.origin).as_ref() != Some(&holder.pair) {
        return;
    }
    if node.is_me(&holder.origin) {
        if node.desktop.take(&holder.resident, &ticket).is_some() {
            node.residents.pending_changed(&holder.resident);
        }
        return;
    }
    let request = Control::Withdraw { ticket };
    let call = RemoteCall::Desktop { resident: holder.resident, request };
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        link.call(&holder.origin, &holder.scope.account, Purpose::Agents, call),
    )
    .await;
}

pub(super) async fn send(
    node: &Arc<Node>,
    id: &ResidentId,
    g: &Grant,
    operation: Operation,
) -> Result<Answer, Failure> {
    let (link, view) = owner(node, &g.scope)?;
    let dest = view.member(&g.machine).ok_or_else(denied)?;
    if !g.live(&view) {
        return Ok(Issue::Expired.answer());
    }
    if !dest.online {
        return Ok(Issue::Offline.answer());
    }
    let here = node.is_me(&dest.name);
    if !here && !matches!(operation, Operation::Release { .. }) && !supported(node, &link, &dest.name, &g.scope).await?
    {
        return Ok(Issue::Older.answer());
    }
    if !matches!(operation, Operation::Release { .. })
        && (node.desktop.current(id).is_none_or(|v| v.id != g.id) || !g.live(current_view(&link)?.as_ref()))
    {
        return Ok(Issue::Cancelled.answer());
    }
    deliver(node, id, &link, &g.scope, &dest.name, operation).await
}

pub(super) async fn preference(
    node: &Arc<Node>,
    id: &ResidentId,
    link: &Link,
    scope: &HubAccount,
    dest: &MachineName,
    enabled: bool,
) -> Result<Answer, Failure> {
    if !node.is_me(dest) && !supported(node, link, dest, scope).await? {
        return Ok(Issue::Older.answer());
    }
    let answer = deliver(node, id, link, scope, dest, Operation::Access { enabled }).await?;
    match answer {
        Answer::Updated { enabled: actual } if actual == enabled => Ok(answer),
        Answer::Unavailable { .. } => Ok(answer),
        _ => Err(denied()),
    }
}

pub(super) async fn setup(
    node: &Arc<Node>,
    id: &ResidentId,
    link: &Link,
    scope: &HubAccount,
    dest: &MachineName,
) -> Result<Answer, Failure> {
    if !node.is_me(dest) && !supported(node, link, dest, scope).await? {
        return Ok(Issue::Older.answer());
    }
    let result = deliver(node, id, link, scope, dest, Operation::Setup).await?;
    match result {
        Answer::Configured | Answer::Unavailable { .. } => Ok(result),
        _ => Err(denied()),
    }
}

async fn deliver(
    node: &Arc<Node>,
    id: &ResidentId,
    link: &Link,
    scope: &HubAccount,
    dest: &MachineName,
    operation: Operation,
) -> Result<Answer, Failure> {
    if node.is_me(dest) {
        return super::execute(node, id.clone(), scope.clone(), node.machine(), operation).await;
    }
    let call = RemoteCall::DesktopWork { resident: id.clone(), operation };
    // No retry or alternate-account fallback: a click may have reached the
    // target even if the connection failed before we received its result.
    match link.call(dest, &scope.account, Purpose::Hands, call).await.map_err(authorization::call_failure)?? {
        RemoteReply::Desktop(answer) => Ok(*answer),
        _ => Err(Failure::new("the desktop did not confirm the action; observe again before any input")),
    }
}

/// Discovery is bounded per page. Only ready devices are returned to the
/// model; checking readiness never captures a window or takes the desktop.
pub(super) async fn available(
    node: &Arc<Node>,
    id: &ResidentId,
    link: &Link,
    scope: &HubAccount,
    view: &View,
    query: Option<String>,
    offset: u32,
) -> Result<Answer, Failure> {
    use futures_util::{StreamExt, stream};
    let query = query.unwrap_or_default().to_lowercase();
    let mut targets = computers(node, link, view, scope)
        .into_iter()
        .filter(|m| m.supported && m.online && m.name.as_str().to_lowercase().contains(&query))
        .skip(offset as usize);
    let page: Vec<_> = targets.by_ref().take(12).collect();
    let next_offset = targets.next().and_then(|_| offset.checked_add(page.len() as u32));
    let results = stream::iter(page)
        .map(|m| async move {
            let timeout = std::time::Duration::from_secs(8);
            let check = setup(node, id, link, scope, &m.name);
            matches!(tokio::time::timeout(timeout, check).await, Ok(Ok(Answer::Configured))).then_some(m.name)
        })
        .buffered(4)
        .collect::<Vec<_>>()
        .await;
    let current = current_view(link)?;
    let computers = results
        .into_iter()
        .flatten()
        .filter(|m| super::Pair::live(view, scope, m).is_some_and(|p| Some(p) == super::Pair::live(&current, scope, m)))
        .collect();
    Ok(Answer::Computers { computers, next_offset })
}
