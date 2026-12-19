//! Reader-visible provenance includes conversations they own even on an assisting host.

use fastctx_types::{AccountName, history::HistoryRevision, project::Writer};

pub(crate) fn revision(
    hub: &crate::Hub,
    directory: &fastctx_net::directory_index::Indexed<'_>,
    actor: &AccountName,
    revision: &mut HistoryRevision,
) {
    let usable = |machine: &fastctx_types::MachineName| {
        directory.authorize(actor, fastctx_net::authorization::Action::Work(machine)).is_ok()
    };
    let stamp = &mut revision.author.stamp;
    if stamp.on.as_ref().is_some_and(|on| !usable(on)) {
        stamp.on = None;
    }
    let own_conversation = matches!(&stamp.by, Writer::Resident { address }
        if !usable(&address.machine) && hub.account_records.owners.lock().resolve(directory, actor, address).is_ok());
    if !own_conversation {
        stamp.by.for_reader(&usable);
    }
}
