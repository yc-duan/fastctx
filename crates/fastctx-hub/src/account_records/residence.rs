//! A device may move the exact address it currently serves. Moving that
//! address is not permission to log in as the opener or read their records.
//! Only the hub constructs the new body. The normal account writer checks
//! the old body again at the publication boundary.
use super::{AccountName, Authority, Hub, MachineName, PublicKey, Record, Request, Response, Timestamp, Told};
use crate::{origin::Origin, owned_records, store::Snapshot};
use fastctx_net::{
    login_transfer::{Residence, Ticket},
    sign::Signed,
};
use fastctx_types::owned_records::{Conversation, KIND};
use std::sync::Arc;

pub(crate) struct Permit {
    pub(crate) ticket: Ticket,
    pub(crate) room: Residence,
    original: Conversation,
    device: String,
}

impl Permit {
    pub(crate) fn verified(hub: &Hub, origin: &Origin, offer: &Signed, appointment: &Signed) -> Result<Self, String> {
        let store = hub.store();
        let directory = &store.book.directory;
        origin.check(directory)?;
        let ticket = Ticket::verified(offer, &store.hub.id, directory)?;
        if ticket.target.key != origin.key || ticket.target.name != origin.name || appointment.data.0.len() > 8192 {
            return Err("not the receiving device".into());
        }
        let room = ticket.residence(appointment)?;
        if directory.account(&room.account).is_none_or(|a| a.opened != room.opened) {
            return Err("the conversation opener has changed".into());
        }
        let original = hub
            .account_records
            .owners
            .lock()
            .of_record(&room.account, room.opened, KIND, room.resident.as_str())
            .cloned()
            .ok_or("the original conversation is not registered")?;
        let device = fastctx_net::storage::id(directory.member(&origin.name).ok_or("unknown receiver")?);
        let permit = Self { ticket, room, original, device };
        permit.authorize(&store)?;
        Ok(permit)
    }

    fn authorize(&self, store: &Snapshot) -> Result<(), String> {
        let Self { ticket, room, original: old, .. } = self;
        let directory = &store.book.directory;
        ticket.check(&store.hub.id, directory)?;
        if old.account != room.account
            || old.address.resident != room.resident
            || (room.account != ticket.owner && old.shared_on.is_some())
            || old.birth.generation.is_some_and(|v| v != room.opened)
            || directory.account(&room.account).is_none_or(|v| v.opened != room.opened)
            || old.birth.born_under.as_ref().is_some_and(|g| Some(g) != room.grant.as_ref())
            || crate::purges::deleting(&store.book.purges, &room.account, room.opened, room.resident.as_str())
        {
            return Err("the conversation is no longer transferable".into());
        }
        let source = &ticket.source.name;
        let target = &ticket.target.name;
        for file in &room.inherited {
            if !directory.same(&file.machine, source)
                && !old.previous.iter().any(|n| directory.same(n, &file.machine))
                && !old.inherited().contains(file)
            {
                return Err("a retained attachment is not from a prior address of this login".into());
            }
        }
        if directory.same(&old.address.machine, target) {
            if old
                .arrival
                .as_ref()
                .is_some_and(|arrival| arrival.device != self.device || arrival.operation != ticket.operation)
            {
                return Err("the registered room was installed by a different handoff".into());
            }
            if !old.previous.iter().any(|n| directory.same(n, source)) {
                return Err("a different resident is already here".into());
            }
        } else if !directory.same(&old.address.machine, source)
            || old.previous.iter().any(|n| directory.same(n, target))
        {
            return Err("that device no longer hosts this conversation".into());
        }
        if directory.same(&old.address.machine, source)
            && let Some(arrival) = &old.arrival
            && directory.member(source).is_none_or(|m| fastctx_net::storage::id(m) != arrival.device)
        {
            return Err("the source is no longer the device that received this conversation".into());
        }
        // A historical name cannot transfer a room of the machine that
        // once had it. The canonical birth identity includes the device key.
        let birth = old.previous.first().unwrap_or(&old.address.machine);
        if directory.same(birth, source) {
            let key =
                owned_records::conversation_identity(&ticket.hub, &ticket.source.key, &room.resident, room.born_at);
            match old.identity.as_deref() {
                Some(actual) if actual == &key => {}
                Some(_) => return Err("the birth identity of the conversation does not match".into()),
                // A private conversation can be registered before its birth
                // time is known. Only the very device sealed on that first
                // registration can supply the missing birth by signed release.
                None if room.account == ticket.owner
                    && old.previous.is_empty()
                    && old.arrival.is_none()
                    && old.shared_on.as_ref().is_some_and(|at| directory.same(at, source))
                    && owned_records::born_there(directory, source, old.born_seal.as_deref()) => {}
                None => return Err("the original host has not registered its birth identity".into()),
            }
        }
        Ok(())
    }

