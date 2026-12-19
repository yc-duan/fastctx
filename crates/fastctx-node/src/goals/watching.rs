//! Account changes are observed at the conversation's home, including changes made by its remote jobs.

use super::{operations, records::Changed, scope};
use crate::Node;
use fastctx_types::access::HubAccount;
use fastctx_types::ipc::Failure;
use fastctx_types::{Address, ResidentId};
use std::collections::BTreeSet;
use std::sync::Arc;

pub(crate) fn watch_account(node: &Arc<Node>, account: &HubAccount) -> Vec<tokio::task::JoinHandle<()>> {
    if !node.goals.available() {
        return Vec::new();
    }
    let mut tasks = super::archive::start(node, account);
    let (node, account) = (node.clone(), account.clone());
    tasks.push(fastctx_platform::lasting::spawn(move || follow(node.clone(), account.clone())));
    tasks
}

async fn follow(node: Arc<Node>, account: HubAccount) {
    let mut again = crate::again::Again::default();
    let mut previous = None;
    loop {
        let result = consume(&node, &account).await;
        if let Err(error) = result
            && previous.as_ref() != Some(&error.message)
        {
            node.log.line(format_args!("watching account goals: {}", error.message));
            previous = Some(error.message);
        }
        tokio::time::sleep(again.next()).await;
    }
}

async fn consume(node: &Arc<Node>, account: &HubAccount) -> Result<(), Failure> {
    let mut changes = operations::bounded(node.goals.records.watch(account, operations::KIND)).await?;
    fastctx_platform::readings::counter("goals.watch.listed").add(1);
    // The watch starts with a complete list on the subscribed connection.
    let rows = operations::bounded(changes.next()).await?;
    let mut listed = BTreeSet::new();
    for row in rows {
        listed.insert(row.key.clone());
        refresh_one(node, account, row).await;
    }
    let pinned: Vec<_> = node.residents.everyone().map(|record| record.about.id).collect();
    for resident in pinned {
        if !listed.contains(resident.as_str()) && scope::pinned(node, &resident).await?.as_ref() == Some(account) {
            refresh_one(node, account, Changed { key: resident.to_string(), version: 0 }).await;
        }
    }
    loop {
        for row in changes.next().await? {
            refresh_one(node, account, row).await;
        }
    }
}

/// One conversation's trouble stays its own: the account's other goals go
/// on, and its goal is read again apart, with its own waits, until the
/// account's version of it is in place; no later change need come for it.
async fn refresh_one(node: &Arc<Node>, account: &HubAccount, row: Changed) {
    let key = row.key.clone();
    if let Err(failure) = refresh(node, account, row).await {
        node.log.line(format_args!("goal of {key}: {}; reading it again", failure.message));
        retry(node, account, key);
    }
}

pub(super) fn retry(node: &Arc<Node>, account: &HubAccount, key: String) {
    if !node.goals.retrying.lock().insert((account.clone(), key.clone())) {
        return;
    }
    let (node, account) = (node.clone(), account.clone());
    fastctx_platform::lasting::spawn(move || {
        let (node, account, key) = (node.clone(), account.clone(), key.clone());
        async move {
            let mut again = crate::again::Again::default();
            let mut told = None;
            loop {
                tokio::time::sleep(again.next()).await;
                let Some(link) = node.link_of(&account.hub) else { break };
                if link.view_current() {
                    let view = link.view();
                    if !view.may_act_for(&account.account, &view.me) {
                        break;
                    }
                }
                match refresh(&node, &account, Changed { key: key.clone(), version: 0 }).await {
                    Ok(()) => break,
                    Err(failure) if told.as_ref() != Some(&failure.message) => {
                        node.log.line(format_args!("goal of {key}: {}; reading it again", failure.message));
                        told = Some(failure.message);
                    }
                    Err(_) => {}
                }
            }
            node.goals.retrying.lock().remove(&(account, key));
        }
    });
}

