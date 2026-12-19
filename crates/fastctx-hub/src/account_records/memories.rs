//! Validate the assignment and its revision under the account writer.
//! Revocation still applies to requests that waited for another operation.

use super::{AccountName, Hub, MachineName, Record, Value, storage};
use crate::assets::mirror::topics;
use fastctx_net::{directory::Directory, memories};
use fastctx_types::memories::{Manual, Project};
use fastctx_types::{
    access::TownId,
    memories::{Book, Change, KIND, PERSONAL, Progress, SETTINGS, STATUS, Settings, Status, progress_key},
};
use std::collections::BTreeSet;

pub(super) fn reader(directory: &Directory, account: &AccountName, from: &MachineName) -> Result<(), String> {
    if !memories::private(directory, account, from) {
        return Err("use a private device signed in to this account to manage memories".into());
    }
    Ok(())
}

pub(super) fn visible(directory: &Directory, account: &AccountName, key: &str) -> bool {
    let key = fastctx_types::memories::dialogue::scope(key).unwrap_or(key);
    progress_key(key)
        || matches!(key, SETTINGS | STATUS | PERSONAL)
        || TownId::try_from(key.to_owned()).is_ok_and(|id| directory.in_project(account, &id))
}

fn scrub(records: &storage::Account, book: &mut Book) {
    let deleted = |id: &fastctx_types::ResidentId| {
        records
            .entries
            .get(&(fastctx_types::owned_records::KIND.into(), id.to_string()))
            .is_some_and(|entry| entry.metadata.deleted)
    };
    let now = jiff::Timestamp::now();
    book.entries.retain(|entry| entry.current(now) && !entry.from_deleted(deleted));
}

