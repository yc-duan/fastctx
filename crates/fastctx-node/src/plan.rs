//! Plans are stored on the hub, written there from each conversation's plan
//! file (`plan_file`); only a conversation's observed revision lives here.
//! A command reads the plan; it changes as its file does.

use std::sync::Arc;

use crate::{Node, town::caller::Caller};
use fastctx_types::{
    AccountName, Address, HubName, ResidentId,
    access::{Acting, HubAccount, Purpose},
    ipc::Failure,
    plan::{self, Author, Operation, Page, words},
    remote::{RemoteCall, RemoteReply},
    residents::About,
};
mod observed;
mod read;
pub(crate) mod selection;
use observed::{Seen, keep as keep_seen, read as seen};

fn remember(node: &Node, id: &ResidentId, account: HubAccount, page: &Page) -> Result<(), Failure> {
    keep_seen(node, id, &Seen { account, owner: page.owner.clone(), version: page.version() })
}

/// Shows `page` in the conversation's context, then keeps it as the version
/// the conversation has seen.
async fn publish_observed(node: &Arc<Node>, id: &ResidentId, account: HubAccount, page: &Page) -> Result<(), Failure> {
    let version =
        serde_json::to_string(&Seen { account: account.clone(), owner: page.owner.clone(), version: page.version() })
            .map_err(|error| Failure::new(error.to_string()))?;
    crate::context::plan(node, id, page, &version).await.map_err(|error| Failure::new(error.to_string()))?;
    let (keeping, resident, page) = (node.clone(), id.clone(), page.clone());
    fastctx_platform::task::spawn_blocking(move || remember(&keeping, &resident, account, &page))
        .await
        .map_err(|error| Failure::new(error.to_string()))?
}

pub(crate) async fn call(
    node: &Arc<Node>,
    caller: &Caller,
    hub: Option<HubName>,
    account: Option<AccountName>,
    operation: Operation,
    of: Option<plan::Of>,
) -> Result<plan::Result, Failure> {
    let Caller::Resident(address) = caller else {
        return Err(Failure::not_run(words::RESIDENT));
    };
    if node.is_me(&address.machine) {
        return here(node, &address.resident, hub.as_ref(), account.as_ref(), None, operation, of).await;
    }
    let acting = selection::remote(node, address, hub.as_ref(), account.as_ref()).await?;
    let link = node.link_of(&acting.hub).ok_or_else(|| Failure::refused(words::ROUTE))?;
    let call = RemoteCall::Plan { resident: address.resident.clone(), operation, of };
    match crate::record_changes::transport::linked(&link, &address.machine, &acting.account, Purpose::Echo, call)
        .await?
    {
        RemoteReply::Plan { result } => Ok(result),
        _ => Err(Failure::new(words::REPLY)),
    }
}

pub(crate) async fn here(
    node: &Arc<Node>,
    id: &ResidentId,
    hub: Option<&HubName>,
    account: Option<&AccountName>,
    requesting: Option<&HubAccount>,
    operation: Operation,
    of: Option<plan::Of>,
) -> Result<plan::Result, Failure> {
    work(node, id, (hub, account, requesting), operation, of, None).await
}

pub(crate) async fn here_selected(
    node: &Arc<Node>,
    id: &ResidentId,
    scope: &selection::Scope,
    preparation: Option<&crate::placement::location::selection::Selected>,
    operation: Operation,
    of: Option<plan::Of>,
) -> Result<plan::Result, Failure> {
    work(node, id, (None, None, None), operation, of, Some((scope, preparation))).await
}

async fn work(
    node: &Arc<Node>,
    id: &ResidentId,
    options: (Option<&HubName>, Option<&AccountName>, Option<&HubAccount>),
    operation: Operation,
    of: Option<plan::Of>,
    fixed: Option<(&selection::Scope, Option<&crate::placement::location::selection::Selected>)>,
) -> Result<plan::Result, Failure> {
    if matches!(operation, Operation::Read) && !node.earlier.plan_read_earlier() {
        return read::read(node, id, options, of, fixed.map(|(scope, _)| scope)).await;
    }
    work_held(node, id, options, operation, of, fixed).await
}

