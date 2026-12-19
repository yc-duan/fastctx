//! Bind a newly registered conversation using current hub authority.
//! A notice is only a hint. It never authorizes a working copy or proves
//! the absence of any other conversation.

use super::{
    publication,
    state::{self, Folder},
    sync,
};
use crate::Node;
use fastctx_net::link::Link;
use fastctx_types::{
    AccountName, Address,
    access::HubAccount,
    account_records::{Changed, Metadata},
    owned_records::{Conversation, Request, Response},
    replicas::{Document, Head, Scope},
};
use std::sync::Arc;

fn owner(link: &Link) -> Result<Option<AccountName>, String> {
    let view = crate::authorization::current_view(link).map_err(|error| error.to_string())?;
    Ok(view
        .me()
        .filter(|member| !member.managed && member.is_machine())
        .and_then(|member| member.home.as_ref().filter(|home| member.logins.contains(home)))
        .cloned())
}

pub(super) async fn registration(node: &Arc<Node>, link: &Arc<Link>, change: &Changed) -> Result<(), String> {
    let Some(account) = owner(link)? else { return Ok(()) };
    let resident = change.metadata.key.parse::<fastctx_types::ResidentId>().map_err(|e| e.to_string())?;
    // A co-reader need not know the writer. The hub resolves an unqualified
    // name only if it is unambiguous among this account's conversations.
    let address =
        change.metadata.by.as_ref().map(|machine| Address { resident: resident.clone(), machine: machine.clone() });
    let request = Request::PlanHead { resident: resident.clone(), conversation: address };
    let found = link.owned_records(&account, request).await;
    let (conversation, metadata) = match found {
        Ok(Response::PlanHead { conversation: Some(conversation), metadata })
            if conversation.account == change.account && conversation.address.resident == resident =>
        {
            (*conversation, metadata)
        }
        Ok(Response::PlanHead { conversation: None, .. }) if account != change.account => return Ok(()),
        _ => {
            // An ambiguous id, a concurrent move or an older peer needs
            // the ordinary authoritative catalog, coalesced for this hub.
            super::updates::schedule(node, link.hub(), super::updates::Change::All("registration_lookup"));
            return Ok(());
        }
    };
    let view = crate::authorization::current_view(link).map_err(|error| error.to_string())?;
    let Some(member) = view.me().filter(|m| m.home.as_ref() == Some(&account)) else { return Ok(()) };
    if !fastctx_net::record_ownership::keeps(
        &view.directory,
        member,
        std::slice::from_ref(&conversation.account),
        conversation.shared_on.as_ref(),
    ) {
        return Ok(());
    }
    apply(node, link, account, conversation, metadata).await?;
    fastctx_platform::readings::counter("replicas.conversation.discovered").add(1);
    node.memory_changed();
    Ok(())
}

pub(super) async fn prepare(node: &Arc<Node>, link: &Arc<Link>, conversation: Conversation) -> Result<(), String> {
    let account = owner(link)?.ok_or("this computer has no registered account")?;
    let page = link.owned_plan_read(&account, &conversation.address).await?;
    apply(node, link, account, conversation, page.metadata).await
}

async fn apply(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: AccountName,
    conversation: Conversation,
    plan: Option<Metadata>,
) -> Result<(), String> {
    state::loaded(node).await.map_err(|e| e.to_string())?;
    if super::deleted::here(node, &conversation.address).await? {
        return Ok(());
    }
    let view = crate::authorization::current_view(link).map_err(|error| error.to_string())?;
    let member = view.me().filter(|m| m.home.as_ref() == Some(&account)).ok_or("the working copy account changed")?;
    if !fastctx_net::record_ownership::keeps(
        &view.directory,
        member,
        std::slice::from_ref(&conversation.account),
        conversation.shared_on.as_ref(),
    ) {
        return Err("this computer no longer keeps that conversation's records".into());
    }
    let account = HubAccount { hub: link.hub().clone(), account };
    let opened = view.account(&conversation.account).ok_or("the conversation account is unavailable")?.opened;
    let scope = Scope::Conversation { conversation: conversation.clone() };
    let path = sync::folder(node, link, &scope)?;
    let binding = node.clone();
    let place = path.parent().ok_or("history has no conversation directory")?.to_path_buf();
    let source = HubAccount { hub: account.hub.clone(), account: conversation.account.clone() };
    let registered = conversation.clone();
    fastctx_platform::task::blocking(move || {
        crate::placement::ownership::bind_registered(&binding, &place, &source, &registered)
    })
    .await
    .map_err(|e| e.to_string())?;
    publication::folder(node, Folder { account: account.clone(), scope: scope.clone(), path }).await?;
    sync::apply(
        node,
        link,
        &account,
        Head {
            owner: conversation.account.clone(),
            opened,
            document: Document::Plan { owner: conversation.address.clone() },
            version: plan.as_ref().map(|m| m.version),
            retired: plan.is_some_and(|m| m.deleted),
            deleted: false,
            history: None,
        },
    )
    .await?;
    if !crate::history::switch::enabled(node, &account) || crate::history::import::settling(node, &scope) {
        return Ok(());
    }
    let catalog = link.conversation_history_catalog(&account.account, &conversation.address).await?;
    for head in sync::heads(&conversation.account, opened, &scope, catalog) {
        sync::apply(node, link, &account, head).await?;
    }
    Ok(())
}
