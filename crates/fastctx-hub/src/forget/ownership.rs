//! A deletion retains its asset ownership and former addresses before the source is erased.
use super::*;
use fastctx_types::owned_records::Conversation;

pub(super) fn resolve(hub: &Hub, actor: &AccountName, address: &Address) -> Option<Conversation> {
    let store = hub.store();
    let directory = &store.book.directory;
    if let Ok((conversation, _)) = hub.account_records.owners.lock().resolve(&store.indexed(), actor, address) {
        return Some(conversation);
    }
    store
        .book
        .forgetting
        .pending
        .iter()
        .filter_map(|pending| pending.ownership.as_ref())
        .find(|conversation| {
            conversation.address.resident == address.resident
                && (directory.same(&conversation.address.machine, &address.machine)
                    || conversation.previous.iter().any(|machine| directory.same(machine, &address.machine)))
                && crate::owned_records::allows(directory, actor, conversation)
        })
        .cloned()
}

/// A parent may remember a child at a host already removed from
/// the network. Resolve only that account's conversation. The former
/// machine is not its new host, nor can it speak for that host.
pub(super) fn destination(
    hub: &Hub,
    asker: &MachineName,
    actor: &AccountName,
    requested: &Address,
) -> Result<(Address, Option<Conversation>), String> {
    let ownership = resolve(hub, actor, requested);
    let store = hub.store();
    let directory = &store.book.directory;
    let home = ownership.as_ref().map_or(&requested.machine, |owner| &owner.address.machine);
    if !(directory.logged_in(asker, actor) || directory.same(asker, home) && directory.may_act_for(actor, asker)) {
        return Err(format!("{asker} is not logged in to the account {actor}"));
    }
    let member = directory
        .member(home)
        .filter(|member| member.is_machine())
        .ok_or_else(|| format!("there is no machine named {home} on the hub"))?;
    if let Some(arrival) = ownership.as_ref().and_then(|owner| owner.arrival.as_ref())
        && arrival.device != fastctx_net::storage::id(member)
    {
        return Err("the conversation is not held by this device".into());
    }
    Ok((Address { machine: member.name.clone(), resident: requested.resident.clone() }, ownership))
}

pub(super) fn targets(
    store: &crate::store::Snapshot,
    forgetting: &Forgetting,
    ownership: Option<&Conversation>,
) -> BTreeSet<MachineName> {
    let directory = &store.book.directory;
    let conversation = &forgetting.conversation;
    let mut targets: BTreeSet<_> = directory
        .members
        .iter()
        .filter(|member| {
            member.logins.iter().any(|account| match ownership {
                Some(ownership) => crate::owned_records::allows(directory, account, ownership),
                None => account == &forgetting.account,
            })
        })
        .map(|member| member.name.clone())
        .collect();
    for (machine, worked) in store.worked.for_resident(conversation) {
        if worked.resident == conversation.resident
            && (directory.same(&worked.machine, &conversation.machine)
                || ownership.is_some_and(|ownership| {
                    ownership.previous.iter().any(|previous| directory.same(previous, &worked.machine))
                }))
            && let Some(member) = directory.member(&machine)
        {
            targets.insert(member.name.clone());
        }
    }
    targets.retain(|member| !directory.same(member, &conversation.machine));
    targets
}