/// Reads or answers a write of the plan with the conversation's management
/// gate held throughout, the hub's answer awaited within it: how a write is
/// answered, and how a read goes where `earlier-ways.json` asks for it.
async fn work_held(
    node: &Arc<Node>,
    id: &ResidentId,
    options: (Option<&HubName>, Option<&AccountName>, Option<&HubAccount>),
    operation: Operation,
    of: Option<plan::Of>,
    fixed: Option<(&selection::Scope, Option<&crate::placement::location::selection::Selected>)>,
) -> Result<plan::Result, Failure> {
    let (hub, account, requesting) = options;
    let gate = node.residents.management(id)?;
    let _one = crate::gate_waits::alone(node, id, &gate).await?;
    node.residents.active(id)?;
    heard(node, id).await?;
    let (about, _) = node.residents.about(id).ok_or_else(|| Failure::refused(words::RESIDENT))?;
    let whose = Address { machine: about.machine.clone(), resident: id.clone() };
    let previous = observed::load(node, id).await?;
    let selected = match fixed {
        Some((selected, _)) => {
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
    let result = match operation {
        Operation::Read => {
            // Another conversation's plan is read as the account sees it, and
            // is not this conversation's to remember or keep in its context.
            if let Some(of) = &of {
                let page = link.plan_read_named(&account, of).await.map_err(Failure::new)?;
                return Ok(plan::Result::Page { page });
            }
            // The copy here first, while it is as fresh as anything seen here
            // of the plan (design §15 `switch`); otherwise the hub.
            let fresh = {
                let (asking, resident, machine) = (node.clone(), whose.resident.clone(), whose.machine.clone());
                let (hub, reader) = (link.membership().id.to_string(), account.clone());
                fastctx_platform::task::spawn_blocking(move || {
                    crate::timeline::copied_records::fresh_plan(&asking, &resident, Some(&machine), &hub, &reader)
                })
                .await
                .ok()
                .flatten()
            };
            let page = match fresh {
                Some(page) => Ok(page),
                None => link.plan_read_of(&account, &whose).await,
            };
            let page = match page {
                Ok(page) => page,
                // The hub not reached: the plan as the copy here holds it (plan 3-5).
                Err(error) if !matches!(link.status(), fastctx_net::link::Status::Online { .. }) => {
                    let (asking, resident, machine) = (node.clone(), whose.resident.clone(), whose.machine.clone());
                    let (hub, reader) = (link.membership().id.to_string(), account.clone());
                    fastctx_platform::task::spawn_blocking(move || {
                        crate::timeline::copied_records::plan(&asking, &resident, Some(&machine), &hub, &reader)
                    })
                    .await
                    .ok()
                    .flatten()
                    .ok_or_else(|| Failure::new(error))?
                }
                Err(error) => return Err(Failure::new(error)),
            };
            if let Some(other) = link.plan_of_another(&page, &whose) {
                return Err(Failure::not_run(words::elsewhere(other)));
            }
            if page.deleted() {
                return Err(Failure::new(words::DELETED));
            }
            plan::Result::Page { page }
        }
        // The plan changes as its file does; an older command that writes
        // it whole is told where the file is.
        Operation::Write { .. } => {
            let _ = (previous, scope);
            let location = match fixed.and_then(|(_, preparation)| preparation) {
                Some(preparation) => preparation.prepare(node, id, &about.origin, &about.acting).await?,
                None => crate::placement::location::prepare(node, id, &about.origin, &about.acting).await?,
            }
            .ok_or_else(|| Failure::not_run("there is no online working computer for the plan file"))?;
            return Err(Failure::not_run(words::file(
                std::path::Path::new(&crate::placement::plan_path(&location)),
                &location.machine,
            )));
        }
    };
    if let plan::Result::Page { page } = &result
        && node.serves(&about.acting, &scope.hub, &scope.account)
    {
        publish_observed(node, id, scope, page).await?;
    }
    Ok(result)
}

async fn heard(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    let (reading, resident) = (node.clone(), id.clone());
    fastctx_platform::task::spawn_blocking(move || crate::context::plugin_heard(&reading, &resident))
        .await
        .map_err(|error| Failure::new(error.to_string()))?
        .map_err(|error| Failure::new(error.to_string()))
}

pub(crate) enum Projection {
    Current,
    Deferred(String),
}

/// A turn can proceed with its last plan while the background reader
/// catches up. Only a completed read satisfies the current revision.
pub(crate) async fn context(node: &Arc<Node>, id: &ResidentId, acting: &Acting) -> Result<bool, Failure> {
    match project(node, id, acting).await? {
        Projection::Current => Ok(true),
        Projection::Deferred(_) => {
            crate::context::request_plan(node, id);
            Ok(false)
        }
    }
}

/// Refreshes the plan without advancing the conversation's observed revision.
/// A native conversation with several accounts selects one by reading its
/// plan explicitly. Context must not choose an account on its behalf.
pub(crate) async fn project(node: &Arc<Node>, id: &ResidentId, acting: &Acting) -> Result<Projection, Failure> {
    let previous = observed::load(node, id).await?;
    let selected = previous.as_ref().map(|seen| seen.account.clone()).or_else(|| only_account(node, acting));
    let Some(scope) = selected else { return unavailable(node, id).await };
    if !node.serves(acting, &scope.hub, &scope.account) {
        unavailable(node, id).await?;
        return Err(Failure::refused(words::ROUTE));
    }
    let Some(link) = node.link_of(&scope.hub) else {
        unavailable(node, id).await?;
        return Err(Failure::new(words::ROUTE));
    };
    let view = link.view();
    if !view.account_records || !view.conversation_plans {
        return unavailable(node, id).await;
    }
    let whose = Address { machine: node.machine(), resident: id.clone() };
    let Some(generation) = node.plan_reads.begin(id, &scope, &whose) else { return Ok(Projection::Current) };
    let mut page = match link.plan_read_of(&scope.account, &whose).await {
        Ok(page) => page,
        Err(why) => return Ok(Projection::Deferred(why)),
    };
    // Another's is not this one's to see, nor its version this one's to
    // write over.
    if link.plan_of_another(&page, &whose).is_some() {
        page = Page { owner: page.owner, metadata: None, body: None };
    } else {
        // Whether its file takes the plan is read from its records.
        let (pulling, whose, pulled) = (node.clone(), id.clone(), page.clone());
        fastctx_platform::task::blocking(move || crate::plan_file::pulled(&pulling, &whose, &pulled)).await;
    }
    let version = serde_json::to_string(&Seen { account: scope, owner: page.owner.clone(), version: page.version() })
        .map_err(|error| Failure::new(error.to_string()))?;
    crate::context::plan(node, id, &page, &version).await.map_err(|error| Failure::new(error.to_string()))?;
    node.plan_reads.done(id, generation);
    Ok(Projection::Current)
}

async fn unavailable(node: &Arc<Node>, id: &ResidentId) -> Result<Projection, Failure> {
    crate::context::plan_unavailable(node, id).await.map_err(|error| Failure::new(error.to_string()))?;
    Ok(Projection::Current)
}

/// Writes `markdown`, what the plan file of the conversation `id` holds
/// now, as the plan's next version, written by the conversation. A version
/// another wrote meanwhile is written over: the file is the plan. None where
/// no hub keeps plans for it.
pub(crate) async fn save(node: &Arc<Node>, id: &ResidentId, markdown: String) -> Result<Option<Page>, Failure> {
    if !crate::plan_file::allowed(node, id)? {
        return Err(Failure::not_run("this conversation has no plan file on this machine"));
    }
    let (about, _) = node.residents.about(id).ok_or_else(|| Failure::refused(words::RESIDENT))?;
    let whose = Address { machine: about.machine.clone(), resident: id.clone() };
    let previous = observed::load(node, id).await?;
    let selected = previous.as_ref().map(|seen| seen.account.clone()).or_else(|| only_account(node, &about.acting));
    let Some(scope) = selected else { return Ok(None) };
    let Some(link) = node.link_of(&scope.hub) else { return Ok(None) };
    if !link.view().conversation_plans {
        return Ok(None);
    }
    for _ in 0..3 {
        // The plan kept under this short name may be that of a conversation
        // of the same one on another machine, and become so between two
        // tries: each try looks, and writes only over the version it saw.
        let current = link.plan_read(&scope.account, id.clone()).await.map_err(Failure::new)?;
        if let Some(other) = link.plan_of_another(&current, &whose) {
            return Err(Failure::not_run(words::elsewhere(other)));
        }
        let author = Author::Resident { address: whose.clone() };
        match link
            .plan_write(&scope.account, id.clone(), current.version(), markdown.clone(), author, None)
            .await
            .map_err(Failure::new)?
        {
            plan::Result::Page { page } => {
                publish_observed(node, id, scope, &page).await?;
                return Ok(Some(page));
            }
            plan::Result::Conflict { .. } => {}
        }
    }
    Err(Failure::new(words::CONFLICT))
}

pub(crate) async fn load_account(
    node: &Arc<Node>,
    id: &ResidentId,
    acting: &Acting,
) -> Result<Option<HubAccount>, Failure> {
    let (node, id, acting) = (node.clone(), id.clone(), acting.clone());
    fastctx_platform::task::spawn_blocking(move || file_account(&node, &id, &acting))
        .await
        .map_err(|error| Failure::new(error.to_string()))?
}

pub(crate) fn file_account(node: &Node, id: &ResidentId, acting: &Acting) -> Result<Option<HubAccount>, Failure> {
    crate::placement::account(node, acting, seen(node, id)?.map(|seen| seen.account))
}

/// The one account `acting` works for, where it is one.
fn only_account(node: &Node, acting: &Acting) -> Option<HubAccount> {
    crate::placement::account(node, acting, None).ok().flatten()
}

pub(crate) fn context_seen(node: &Node, id: &ResidentId, version: &str) -> Result<(), Failure> {
    let observed: Seen = serde_json::from_str(version).map_err(|error| Failure::new(error.to_string()))?;
    keep_seen(node, id, &observed)
}

/// Before the identity record goes, remove the owner's plan at every account it
/// can belong to. Failure retains the existing durable conversation-deletion intent.
pub(crate) async fn delete(node: &Arc<Node>, about: &About) -> Result<(), Failure> {
    let mut scopes = match &about.acting {
        Acting::Accounts { accounts } => accounts.clone(),
        Acting::Here => node
            .links()
            .into_iter()
            .flat_map(|link| {
                node.accounts_on(&link, &Acting::Here)
                    .into_iter()
                    .map(move |account| HubAccount { hub: link.membership().id.clone(), account })
            })
            .collect(),
    };
    if let Some(seen) = observed::load(node, &about.id).await?
        && !scopes.contains(&seen.account)
    {
        scopes.push(seen.account);
    }
    for scope in scopes {
        let link = node.link_of(&scope.hub).ok_or_else(|| Failure::new(words::ROUTE))?;
        link.refresh_unless_current().await.map_err(Failure::new)?;
        // Earlier hubs never held plans; their conversations retain their former deletion behavior.
        if !link.view().conversation_plans {
            continue;
        }
        let deleted: Result<(), String> = async {
            if link.view().shared_records {
                link.owned_records(
                    &scope.account,
                    fastctx_types::owned_records::Request::Delete { resident: about.id.clone() },
                )
                .await
                .map_err(|error| error.to_string())?;
                return Ok(());
            }
            // Another conversation's of the same short name stays.
            let page = link.plan_read(&scope.account, about.id.clone()).await.map_err(|error| error.to_string())?;
            if link
                .plan_of_another(&page, &Address { machine: about.machine.clone(), resident: about.id.clone() })
                .is_some()
            {
                return Ok(());
            }
            link.plan_delete(&scope.account, &about.id).await.map_err(|error| error.to_string())
        }
        .await;
        match deleted {
            Ok(()) => {}
            // An account the hub has no more, or one this machine may not act
            // for now — another of the name — keeps nothing there of this
            // machine's to delete.
            Err(why) if why.contains("there is no account") || why.contains(" may not act for the account ") => {
                node.log.line(format_args!(
                    "the plan of {} at {}: {why}; nothing is left there to delete",
                    about.id, scope.account
                ));
            }
            Err(why) => return Err(Failure::new(why)),
        }
    }
    Ok(())
}

/// Generic record calls must not write what has a command or a file of its own.
pub(crate) fn records_allowed(
    node: &Node,
    caller: &Caller,
    request: &fastctx_types::account_records::Request,
) -> Result<(), Failure> {
    use fastctx_types::account_records::Request;
    if (request.kind() == fastctx_types::memories::KIND || fastctx_types::background::private_kind(request.kind())) && !matches!(caller, Caller::User) {
        return Err(Failure::refused("personal memories are managed by the signed-in user"));
    }
    if matches!(request.kind(), fastctx_types::storage::KIND | fastctx_types::storage::FILE_KIND)
        && !matches!(caller, Caller::User)
    {
        return Err(Failure::refused("storage records belong to the signed-in person"));
    }
    // A goal changes only through the goal command's restricted state entry; a
    // resident or page writing the record directly would bypass that (the goal
    // runtime's own provider reaches the record below this gate, not through it).
    if [crate::goals::operations::KIND, crate::goals::past::KIND].contains(&request.kind())
        && matches!(request, Request::Write { .. } | Request::Delete { .. })
        && matches!(caller, Caller::Resident(_))
    {
        return Err(Failure::refused(fastctx_types::goals::words::DIRECT_RECORD));
    }
    if matches!(request.kind(),"sentinel" | "sentinel-settings") {
        return Err(Failure::not_run(crate::retired::CLOSED));
    }
    // What a source holds is written by its computer's node alone.
    if request.kind() == fastctx_types::skill_sources::SOURCE_KIND
        && matches!(request, Request::Write { .. } | Request::Delete { .. })
        && matches!(caller, Caller::Resident(_))
    {
        return Err(Failure::refused("what a skill source holds is written by the computer it is on"));
    }
    // Skills are the user's to write: a session reads them, never changes them.
    if [fastctx_types::skills::KIND, fastctx_types::skills::INDEX_KIND].contains(&request.kind())
        && matches!(request, Request::Write { .. } | Request::Delete { .. })
        && matches!(caller, Caller::Resident(_))
    {
        return Err(Failure::refused(fastctx_types::skills::words::USER_ONLY));
    }
    if request.kind() != plan::KIND
        || matches!(request, Request::MemoryPage { .. } | Request::ReadOnce { .. } | Request::Read { .. } | Request::List { .. })
    {
        return Ok(());
    }
    if let Caller::Resident(address) = caller
        && !node.is_me(&address.machine)
    {
        return Err(Failure::refused(words::RESIDENT));
    }
    Ok(())
}