async fn refresh(node: &Arc<Node>, account: &HubAccount, row: Changed) -> Result<(), Failure> {
    let Ok(resident) = row.key.parse::<ResidentId>() else { return Ok(()) };
    if !node.residents.knows(&resident) {
        return Ok(());
    }
    if scope::pinned(node, &resident).await?.is_some_and(|pinned| &pinned != account) {
        return Ok(());
    }
    if row.version != 0
        && node
            .goals
            .views
            .lock()
            .get(&resident)
            .is_some_and(|view| &view.account == account && view.version.is_some_and(|version| version >= row.version))
    {
        return Ok(());
    }
    if node.earlier.goal_view_held() {
        return refresh_held(node, account, &resident).await;
    }
    // Read from its hub with nothing of the conversation held: holding its
    // action gate, the words the user says to it would wait for the hub.
    let Some((about, _)) = node.residents.about(&resident) else { return Ok(()) };
    if !node.serves(&about.acting, &account.hub, &account.account) {
        return Ok(());
    }
    let address = Address { machine: node.machine(), resident: resident.clone() };
    let before = applied(node, &resident);
    let mut view = operations::read(node, &address, account).await?;
    let gate = crate::control_queue::gate(node, &resident);
    let action = gate.lock().await;
    let place = node.places.using(resident.as_str()).await;
    // Whatever was applied while it was read, a goal made or ended, may be
    // newer than what was read: it is read again with the gates held.
    if applied(node, &resident) != before {
        drop((place, action));
        return refresh_held(node, account, &resident).await;
    }
    // What is applied may still ask the hub, by design.
    let _through = fastctx_platform::doing::held_through("goal-view");
    // Applied only where nothing it was read for changed meanwhile: the
    // conversation still works for the account it is pinned to, and no newer
    // version of its goal was applied; a stop held here since is taken in.
    let Some((about, _)) = node.residents.about(&resident) else { return Ok(()) };
    if !node.serves(&about.acting, &account.hub, &account.account)
        || scope::pinned(node, &resident).await?.is_some_and(|pinned| &pinned != account)
        || applied_newer(node, &resident, account, &view)
    {
        return Ok(());
    }
    let hold = super::lifecycle::hold(node, &resident).await.map_err(|error| Failure::new(error.to_string()))?;
    view.pending = super::lifecycle::pending(node, &resident, &view, hold.as_ref());
    if view.goal.is_none() && scope::pinned(node, &resident).await?.is_none() {
        return Ok(());
    }
    scope::keep(node, &resident, account).await.map_err(|error| Failure::new(error.to_string()))?;
    let previous =
        node.goals.views.lock().get(&resident).and_then(|view| view.goal.as_ref()).map(|goal| goal.id.clone());
    if view.goal.is_none() || previous.is_some_and(|previous| view.goal.as_ref().is_none_or(|goal| goal.id != previous))
    {
        // The goal that ends is archived at its hub under the gates, by
        // design: a compare-and-swap of the account's records, not a read.
        let _through = fastctx_platform::doing::held_through("goal-archive");
        super::archive::for_resident(node, account, &resident).await?;
    }
    operations::apply(node, &resident, &view).await
}

/// What is applied of the conversation's goal now: for which account, its
/// version, and which goal.
pub(super) fn applied(node: &Node, resident: &ResidentId) -> Option<(HubAccount, Option<u64>, Option<String>)> {
    node.goals
        .views
        .lock()
        .get(resident)
        .map(|view| (view.account.clone(), view.version, view.goal.as_ref().map(|goal| goal.id.to_string())))
}

/// Whether a version of the goal newer than `view`'s was applied to the
/// conversation already, for the same account. A view without a version,
/// the record not there, is not held to be older than any.
fn applied_newer(node: &Node, resident: &ResidentId, account: &HubAccount, view: &fastctx_types::goals::View) -> bool {
    node.goals.views.lock().get(resident).is_some_and(|applied| {
        &applied.account == account
            && matches!((applied.version, view.version), (Some(applied), Some(read)) if applied > read)
    })
}

/// The goal read from its hub and applied with the conversation's gates
/// held throughout, as before (`goal_view_held: true` in `earlier-ways.json`).
async fn refresh_held(node: &Arc<Node>, account: &HubAccount, resident: &ResidentId) -> Result<(), Failure> {
    let resident = resident.clone();
    let gate = crate::control_queue::gate(node, &resident);
    let _action = gate.lock().await;
    let _place = node.places.using(resident.as_str()).await;
    // The goal is read from its hub and applied holding the conversation's
    // gates, by design.
    let _through = fastctx_platform::doing::held_through("goal-view");
    let Some((about, _)) = node.residents.about(&resident) else { return Ok(()) };
    if !node.serves(&about.acting, &account.hub, &account.account)
        || scope::pinned(node, &resident).await?.is_some_and(|pinned| &pinned != account)
    {
        return Ok(());
    }
    let address = Address { machine: node.machine(), resident: resident.clone() };
    let view = operations::read(node, &address, account).await?;
    if view.goal.is_none() && scope::pinned(node, &resident).await?.is_none() {
        return Ok(());
    }
    scope::keep(node, &resident, account).await.map_err(|error| Failure::new(error.to_string()))?;
    let previous =
        node.goals.views.lock().get(&resident).and_then(|view| view.goal.as_ref()).map(|goal| goal.id.clone());
    if view.goal.is_none() || previous.is_some_and(|previous| view.goal.as_ref().is_none_or(|goal| goal.id != previous))
    {
        super::archive::for_resident(node, account, &resident).await?;
    }
    operations::apply(node, &resident, &view).await
}
