//! Resource-level record access keeps the reader separate from the opener.

pub(crate) mod deletion;
mod file_routes;
pub(crate) mod hints;
pub(crate) mod index;
mod plans;
mod projection;
pub(crate) mod record_deletions;
mod registration;
pub(crate) use file_routes::from_parent;
pub(crate) use registration::birth_kept;
pub(crate) use registration::identity as conversation_identity;
mod replicas;
pub(crate) mod submission;

use crate::{
    Hub,
    account_records::{self, storage},
};
use fastctx_net::{authorization::Action, sign::PublicKey, wire::Told};
use fastctx_types::{
    AccountName, Address, MachineName,
    account_records::{Request as RecordRequest, Response as RecordResponse},
    owned_records::{Conversation, Request, Response},
};
use jiff::Timestamp;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Access {
    pub actor: AccountName,
    pub actor_opened: Timestamp,
    pub conversation: Conversation,
}

pub(crate) fn allows<L: fastctx_net::authorization::Lookup + ?Sized>(
    directory: &L,
    actor: &AccountName,
    conversation: &Conversation,
) -> bool {
    fastctx_net::record_ownership::allows(
        directory,
        actor,
        std::slice::from_ref(&conversation.account),
        born_on(directory, conversation),
    )
}

/// The machine a conversation was born on, while the member of that name is
/// the very machine it was born on: one that took the name after the first
/// left the network (or was renamed to it) holds none of its records.
pub(crate) fn born_on<'a, L: fastctx_net::authorization::Lookup + ?Sized>(
    directory: &L,
    conversation: &'a Conversation,
) -> Option<&'a MachineName> {
    let machine = conversation.shared_on.as_ref()?;
    born_there(directory, machine, conversation.born_seal.as_deref()).then_some(machine)
}

pub(crate) fn born_there<L: fastctx_net::authorization::Lookup + ?Sized>(
    directory: &L,
    machine: &MachineName,
    seal: Option<&str>,
) -> bool {
    seal.is_some_and(|seal| {
        directory.find_member(machine).and_then(fastctx_net::record_ownership::seal).is_some_and(|now| now == seal)
    })
}

/// A conversation as it is told to others: its birth machine only while
/// that machine is still the one it was born on.
pub(crate) fn verified<L: fastctx_net::authorization::Lookup + ?Sized>(
    directory: &L,
    conversation: &Conversation,
) -> Conversation {
    let mut told = conversation.clone();
    if born_on(directory, conversation).is_none() {
        told.shared_on = None;
        told.born_seal = None;
    }
    told
}

pub(crate) fn check(
    hub: &Hub,
    store: &crate::store::Snapshot,
    from: &MachineName,
    key: &PublicKey,
    owner: &AccountName,
    opened: Timestamp,
    access: &Access,
) -> Result<(), String> {
    let directory = &store.indexed();
    let resident = access.conversation.address.resident.as_str();
    let identity = (owner.clone(), opened, resident.to_string());
    let (current, live, reads) = {
        let owners = hub.account_records.owners.lock();
        let current = owners.of_record(owner, opened, fastctx_types::owned_records::KIND, resident).is_some();
        (
            current,
            owners.live(directory, &identity),
            owners.reads(directory, &access.actor, &identity, &access.conversation),
        )
    };
    if !current {
        return Err("this conversation was deleted".into());
    }
    account_records::check(store, from, key, &access.actor, access.actor_opened)?;
    // A body's conversation outlives its opener's account (§29, 2.6).
    if owner != &access.conversation.account || !live {
        return Err("the record's owning account was replaced".into());
    }
    if !reads {
        return Err("this account no longer owns that conversation's records".into());
    }
    Ok(())
}

pub(crate) fn scoped_body(kind: &str) -> bool {
    matches!(kind, "goal_text" | "goal_history" | "goal_writes")
}