    fn next(&self) -> Conversation {
        let mut next = self.original.clone();
        if next.identity.is_none() && next.previous.is_empty() && next.address.machine == self.ticket.source.name {
            next.identity = Some(Box::new(owned_records::conversation_identity(
                &self.ticket.hub,
                &self.ticket.source.key,
                &self.room.resident,
                self.room.born_at,
            )));
        }
        if next.address.machine != self.ticket.target.name && !next.previous.contains(&next.address.machine) {
            next.previous.push(next.address.machine.clone());
        }
        next.arrival = Some(Box::new(fastctx_types::owned_records::Arrival {
            device: self.device.clone(),
            operation: self.ticket.operation.clone(),
            inherited: self.room.inherited.clone(),
            file_parent: None,
        }));
        next.address.machine = self.ticket.target.name.clone();
        next
    }

    pub(super) fn check_request(
        &self,
        store: &Snapshot,
        from: &MachineName,
        key: &PublicKey,
        owner: &AccountName,
        opened: Timestamp,
        request: &Request,
    ) -> Result<(), String> {
        self.authorize(store)?;
        if *from == self.ticket.target.name
            && *key == self.ticket.target.key
            && owner == &self.room.account
            && opened == self.room.opened
            && matches!(request,Request::Write{kind,key,expected:Some(_),..}
                if kind==KIND && key==self.room.resident.as_str())
        {
            return Ok(());
        }
        Err("a residence permit is only for updating its own address".into())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_publication(
        &self,
        store: &Snapshot,
        from: &MachineName,
        key: &PublicKey,
        owner: &AccountName,
        opened: Timestamp,
        record: &Record,
        previous: Option<&Record>,
    ) -> Result<(), String> {
        self.authorize(store)?;
        let Some(old) = previous else {
            return Err("the former address is missing".into());
        };
        if *from != self.ticket.target.name
            || *key != self.ticket.target.key
            || owner != &self.room.account
            || opened != self.room.opened
            || record.metadata.deleted
            || record.metadata.kind != KIND
            || record.metadata.key != self.room.resident.as_str()
            || old.metadata.deleted
            || serde_json::from_value::<Conversation>(old.body.clone()).as_ref().ok() != Some(&self.original)
            || serde_json::from_value::<Conversation>(record.body.clone()).as_ref().ok() != Some(&self.next())
        {
            return Err("the current registered conversation is not the one being moved".into());
        }
        Ok(())
    }

    pub(crate) async fn publish(self, hub: &Arc<Hub>) -> Result<(), String> {
        let room = &self.room;
        let from = self.ticket.target.name.clone();
        if self.original == self.next() {
            return Ok(());
        }
        let updated = self.next();
        let account = room.account.clone();
        let opened = room.opened;
        let key = room.resident.to_string();
        let slot = hub.account_records.account(&account, opened);
        let expected = slot
            .records
            .lock()
            .await
            .entries
            .get(&(KIND.into(), key.clone()))
            .filter(|e| !e.metadata.deleted)
            .ok_or("the conversation is no longer registered")?
            .metadata
            .version;
        let body = serde_json::to_value(&updated).map_err(|e| e.to_string())?;
        let request = Request::Write { kind: KIND.into(), key, expected: Some(expected), body };
        let result = super::asked_of(
            hub,
            from,
            self.ticket.target.key,
            account,
            opened,
            request,
            None,
            Authority::Moving(Box::new(self)),
        )
        .await?;
        if !matches!(result, Told::AccountRecords { response: Response::Written { .. } }) {
            return Err("the conversation registration was updated concurrently; try again".into());
        }
        owned_records::invalidate_catalogs(hub, &updated, false);
        Ok(())
    }
}
