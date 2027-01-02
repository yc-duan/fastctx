//! A fork born after a transfer can be the last reader of an old file.
//! Derive the possible locations from the registered parent on this device,
//! not from a list of former locations supplied by the requesting party.
use crate::{Hub, store::Snapshot};
use fastctx_types::{
    AccountName, Address, MachineName, ResidentId,
    owned_records::{Arrival, KIND},
};
use std::collections::BTreeSet;

pub(crate) fn from_parent(
    hub: &Hub,
    store: &Snapshot,
    account: &AccountName,
    opened: jiff::Timestamp,
    from: &MachineName,
    child: &ResidentId,
    parent: &ResidentId,
) -> Result<Box<Arrival>, String> {
    let directory = &store.book.directory;
    let member = directory.member(from).ok_or("the receiving device has left")?;
    if child == parent
        || parent.agent() != child.agent()
        || directory.account(account).is_none_or(|a| a.opened != opened)
    {
        return Err("invalid parent for inherited attachments".into());
    }
    let owners = hub.account_records.owners.lock();
    let record =
        owners.of_record(account, opened, KIND, parent.as_str()).ok_or("missing parent of the inherited files")?;
    let arrival = record.arrival.as_deref().ok_or("the parent has no handoff")?;
    if !directory.same(&record.address.machine, from) || arrival.device != fastctx_net::storage::id(member) {
        return Err("only the parent's receiving device can register its retained files".into());
    }
    let mut inherited: BTreeSet<_> = arrival.inherited.iter().cloned().collect();
    inherited.extend(record.previous.iter().map(|name| Address { machine: name.clone(), resident: parent.clone() }));
    if inherited.is_empty() || inherited.len() > 192 {
        return Err("the parent's attachment routing history is empty or too long".into());
    }
    Ok(Box::new(Arrival {
        device: arrival.device.clone(),
        operation: arrival.operation.clone(),
        file_parent: Some(parent.clone()),
        inherited: inherited.into_iter().collect(),
    }))
}