pub(crate) fn record_key(conversation: &Conversation, kind: &str, key: &str) -> Result<(), String> {
    let resident = conversation.address.resident.as_str();
    let allowed = match kind {
        fastctx_types::plan::KIND | "goal" | "goal_past" => key == resident,
        fastctx_types::history::RECORD_KIND => key
            .strip_prefix(resident)
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(|name| fastctx_types::history::markdown::check_name(name).is_ok()),
        "goal_text" => key.starts_with("t-"),
        "goal_history" => key.starts_with("h-"),
        "goal_writes" => key.starts_with("w-"),
        _ => false,
    };
    if allowed { Ok(()) } else { Err("this key is not a record of that conversation".into()) }
}

/// Whether `machine` registered a conversation's records here.
fn registered(hub: &Hub, machine: &fastctx_types::MachineName) -> bool {
    let store = hub.store();
    hub.account_records.owners.lock().registered(&store.book.directory, machine)
}

fn resolve(hub: &Hub, actor: &AccountName, address: &Address) -> Result<(Access, Timestamp), String> {
    let store = hub.store();
    let directory = &store.indexed();
    // Read as the index has it: the opener as it opened the conversation,
    // gone or not for a body's (§29, 2.6).
    let (conversation, opened) = hub.account_records.owners.lock().resolve(directory, actor, address)?;
    let actor_opened = directory.account(actor).ok_or("the record reader's account is no longer available")?.opened;
    Ok((Access { actor: actor.clone(), actor_opened, conversation }, opened))
}

/// Whether the member that asks is still the device it was, acting for the
/// account it names.
fn acts_for(hub: &Hub, from: &MachineName, key: &PublicKey, account: &AccountName) -> Result<(), String> {
    let store = hub.store();
    store.indexed().authorize(account, Action::ActFor(from)).map_err(|error| error.to_string())?;
    if store.indexed().member(from).is_none_or(|member| member.key != *key) {
        return Err("the record reader's device was replaced".into());
    }
    Ok(())
}

/// Look up an attachment route without returning the fork or its records.
pub(crate) fn inherited(
    hub: &Hub,
    from: &MachineName,
    key: &PublicKey,
    account: &AccountName,
    original: &Address,
) -> Result<Told, String> {
    let store = hub.store();
    let directory = store.indexed();
    directory.authorize(account, Action::ActFor(from)).map_err(|e| e.to_string())?;
    if directory.member(from).is_none_or(|m| m.key != *key) {
        return Err("the file reader's device was replaced".into());
    }
    let machine = hub.account_records.owners.lock().inherited(&directory, account, original)?;
    Ok(Told::InheritedAt { machine })
}

/// Answers a question about conversation records as it comes from a member:
/// what asks for work is submitted, under `named` when the question came
/// with a name; the rest is answered where it stands.
pub(crate) async fn asked(
    hub: &Arc<Hub>,
    from: MachineName,
    key: PublicKey,
    account: AccountName,
    request: Request,
    named: Option<fastctx_types::submission::Submission>,
) -> Result<Told, String> {
    match request {
        Request::Delete { resident } => submission::delete(hub, from, key, account, resident, named.as_ref()).await,
        Request::Record { conversation, request: request @ RecordRequest::Delete { .. } }
            if record_deletions::versioned(request.kind()) =>
        {
            record_deletions::owned(hub, from, key, account, conversation, request, named.as_ref()).await
        }
        request => ask(hub, from, key, account, request).await,
    }
}

