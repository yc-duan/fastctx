//! Reading a conversation's plan with nothing of the conversation held while
//! the plan is found: its copy here, or its hub, which may first have to be
//! connected. Only what the reading changes here is done under the
//! conversation's management gate: taking in the plugin's receipt of what it
//! was told, then showing the plan in its context and keeping the version it
//! has seen. That is done only where nothing the plan was found for changed
//! meanwhile: the conversation was not archived or brought back, it still
//! works for the account the plan was read as, and no newer version of the
//! plan was shown; otherwise the plan found is the answer and nothing here
//! changes. Another conversation's plan changes nothing here and takes no
//! gate at all.
//!
//! `plan_read: "earlier"` in `earlier-ways.json` reads under the gate
//! throughout, as before (`super::work_held`).

use std::sync::Arc;

use crate::Node;
use fastctx_net::link::{Link, Status};
use fastctx_types::{
    AccountName, Address, HubName, ResidentId,
    access::HubAccount,
    ipc::Failure,
    plan::{self, Page, words},
};

use super::{observed, selection};

pub(super) async fn read(
    node: &Arc<Node>,
    id: &ResidentId,
    options: (Option<&HubName>, Option<&AccountName>, Option<&HubAccount>),
    of: Option<plan::Of>,
    fixed: Option<&selection::Scope>,
) -> Result<plan::Result, Failure> {
    let (hub, account, requesting) = options;
    node.residents.active(id)?;
    let availability = node.residents.availability(id);
    let (about, _) = node.residents.about(id).ok_or_else(|| Failure::refused(words::RESIDENT))?;
    let whose = Address { machine: about.machine.clone(), resident: id.clone() };
    let previous = observed::load(node, id).await?;
    let selected = match fixed {
        Some(selected) => {
            selected.check(node, id)?;
            selected.clone()
        }
        None => {
            selection::here(node, id, &about, previous.as_ref().map(|seen| &seen.account), hub, account, requesting)?
        }
    };
    let scope = selected.account;
    let link = node.link_of(&scope.hub).ok_or_else(|| Failure::refused(words::ROUTE))?;
    let account = scope.account.clone();
    // Another conversation's plan is read as the account sees it, and is not
    // this conversation's to remember or keep in its context.
    if let Some(of) = &of {
        let page = link.plan_read_named(&account, of).await.map_err(Failure::new)?;
        return Ok(plan::Result::Page { page });
    }
    let page = find(node, &link, &whose, &account).await?;
    if let Some(other) = link.plan_of_another(&page, &whose) {
        return Err(Failure::not_run(words::elsewhere(other)));
    }
    if page.deleted() {
        return Err(Failure::new(words::DELETED));
    }
    if node.serves(&about.acting, &scope.hub, &scope.account) {
        let gate = node.residents.management(id)?;
        let _one = crate::gate_waits::alone(node, id, &gate).await?;
        node.residents.active(id)?;
        super::heard(node, id).await?;
        if still(node, id, availability, options, fixed, &scope).await? {
            // The conversation goes on being shown a newer version that came
            // in while this one was found: any version is newer than a plan
            // found not yet written (one written empty has a version).
            let shown_newer = observed::load(node, id).await?.is_some_and(|seen| {
                seen.account == scope
                    && match page.version() {
                        None => seen.version.is_some(),
                        Some(_) => seen.owner == page.owner && seen.version > page.version(),
                    }
            });
            if !shown_newer {
                super::publish_observed(node, id, scope, &page).await?;
            }
        }
    }
    Ok(plan::Result::Page { page })
}

/// Whether what the plan was found for holds still, read under the
/// conversation's gate: it was neither archived nor brought back since
/// `availability` was read, and the account selected for it now is `scope`,
/// one it works for.
async fn still(
    node: &Arc<Node>,
    id: &ResidentId,
    availability: Option<u64>,
    options: (Option<&HubName>, Option<&AccountName>, Option<&HubAccount>),
    fixed: Option<&selection::Scope>,
    scope: &HubAccount,
) -> Result<bool, Failure> {
    if node.residents.availability(id) != availability {
        return Ok(false);
    }
    let Some((about, _)) = node.residents.about(id) else { return Ok(false) };
    if !node.serves(&about.acting, &scope.hub, &scope.account) {
        return Ok(false);
    }
    let (hub, account, requesting) = options;
    let previous = observed::load(node, id).await?;
    let selected = match fixed {
        Some(selected) => selected.check(node, id).is_ok().then(|| selected.clone()),
        None => {
            selection::here(node, id, &about, previous.as_ref().map(|seen| &seen.account), hub, account, requesting)
                .ok()
        }
    };
    Ok(selected.is_some_and(|selected| &selected.account == scope))
}

/// The plan as fresh as it can be had: the copy here while it is as fresh as
/// anything seen of it here (design §15 `switch`); otherwise the hub's. While
/// the hub is not connected, a copy here answers at once rather than wait
/// for the connection (plan 3-5); one that cannot be reached leaves the copy
/// as the answer where there is one.
async fn find(node: &Arc<Node>, link: &Arc<Link>, whose: &Address, account: &AccountName) -> Result<Page, Failure> {
    if let Some(page) = copy(node, link, whose, account, Copy::Fresh).await {
        return Ok(page);
    }
    let online = || matches!(link.status(), Status::Online { .. });
    if !online()
        && let Some(page) = copy(node, link, whose, account, Copy::Any).await
    {
        return Ok(page);
    }
    match link.plan_read_of(account, whose).await {
        Ok(page) => Ok(page),
        Err(error) if !online() => copy(node, link, whose, account, Copy::Any).await.ok_or_else(|| Failure::new(error)),
        Err(error) => Err(Failure::new(error)),
    }
}

#[derive(Clone, Copy)]
enum Copy {
    /// Only one as fresh as anything seen of the plan here.
    Fresh,
    /// Whatever copy there is.
    Any,
}

/// The copy of the plan kept here, read where reading may block.
async fn copy(node: &Arc<Node>, link: &Arc<Link>, whose: &Address, account: &AccountName, which: Copy) -> Option<Page> {
    let (asking, resident, machine) = (node.clone(), whose.resident.clone(), whose.machine.clone());
    let (hub, reader) = (link.membership().id.to_string(), account.clone());
    fastctx_platform::task::spawn_blocking(move || match which {
        Copy::Fresh => crate::timeline::copied_records::fresh_plan(&asking, &resident, Some(&machine), &hub, &reader),
        Copy::Any => crate::timeline::copied_records::plan(&asking, &resident, Some(&machine), &hub, &reader),
    })
    .await
    .ok()
    .flatten()
}
