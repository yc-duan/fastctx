//! Operations on the file directory are serialized with all writes to the
//! account. Conversation hosts may release only their own registered use.

use super::storage::{self, Account, Slot};
use super::{AccountName, Hub, MachineName, Record, Request, Timestamp, Value};
use fastctx_types::NoticeId;
use fastctx_types::storage::{Entry, FILE_KIND, File, Original, Page, Use};

pub(super) struct Access<'a> {
    pub hub: &'a Hub,
    pub account: &'a AccountName,
    pub opened: Timestamp,
    pub from: &'a MachineName,
    pub slot: &'a Slot,
}

const DENIED: &str = "the file directory belongs to the signed-in account";

pub(super) struct Release {
    conversation: MachineName,
    computer: String,
}

impl Release {
    pub(super) fn check(
        &self,
        directory: &fastctx_net::directory::Directory,
        account: &AccountName,
        from: &MachineName,
    ) -> Result<(), String> {
        let at_home = directory.same(from, &self.conversation);
        let at_storage = fastctx_net::storage::computer(directory, account, &self.computer)
            .is_some_and(|m| directory.same(from, &m.name));
        if !at_home && !at_storage {
            return Err("only the conversation or its account's storage computer may release a reference".into());
        }
        Ok(())
    }
}

impl Access<'_> {
    /// File uses retain their original receipt. They follow a transferred
    /// conversation only through that opener's authoritative record and
    /// only to the exact device the handoff named.
    fn host(&self, directory: &fastctx_net::directory::Directory, address: &fastctx_types::Address) -> MachineName {
        let owners = self.hub.account_records.owners.lock();
        if let Some(room) =
            owners.of_record(self.account, self.opened, fastctx_types::owned_records::KIND, address.resident.as_str())
            && room.previous.iter().any(|old| directory.same(old, &address.machine))
            && let Some(arrival) = &room.arrival
            && directory.member(&room.address.machine).is_some_and(|m| fastctx_net::storage::id(m) == arrival.device)
        {
            return room.address.machine.clone();
        }
        address.machine.clone()
    }

    pub fn signed_in(&self) -> Result<(), String> {
        if !self.hub.store().book.directory.logged_in(self.from, self.account) {
            return Err(DENIED.into());
        }
        Ok(())
    }

    fn decode(&self, key: &str, body: &Value) -> Result<File, String> {
        let file: File = serde_json::from_value(body.clone()).map_err(|error| error.to_string())?;
        let owner = &file.original.account;
        if owner.hub != self.hub.store().hub.id
            || &owner.account != self.account
            || file.original.opened != self.opened.as_millisecond()
            || file.original.id.as_str() != key
        {
            return Err(DENIED.into());
        }
        file.check(&file.original)?;
        Ok(file)
    }

    pub fn read(&self, record: &Record) -> Result<(), String> {
        if record.metadata.deleted || self.signed_in().is_ok() {
            return Ok(());
        }
        let file = self.decode(&record.metadata.key, &record.body)?;
        let store = self.hub.store();
        if !file
            .uses
            .iter()
            .any(|u| store.book.directory.same(&self.host(&store.book.directory, &u.conversation), self.from))
        {
            return Err(DENIED.into());
        }
        Ok(())
    }

    pub fn page(&self, records: &Account, after: Option<NoticeId>) -> Result<Page, String> {
        self.signed_in()?;
        let mut entries = Vec::new();
        let mut bytes = 0;
        let mut next = None;
        let start = after.map_or_else(String::new, |id| id.to_string());
        let mut last = None;
        for ((_, key), entry) in records
            .entries
            .range((FILE_KIND.to_owned(), start.clone())..)
            .take_while(|((kind, _), _)| kind == FILE_KIND)
        {
            if *key == start {
                continue;
            }
            if entries.len() == 100 || bytes >= 512 * 1024 {
                next = last;
                break;
            }
            if entry.metadata.deleted {
                continue;
            }
            let record = storage::read(&self.slot.path(FILE_KIND, key))?;
            let file = self.decode(key, &record.body)?;
            bytes += entry.size;
            last = Some(file.original.id.clone());
            entries.push(Entry { version: record.metadata.version, file });
        }
        self.signed_in()?;
        Ok(Page { entries, after: next })
    }

    pub fn writing(
        &self,
        store: &crate::store::Snapshot,
        records: &Account,
        key: &str,
        body: &Value,
        deleting: bool,
        before: Option<&Record>,
    ) -> Result<(), String> {
        if !store.book.directory.logged_in(self.from, self.account) {
            return Err(DENIED.into());
        }
        if before.is_some_and(|record| record.metadata.deleted) {
            return Err("that original was deleted".into());
        }
        if deleting {
            if before.is_some() {
                return Ok(());
            }
            // A receiver may retire an uncommitted upload. The account lock
            // and expected absence serialize this tombstone with registration.
            let receiver = store
                .book
                .directory
                .member(self.from)
                .is_some_and(|m| m.is_machine() && fastctx_net::storage::owned(m, self.account));
            if receiver
                && key
                    .strip_prefix("file-")
                    .is_some_and(|id| id.len() == 20 && id.bytes().all(|c| c.is_ascii_hexdigit()))
            {
                return Ok(());
            }
            return Err("the file is not registered".into());
        }
        let file = self.decode(key, body)?;
        let previous = before.map(|record| self.decode(key, &record.body)).transpose()?;
        let mut added: std::collections::BTreeMap<_, _> =
            file.uses.iter().map(|entry| (&entry.attachment, entry)).collect();
        if let Some(old) = &previous
            && (old.file != file.file
                || old.first != file.first
                || old.created != file.created
                || old.received != file.received
                || old.uses.iter().any(|entry| added.remove(&entry.attachment) != Some(entry)))
        {
            return Err("an existing file or its references cannot be replaced".into());
        }
        let directory = &store.book.directory;
        let registering = previous.as_ref().is_none_or(|old| old.uses != file.uses || old.computer != file.computer);
        if registering {
            let machine = fastctx_net::storage::computer(directory, self.account, &file.computer)
                .ok_or("the selected computer does not belong to this account")?;
            if !directory.same(&machine.name, self.from) || !directory.same(&file.name, self.from) {
                return Err("only the receiving computer can register an original".into());
            }
            // A release may arrive before the upload registers. Compare new
            // uses under the same account gate as the deletion tombstone.
            // An inherited use can still belong to a surviving fork.
            for reference in added.values() {
                let address = &reference.conversation;
                if records
                    .entries
                    .get(&(fastctx_types::owned_records::KIND.into(), address.resident.to_string()))
                    .is_some_and(|entry| entry.metadata.deleted)
                    || crate::forget::deleting(store, address)
                {
                    return Err("this conversation was deleted".into());
                }
            }
        }
        Ok(())
    }

    /// Build the ordinary versioned write under the account gate. A duplicate
    /// release is harmless even when the original has since moved or gone.
    pub(super) fn release(
        &self,
        records: &Account,
        original: Original,
        reference: Use,
    ) -> Result<Option<(Request, Release)>, String> {
        let key = original.id.to_string();
        let kind = FILE_KIND.to_string();
        if records.entries.get(&(kind.clone(), key.clone())).is_none_or(|entry| entry.metadata.deleted) {
            return Ok(None);
        }
        let record = storage::read(&self.slot.path(&kind, &key))?;
        let mut file = self.decode(&key, &record.body)?;
        file.check(&original)?;
        let conversation = self.host(&self.hub.store().book.directory, &reference.conversation);
        let release = Release { conversation, computer: file.computer.clone() };
        release.check(&self.hub.store().book.directory, self.account, self.from)?;
        let Some(at) = file.uses.iter().position(|u| u == &reference) else { return Ok(None) };
        file.uses.remove(at);
        let expected = Some(record.metadata.version);
        let request = if file.uses.is_empty() && !file.kept {
            Request::Delete { kind, key, expected }
        } else {
            let body = serde_json::to_value(file).map_err(|e| e.to_string())?;
            Request::Write { kind, key, expected, body }
        };
        Ok(Some((request, release)))
    }
}