pub(crate) async fn ask(
    hub: &Arc<Hub>,
    from: MachineName,
    key: PublicKey,
    account: AccountName,
    request: Request,
) -> Result<Told, String> {
    acts_for(hub, &from, &key, &account)?;
    let mut response = match request {
        Request::Register {
            resident,
            shared,
            previous,
            born_at,
            generation,
            assisted,
            born_under,
            colleague,
            file_parent,
        } => {
            let birth = registration::Birth { at: born_at, generation, assisted, under: born_under, colleague };
            let conversation =
                registration::register(hub, &from, &key, &account, resident, shared, previous, birth, file_parent)
                    .await?;
            Response::Conversation { conversation: Box::new(conversation) }
        }
        Request::PrepareDeletion { conversation } => {
            let (from, account) = (from.clone(), account.clone());
            hub.blocking(move |hub| crate::forget::prepare(&hub, &from, account, conversation)).await?;
            Response::DeletionPrepared
        }
        Request::Delete { resident } => {
            deletion::delete(hub, &from, &key, &account, &resident).await?;
            Response::Deleted
        }
        Request::Submitted { conversation, kind, key: record_key_name, submission } => {
            if !matches!(kind.as_str(), fastctx_types::plan::KIND | fastctx_types::history::RECORD_KIND) {
                return Err("only plans and history have document revisions".into());
            }
            if submission.len() != 64 || !submission.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("invalid replica submission identity".into());
            }
            let (access, opened) = resolve(hub, &account, &conversation)?;
            record_key(&access.conversation, &kind, &record_key_name)?;
            let slot = hub.account_records.account(&access.conversation.account, opened);
            let records = slot.records.lock().await;
            check(hub, &hub.store(), &from, &key, &access.conversation.account, opened, &access)?;
            let exists = records.entries.contains_key(&(kind.clone(), record_key_name.clone()));
            let (path, history) = (slot.path(&kind, &record_key_name), slot.history(&kind, &record_key_name));
            let record = crate::readers::blocking(move || {
                let current = if exists { Some(storage::read(&path)?) } else { None };
                account_records::history::submitted(current.as_ref(), &history, &submission)
            })
            .await
            .map_err(|error| error.to_string())??;
            check(hub, &hub.store(), &from, &key, &access.conversation.account, opened, &access)?;
            Response::Submitted { record }
        }
        Request::Authorize { conversation, reader } => {
            let (access, opened) = resolve(hub, &account, &conversation)?;
            let store = hub.store();
            let identity =
                (access.conversation.account.clone(), opened, access.conversation.address.resident.to_string());
            let allowed =
                hub.account_records.owners.lock().reads(&store.indexed(), &reader, &identity, &access.conversation);
            Response::Authorization { allowed }
        }
        Request::PlanHead { resident, conversation } => {
            plans::head(hub, &from, &key, &account, &resident, conversation.as_ref()).await?
        }
        Request::Sentinels => Response::Sentinels { registrations: Vec::new() },
        Request::Replicas => Response::Replicas { catalog: replicas::catalog(hub, &from, &key, &account).await? },
        Request::List => {
            let listed = listing(hub, &account).await?;
            let conversations = listed.into_iter().map(|(c, _)| c).collect();
            Response::Conversations { conversations }
        }
        Request::Resolve { conversation } => match resolve(hub, &account, &conversation) {
            Ok((access, _)) => Response::Conversation { conversation: Box::new(access.conversation) },
            // A machine from before the records registered none: its
            // conversations' records are their account's, as before them.
            Err(_) if !registered(hub, &conversation.machine) => Response::Unregistered,
            Err(error) => return Err(error),
        },
        Request::Record { conversation, request } => {
            let (access, opened) = resolve(hub, &account, &conversation)?;
            match &request {
                RecordRequest::List { kind }
                    if kind == fastctx_types::history::RECORD_KIND
                        || matches!(kind.as_str(), "goal_text" | "goal_history" | "goal_writes") => {}
                RecordRequest::ReadOnce { kind, key }
                | RecordRequest::Read { kind, key }
                | RecordRequest::Write { kind, key, .. }
                | RecordRequest::Delete { kind, key, .. } => record_key(&access.conversation, kind, key)?,
                _ => return Err("this kind of record cannot be listed through a conversation".into()),
            }
            let owner = access.conversation.account.clone();
            match account_records::ask_as(hub, from, key, owner, opened, request, Some(access)).await? {
                Told::AccountRecords { response } => Response::Record { response },
                _ => return Err("the conversation record request received an unexpected reply".into()),
            }
        }
        Request::Catalog { conversation } => {
            let (access, opened) = resolve(hub, &account, &conversation)?;
            let slot = hub.account_records.account(&access.conversation.account, opened);
            let records = slot.records.lock().await;
            check(hub, &hub.store(), &from, &key, &access.conversation.account, opened, &access)?;
            let mut catalog = fastctx_types::history::Catalog::default();
            for entry in records.history(access.conversation.address.resident.as_str()) {
                match &entry.history {
                    Some(revision) => catalog.documents.push(revision.clone()),
                    None if entry.metadata.deleted => {
                        if let Some((_, name)) = entry.metadata.key.split_once('/') {
                            catalog.deleted.insert(name.to_owned(), entry.metadata.version);
                        }
                    }
                    None => {}
                }
            }
            catalog.sort();
            Response::Catalog { catalog }
        }
        Request::Revision { conversation, kind, key: record_key_name, version } => {
            if !matches!(kind.as_str(), fastctx_types::plan::KIND | fastctx_types::history::RECORD_KIND) {
                return Err("only plans and history have document revisions".into());
            }
            let (access, opened) = resolve(hub, &account, &conversation)?;
            record_key(&access.conversation, &kind, &record_key_name)?;
            let slot = hub.account_records.account(&access.conversation.account, opened);
            let records = slot.records.lock().await;
            check(hub, &hub.store(), &from, &key, &access.conversation.account, opened, &access)?;
            let entry = records.entries.get(&(kind.clone(), record_key_name.clone()));
            // A history document deleted for good has no version to read, even
            // while what was archived of it is still being let go.
            if kind == fastctx_types::history::RECORD_KIND && entry.is_none_or(|entry| entry.metadata.deleted) {
                return Err("the history document or revision does not exist".into());
            }
            let current = entry.is_some_and(|entry| entry.metadata.version == version);
            let path = if current {
                slot.path(&kind, &record_key_name)
            } else {
                slot.history(&kind, &record_key_name).join(format!("{version}.json"))
            };
            // Only the current file can be replaced while it is being read.
            let _current = if current {
                Some(records)
            } else {
                drop(records);
                None
            };
            let record =
                crate::readers::blocking(move || storage::read(&path)).await.map_err(|error| error.to_string())??;
            check(hub, &hub.store(), &from, &key, &access.conversation.account, opened, &access)?;
            Response::Revision { record }
        }
        Request::Versions { conversation, kind, key: record_key_name } => {
            if !matches!(kind.as_str(), fastctx_types::plan::KIND | fastctx_types::history::RECORD_KIND) {
                return Err("only plans and history have document revisions".into());
            }
            let (access, opened) = resolve(hub, &account, &conversation)?;
            record_key(&access.conversation, &kind, &record_key_name)?;
            Response::Versions {
                versions: revisions(hub, &from, &key, &access, opened, &kind, &record_key_name).await?,
            }
        }
    };
    projection::redact(hub, &account, &mut response)?;
    Ok(Told::OwnedRecords { response })
}