pub(super) fn read(
    records: &storage::Account,
    record: &mut Record,
    directory: &Directory,
    account: &AccountName,
) -> Result<(), String> {
    if !record.metadata.deleted && record.metadata.key == STATUS {
        let mut status: Status = serde_json::from_value(record.body.take()).map_err(|e| e.to_string())?;
        let readable = |source: &fastctx_types::memories::WorkSource| {
            source.project.as_ref().is_none_or(|id| directory.in_project(account, id))
        };
        status.active = status.active.filter(readable);
        status.active_agents.retain(readable);
        if status.active.is_none() {
            status.work = None;
        }
        status.recent.retain(|row| readable(&row.source));
        record.body = serde_json::to_value(status).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if !record.metadata.deleted
        && !progress_key(&record.metadata.key)
        && fastctx_types::memories::dialogue::scope(&record.metadata.key).is_none()
        && !matches!(record.metadata.key.as_str(), SETTINGS | STATUS)
    {
        let mut book: Book = serde_json::from_value(record.body.take()).map_err(|e| e.to_string())?;
        scrub(records, &mut book);
        // Earlier local builds kept prose inline. Present the same
        // directory to readers on both sides of the first edit.
        record.body = serde_json::to_value(book.directory()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(super) struct Access<'a> {
    pub hub: &'a Hub,
    pub from: &'a MachineName,
    pub account: &'a AccountName,
    pub opened: jiff::Timestamp,
    pub slot: &'a storage::Slot,
    pub records: &'a storage::Account,
}

impl Access<'_> {
    pub fn page(&self, key: &str, version: u64, ids: &[u64], known: &[String]) -> Result<Record, String> {
        let store = self.hub.store();
        reader(&store.book.directory, self.account, self.from)?;
        if !visible(&store.book.directory, self.account, key) {
            return Err("the memory project is no longer accessible".into());
        }
        let mut record = storage::read(&self.slot.path(KIND, key))?;
        if record.metadata.deleted
            || record.metadata.version != version
            || record.metadata.key != key
            || record.metadata.kind != KIND
        {
            return Err("the memory directory changed; read it again".into());
        }
        let mut directory: Book = serde_json::from_value(record.body.take()).map_err(|e| e.to_string())?;
        scrub(self.records, &mut directory);
        let mut answer = Vec::new();
        let mut bytes = 0;
        for &id in ids {
            let row = directory.find(id).ok_or("this topic is no longer available")?;
            if !answer.is_empty() && bytes + row.resident_bytes() > fastctx_types::memories::EDIT_BYTES {
                break;
            }
            if let Some(body) = &row.reference
                && known.get(answer.len()) == Some(&body.digest)
            {
                bytes += body.bytes;
                answer.push(row.clone());
                continue;
            }
            let entry = topics::fetch(&self.hub.assets, self.account, self.opened, &record, row)?;
            bytes += fastctx_types::json_size(&entry).map_err(|e| e.to_string())?;
            answer.push(entry);
        }
        record.body = serde_json::to_value(answer).map_err(|e| e.to_string())?;
        Ok(record)
    }

    /// Returning existing metadata acknowledges a retry without rewriting
    /// the directory or invalidating ongoing work in another session.
    pub fn writing(
        &self,
        key: &str,
        body: &mut Value,
        topics: &mut topics::Edits,
    ) -> Result<Option<fastctx_types::account_records::Metadata>, String> {
        let Self { hub, from, account, slot, records, opened } = *self;
        let store = hub.store();
        let directory = &store.book.directory;
        reader(directory, account, from)?;
        if !visible(directory, account, key) {
            return Err("the memory project is no longer accessible".into());
        }
        let active = || -> Result<(u64, Settings), String> {
            let entry = records
                .entries
                .get(&(KIND.into(), SETTINGS.into()))
                .filter(|entry| !entry.metadata.deleted)
                .ok_or("automatic memory is not configured")?;
            let record = storage::read(&slot.path(KIND, SETTINGS))?;
            let settings: Settings = serde_json::from_value(record.body).map_err(|e| e.to_string())?;
            Ok((entry.metadata.version, settings))
        };
        if key == SETTINGS {
            self.settings(body)?;
            return Ok(None);
        }
        let authorize = |version: u64| -> Result<(), String> {
            let (generation, settings) = active()?;
            if !settings.on
                || generation != version
                || memories::runner(directory, account, &settings.runner.device)
                    .is_none_or(|computer| computer.name != *from)
            {
                return Err("the automatic memory assignment changed".into());
            }
            Ok(())
        };
        if key == STATUS {
            let status: Status = serde_json::from_value(body.clone()).map_err(|e| e.to_string())?;
            authorize(status.settings)?;
            use fastctx_types::memories::Activity;
            if status.active_agents.len() > Activity::KEPT
                || status.recent.len() > Activity::KEPT
                || status.recent.iter().any(|v| v.topics.len() > Activity::LINKS)
            {
                return Err("too many memory activity entries".into());
            }
            return Ok(None);
        }
        let previous = || -> Result<Option<Value>, String> {
            if records.entries.get(&(KIND.into(), key.into())).is_none_or(|e| e.metadata.deleted) {
                return Ok(None);
            }
            Ok(Some(storage::read(&slot.path(KIND, key))?.body))
        };
        if fastctx_types::memories::dialogue::scope(key).is_some() {
            use fastctx_types::memories::dialogue::{Dialogue, Update};
            let update: Update = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
            match &update {
                Update::Send { settings, .. } => {
                    let (version, assignment) = active()?;
                    if !assignment.on || version != *settings {
                        return Err("the automatic memory assignment changed".into());
                    }
                    let status: Status = serde_json::from_value(storage::read(&slot.path(KIND, STATUS))?.body)
                        .map_err(|e| e.to_string())?;
                    if status.settings != version || !status.can_message {
                        return Err("update the hub and the computer running Codex to message the organizer".into());
                    }
                }
                Update::Receive { settings, .. } | Update::Reply { settings, .. } => authorize(*settings)?,
            }
            let mut dialogue = previous()?
                .map(serde_json::from_value::<Dialogue>)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            if !dialogue.apply(update, jiff::Timestamp::now())? {
                return Ok(records.entries.get(&(KIND.into(), key.into())).map(|r| r.metadata.clone()));
            }
            *body = serde_json::to_value(dialogue).map_err(|e| e.to_string())?;
            return Ok(None);
        }
        if progress_key(key) {
            let update: Progress = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
            authorize(update.settings)?;
            let mut kept = previous()?
                .map(serde_json::from_value::<Progress>)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            kept.settings = update.settings;
            for (hash, checkpoint) in update.positions {
                if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) || !hash.starts_with(&key[9..]) {
                    return Err("invalid memory progress key".into());
                }
                kept.positions.insert(hash, checkpoint);
            }
            *body = serde_json::to_value(kept).map_err(|e| e.to_string())?;
            if fastctx_types::json_size(body).map_err(|e| e.to_string())? > fastctx_types::memories::EDIT_BYTES {
                return Err("this memory progress record is full".into());
            }
            return Ok(None);
        }
        let project = if key == PERSONAL {
            None
        } else {
            let id = TownId::try_from(key.to_owned()).map_err(|_| "invalid memory project")?;
            let name = directory.project(&id).ok_or("this memory project is no longer available")?.name.clone();
            Some(Project { id, name })
        };
        let mut book = previous()?
            .map(serde_json::from_value::<Book>)
            .transpose()
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| Book { project: project.clone(), ..Default::default() });
        if book.key() != key {
            return Err("the memory belongs to another project".into());
        }
        book.project = project;
        let was: BTreeSet<_> = book.entries.iter().filter(|e| e.reference.is_some()).map(|e| e.id).collect();
        scrub(records, &mut book);
        if let Some(delta) = body.get_mut("changes") {
            let delta: Change = serde_json::from_value(delta.take()).map_err(|e| e.to_string())?;
            if body["note"].as_bool() == Some(true) {
                let (version, settings) = active()?;
                let supplied = matches!(delta.put.as_slice(),[entry] if entry.supplemental() && entry.text.len()<=2000 &&
                entry.evidence[0].address.as_ref().is_some_and(|a|a.machine==*from));
                if !settings.on
                    || settings.import.is_some()
                    || version != delta.settings
                    || !supplied
                    || !delta.remove.is_empty()
                {
                    return Err("a note must come from an active conversation".into());
                }
            } else {
                authorize(delta.settings)?;
            }
            if body["note"].as_bool() == Some(true) && delta.put[0].id <= book.next {
                return Err("a supplement cannot change earlier records".into());
            }
            if delta.put.iter().any(|e| {
                e.reference.is_some()
                    || e.from_deleted(|id| {
                        records
                            .entries
                            .get(&(fastctx_types::owned_records::KIND.into(), id.to_string()))
                            .is_some_and(|r| r.metadata.deleted)
                    })
            }) {
                return Err("a memory source is no longer available".into());
            }
            delta.apply(&mut book)?;
        } else {
            if active()?.1.import.is_some() {
                return Err("finish migrating classic notes before editing memories".into());
            }
            let edit: Manual = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
            if let Manual::Save { id, title, text } = &edit
                && book.already_pinned(*id, title, text)
            {
                let prior = records.entries.get(&(KIND.into(), key.into())).ok_or("this memory was removed")?;
                return Ok(Some(prior.metadata.clone()));
            }
            if let Manual::Save { id: Some(id), .. } | Manual::Delete { id } = &edit {
                let prior = book.entries.iter_mut().find(|e| e.id == *id).ok_or("this memory was removed")?;
                if prior.reference.is_some() {
                    let mut root = storage::read(&slot.path(KIND, key))?;
                    root.body = Value::Null;
                    *prior = topics::fetch(&hub.assets, account, opened, &root, prior)?;
                }
            }
            match edit {
                Manual::Save { id, title, text } => book.save(id, title, text, jiff::Timestamp::now())?,
                Manual::Delete { id } => book.delete(id)?,
                Manual::Clear => book.clear(jiff::Timestamp::now()),
            }
        }
        book.validate(key)?;
        if let Some(project) = &book.project
            && directory.project(&project.id).is_none_or(|p| p.name != project.name)
        {
            return Err("the memory project has changed".into());
        }
        let after = book.directory();
        let retained: BTreeSet<_> = after.entries.iter().filter(|e| e.reference.is_some()).map(|e| e.id).collect();
        // Removing all topics and advancing the directory must fit in one frame.
        if retained.len() >= fastctx_content::FRAME_RECORDS {
            return Err("this collection is full; export it or remove old memories before continuing".into());
        }
        topics.remove = was.difference(&retained).copied().collect();
        topics.put = book
            .entries
            .into_iter()
            .filter(|entry| entry.reference.is_none() && retained.contains(&entry.id))
            .collect();
        *body = serde_json::to_value(after).map_err(|e| e.to_string())?;
        Ok(None)
    }
}
