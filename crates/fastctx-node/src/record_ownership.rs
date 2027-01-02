//! Conversation ownership, shared by visibility, admission and replica placement.

use crate::Node;
use fastctx_types::{
    AccountName, ResidentId,
    access::{Acting, HubId},
    residents::About,
};

/// Isolation at birth survives later grants and withdrawals. Legacy local
/// sessions belong to their computer; ambiguous remote births stay private.
pub(crate) fn shared(node: &Node, about: &About) -> bool {
    match crate::assists::host::kept(node, &about.id) {
        Ok(Some(assisted)) => !assisted,
        Ok(None) => matches!(about.acting, Acting::Here),
        Err(_) => false,
    }
}

pub(crate) fn origin(node: &Node, about: &About) -> Option<fastctx_types::MachineName> {
    if !shared(node, about) {
        return None;
    }
    node.residents.birth_machine(&about.id)
}

pub(crate) fn allows(node: &Node, about: &About, hub: &HubId, account: &AccountName) -> bool {
    let Some(link) = node.link_of(hub) else { return false };
    let view = link.view();
    let accounts = node.accounts_on(&link, &about.acting);
    fastctx_net::record_ownership::allows(&view.directory, account, &accounts, origin(node, about).as_ref())
}

pub(crate) fn resident(node: &Node, id: &ResidentId, hub: &HubId, account: &AccountName) -> bool {
    node.residents.about(id).is_some_and(|(about, _)| allows(node, &about, hub, account))
}

/// What each hub was told of each conversation here, on which connection:
/// told again only when what would be told changes, or on a new connection.
/// A conversation's records are registered at every full pass over the
/// replicas and before every history call, and the hub keeps what it is told.
#[derive(Default)]
pub(crate) struct Registered(fastctx_platform::sync::Mutex<std::collections::HashMap<(HubId, ResidentId), Told>>);

#[derive(PartialEq)]
struct Told {
    connection: jiff::Timestamp,
    account: AccountName,
    shared: bool,
    previous: Option<fastctx_types::MachineName>,
    file_parent: Option<ResidentId>,
    /// Whether what it was born as was said: once it is born whole.
    born: bool,
}

/// Registration contains coordinates and birth mode only, never document text.
pub(crate) async fn register(
    node: &std::sync::Arc<Node>,
    resident: &ResidentId,
    acting: &Acting,
) -> Result<(), fastctx_types::ipc::Failure> {
    let Some(scope) = crate::placement::account(node, acting, None)? else { return Ok(()) };
    register_at(node, resident, acting, &scope).await
}

/// Continues a handoff for the account selected before other logins arrived.
pub(crate) async fn register_at(
    node: &std::sync::Arc<Node>,
    resident: &ResidentId,
    acting: &Acting,
    scope: &fastctx_types::access::HubAccount,
) -> Result<(), fastctx_types::ipc::Failure> {
    #[cfg(target_os = "linux")]
    let staged = !node.logins.transferring.lock().is_empty();
    #[cfg(target_os = "linux")]
    if staged && node.residents.about(resident).is_some_and(|(about, _)| receiving(node, &about)) {
        return Err(fastctx_types::ipc::Failure::not_run("the conversation is waiting for its signed handoff"));
    }
    announce(node, resident, acting, scope).await
}

/// An imported room can be visible to the replica worker before its
/// handoff has committed. Its new address is published by the signed
/// release, never by an ordinary startup registration.
#[cfg(target_os = "linux")]
pub(crate) fn receiving(node: &Node, about: &fastctx_types::residents::About) -> bool {
    about.home.as_ref().is_some_and(|h| node.logins.transferring.lock().contains(h))
}

/// Complete the ordinary birth record after the hub accepted its location.
#[cfg(target_os = "linux")]
pub(crate) async fn received(
    node: &std::sync::Arc<Node>,
    about: &fastctx_types::residents::About,
    ticket: &fastctx_net::login_transfer::Ticket,
) -> Result<(), fastctx_types::ipc::Failure> {
    let scope = fastctx_types::access::HubAccount { hub: ticket.hub.clone(), account: ticket.owner.clone() };
    announce(node, &about.id, &about.acting, &scope).await
}