/// A body can outlive its owner. Resolve frozen memberships on a storage
/// worker after releasing the ownership index.
async fn listing(hub: &Arc<Hub>, account: &AccountName) -> Result<Vec<(Conversation, Timestamp)>, String> {
    let (hub, account) = (hub.clone(), account.clone());
    crate::readers::blocking(move || {
        let store = hub.store();
        let directory = store.indexed();
        let candidates = hub.account_records.owners.lock().listing(&directory, &account);
        candidates.visible(&directory, &account)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[allow(clippy::too_many_arguments)]
async fn revisions(
    hub: &Arc<Hub>,
    from: &MachineName,
    key: &PublicKey,
    access: &Access,
    opened: Timestamp,
    kind: &str,
    name: &str,
) -> Result<Vec<fastctx_types::owned_records::Version>, String> {
    let slot = hub.account_records.account(&access.conversation.account, opened);
    let current = {
        let records = slot.records.lock().await;
        check(hub, &hub.store(), from, key, &access.conversation.account, opened, access)?;
        records.entries.get(&(kind.to_owned(), name.to_owned())).map(|entry| fastctx_types::owned_records::Version {
            metadata: entry.metadata.clone(),
            history: entry.history.clone(),
        })
    };
    let history = slot.history(kind, name);
    let mut records = crate::readers::blocking(move || account_records::revisions::list(&history))
        .await
        .map_err(|error| error.to_string())??;
    // A concurrent writer may have archived revisions beyond the captured end.
    if let Some(current) = current {
        records.retain(|record| record.metadata.version <= current.metadata.version);
        records.push(current);
    }
    records.sort_by_key(|record| record.metadata.version);
    records.dedup_by_key(|record| record.metadata.version);
    check(hub, &hub.store(), from, key, &access.conversation.account, opened, access)?;
    Ok(records)
}

/// Selects recipients before the hint enters their outgoing queues.
pub(crate) fn hint<L: fastctx_net::authorization::Lookup + ?Sized>(
    hub: &Hub,
    directory: &L,
    from: &MachineName,
    key: &PublicKey,
    account: &AccountName,
    metadata: &fastctx_types::account_records::Metadata,
) -> bool {
    let Some(member) = directory.find_member(from).filter(|member| member.key == *key) else { return false };
    if fastctx_net::authorization::authorize(directory, account, Action::ActFor(from)).is_ok() {
        return true;
    }
    if !crate::record_subscriptions::replica_reader(hub, from, key) {
        return false;
    }
    let Some(owner) = directory.find_account(account) else { return false };
    let owners = hub.account_records.owners.lock();
    let Some(conversation) = owners.of_record(account, owner.opened, &metadata.kind, &metadata.key) else {
        return false;
    };
    member.logins.iter().any(|actor| allows(directory, actor, conversation))
}

/// Legacy account-only plan requests cannot silently create a second co-owned plan.
pub(crate) fn legacy_plan(
    hub: &Hub,
    directory: &fastctx_net::directory_index::Indexed<'_>,
    account: &AccountName,
    resident: &str,
) -> Result<(), String> {
    let opened = directory.account(account).ok_or("the account is unavailable")?.opened;
    let owners = hub.account_records.owners.lock();
    if owners.of_record(account, opened, fastctx_types::plan::KIND, resident).is_some() {
        return Ok(());
    }
    if owners.named(directory, account, resident).next().is_some() {
        return Err("update this client to access a shared conversation's plan".into());
    }
    Ok(())
}

/// A birth, move or deletion invalidates catalogs without disclosing the removed identity.
pub(crate) fn notify(hub: &Hub, conversation: &Conversation) {
    invalidate_catalogs(hub, conversation, false);
}

/// An account-record hint was queued with the creation under the same
/// storage gate. Moves and deletions still need the anonymous invalidation,
/// including for readers who can no longer be told the record's name.
pub(crate) fn invalidate_catalogs(hub: &Hub, conversation: &Conversation, birth: bool) {
    let recipients: Vec<_> = {
        let store = hub.store();
        let directory = store.indexed();
        directory
            .record_readers(std::slice::from_ref(&conversation.account), born_on(&directory, conversation))
            .into_iter()
            .map(|at| directory.all.members[at].name.clone())
            .collect()
    };
    for machine in recipients {
        let supported = hub
            .sessions()
            .get(&machine)
            .is_some_and(|session| session.replicated_records && (!birth || !session.replica_births));
        if supported {
            hub.tell(&machine, fastctx_net::wire::Down::ReplicasChanged);
        }
    }
}