async fn announce(
    node: &std::sync::Arc<Node>,
    resident: &ResidentId,
    acting: &Acting,
    scope: &fastctx_types::access::HubAccount,
) -> Result<(), fastctx_types::ipc::Failure> {
    if !node.serves(acting, &scope.hub, &scope.account) {
        return Err(fastctx_types::ipc::Failure::refused("the conversation no longer serves its record account"));
    }
    let Some(link) = node.link_of(&scope.hub) else { return Ok(()) };
    if !link.view().shared_records {
        return Ok(());
    }
    let kept = {
        let (reading, whose) = (node.clone(), resident.clone());
        fastctx_platform::task::blocking(move || crate::assists::host::kept(&reading, &whose)).await?
    };
    let shared = match kept {
        Some(assisted) => !assisted,
        None => matches!(acting, Acting::Here),
    };
    let previous = node.residents.birth_machine(resident);
    let about = node.residents.about(resident).map(|(about, _)| about);
    let born_at = about.as_ref().map(|about| about.born_at);
    // What it was born as, for this account, which the hub keeps once
    // (design-forget-account-v2.md F0): said once it is born whole, one
    // working by an assistance once it knows the login it was born in, a
    // Claude Code one as its first session is started (codex-87c8bbd9).
    let born = about.as_ref().and_then(|about| {
        let born =
            about.born_as.as_ref()?.iter().find(|born| born.hub == scope.hub && born.account == scope.account)?;
        (!born.assisted || about.login.is_some()).then(|| born.clone())
    });
    let colleague =
        about.as_ref().is_some_and(|about| matches!(about.origin, fastctx_types::residents::Origin::Colleague { .. }));
    #[cfg(target_os = "linux")]
    let file_parent = crate::login_transfer::pin_parent(node, resident);
    #[cfg(not(target_os = "linux"))]
    let file_parent: Option<ResidentId> = None;
    if file_parent.is_some() && !link.view().login_transfer {
        return Err(fastctx_types::ipc::Failure::not_run("an updated hub is required to keep inherited files"));
    }
    let key = (scope.hub.clone(), resident.clone());
    let told = match link.status() {
        fastctx_net::link::Status::Online { since, .. } => Some(Told {
            connection: since,
            account: scope.account.clone(),
            shared,
            previous: previous.clone(),
            file_parent: file_parent.clone(),
            born: born.is_some(),
        }),
        _ => None,
    };
    if told.is_some() && node.registered.0.lock().get(&key) == told.as_ref() {
        return Ok(());
    }
    let answered = link
        .owned_records(
            &scope.account,
            fastctx_types::owned_records::Request::Register {
                resident: resident.clone(),
                shared,
                previous,
                born_at,
                file_parent,
                generation: born.as_ref().map(|born| born.generation),
                assisted: born.as_ref().is_some_and(|born| born.assisted),
                born_under: born.and_then(|born| born.grant),
                colleague,
            },
        )
        .await
        .map_err(fastctx_types::ipc::Failure::new)?;
    // What it was born as counts as told only where the hub kept it, so a hub
    // that did not, from before it kept births, is told again
    // (codex-87c8bbd9).
    let kept = matches!(&answered, fastctx_types::owned_records::Response::Conversation { conversation }
        if conversation.birth.generation.is_some());
    if let Some(mut told) = told {
        told.born &= kept;
        node.registered.0.lock().insert(key, told);
    }
    Ok(())
}

pub(crate) async fn project_origin(
    node: &Node,
    caller: &crate::town::caller::Caller,
    owner: Option<&fastctx_types::access::HubAccount>,
) -> Result<Option<fastctx_types::MachineName>, fastctx_types::ipc::Failure> {
    use crate::town::caller::Caller;
    Ok(match caller {
        Caller::User => Some(node.machine()),
        Caller::Resident(address) if node.is_me(&address.machine) => {
            node.residents.about(&address.resident).and_then(|(about, _)| origin(node, &about))
        }
        Caller::Resident(address) => {
            let scope = owner.ok_or_else(|| {
                fastctx_types::ipc::Failure::refused("a remote conversation needs an account for its project")
            })?;
            let link = node
                .link_of(&scope.hub)
                .ok_or_else(|| fastctx_types::ipc::Failure::new("the project's hub is unavailable"))?;
            // A hub or a conversation's machine from before the records
            // keeps none of its ownership: the project is its account's
            // own, as before them.
            if !link.view().shared_records {
                return Ok(None);
            }
            let response = link
                .owned_records(
                    &scope.account,
                    fastctx_types::owned_records::Request::Resolve { conversation: address.clone() },
                )
                .await
                .map_err(fastctx_types::ipc::Failure::new)?;
            match response {
                fastctx_types::owned_records::Response::Conversation { conversation } => conversation.shared_on,
                fastctx_types::owned_records::Response::Unregistered => None,
                _ => return Err(fastctx_types::ipc::Failure::new("the conversation ownership was not returned")),
            }
        }
        _ => None,
    })
}
