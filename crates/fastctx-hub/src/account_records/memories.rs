//! Validate the assignment and its revision under the account writer.
//! Revocation still applies to requests that waited for another operation.

use super::{AccountName, Hub, MachineName, Record, Value, storage};
use crate::assets::mirror::topics;
use fastctx_net::{directory::Directory, memories};
use fastctx_types::memories::{Manual, Project, dream, status_key};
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
        || status_key(key)
        || matches!(key, SETTINGS | PERSONAL | dream::KEY)
        || TownId::try_from(key.to_owned()).is_ok_and(|id| directory.in_project(account, &id))
}

/// Old articles may have been hidden before the upgrade. Preserve that
/// boundary once. A later deletion or the passing of time cannot hide a
/// current article or cause a file refresh.
fn prior_visibility(records: &storage::Account, book: &mut Book) {
    let Some(at) = records.legacy_at else { return };
    book.entries.retain(|entry| {
        if !entry.legacy() {
            return true;
        }
        (entry.pinned || entry.expires.is_none_or(|end| end > at))
            && !entry.from_deleted(|id| {
                records
                    .entries
                    .get(&(fastctx_types::owned_records::KIND.into(), id.to_string()))
                    .is_some_and(|e| e.metadata.deleted && e.metadata.at <= at)
            })
    });
}

fn retain_sources(records: &storage::Account, dialogue: &mut fastctx_types::memories::dialogue::Dialogue) {
    dialogue.suggestions.retain(|s| {
        !records
            .entries
            .get(&(fastctx_types::owned_records::KIND.into(), s.address.resident.to_string()))
            .is_some_and(|r| r.metadata.deleted)
    });
}

pub(super) fn read(
    hub: &Hub,
    records: &storage::Account,
    record: &mut Record,
    directory: &Directory,
    account: &AccountName,
) -> Result<(), String> {
    if !record.metadata.deleted && record.metadata.key == SETTINGS {
        let mut settings: Settings = serde_json::from_value(record.body.take()).map_err(|e| e.to_string())?;
        super::assignment::resolve_all(hub, directory, account, &mut settings);
        record.body = serde_json::to_value(settings).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if !record.metadata.deleted && record.metadata.key == dream::KEY {
        let mut schedule: dream::Schedule = serde_json::from_value(record.body.take()).map_err(|e| e.to_string())?;
        super::assignment::resolve(hub, directory, account, &mut schedule.runner);
        record.body = serde_json::to_value(schedule).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if !record.metadata.deleted && fastctx_types::memories::dialogue::scope(&record.metadata.key).is_some() {
        let mut dialogue = serde_json::from_value(record.body.take()).map_err(|e| e.to_string())?;
        retain_sources(records, &mut dialogue);
        record.body = serde_json::to_value(dialogue).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if !record.metadata.deleted && status_key(&record.metadata.key) {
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
        && !matches!(record.metadata.key.as_str(), SETTINGS | STATUS | dream::KEY)
    {
        let mut book: Book = serde_json::from_value(record.body.take()).map_err(|e| e.to_string())?;
        prior_visibility(records, &mut book);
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
        prior_visibility(self.records, &mut directory);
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
            let mut settings: Settings = serde_json::from_value(record.body).map_err(|e| e.to_string())?;
            super::assignment::resolve_all(hub, directory, account, &mut settings);
            Ok((entry.metadata.version, settings))
        };
        if key == SETTINGS {
            self.settings(body)?;
            return Ok(None);
        }
        if key == dream::KEY {
            let (revision, settings) = active()?;
            self.update_dream(body, revision, &settings)?;
            return Ok(None);
        }
        let authorize = |version: u64, scope: Option<&str>| -> Result<(), String> {
            let (generation, settings) = active()?;
            if !settings.on
                || generation != version
                || !settings.workers().any(|runner| {
                    let asked = scope.is_none_or(|k| settings.for_scope(k).worker() == runner.worker());
                    let matching = !status_key(key) || settings.status_key(runner.worker()) == key;
                    asked
                        && matching
                        && memories::runner(directory, account, runner.worker())
                            .is_some_and(|computer| computer.name == *from)
                })
            {
                return Err("the automatic memory assignment changed".into());
            }
            if self.dream_live(version)? {
                return Err("ordinary memory work is paused for Dream".into());
            }
            Ok(())
        };
        if status_key(key) {
            let status: Status = serde_json::from_value(body.clone()).map_err(|e| e.to_string())?;
            authorize(status.settings, None)?;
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
                Update::Suggest { settings, item } => {
                    let (version, assignment) = active()?;
                    if assignment.import.is_some()
                        || !assignment.on
                        || version != *settings
                        || item.address.machine != *from
                        || records
                            .entries
                            .get(&(fastctx_types::owned_records::KIND.into(), item.address.resident.to_string()))
                            .is_some_and(|r| r.metadata.deleted)
                    {
                        return Err("the suggestion needs an active private conversation".into());
                    }
                    let scope = fastctx_types::memories::dialogue::scope(key).expect("dialogue key");
                    let status_key = assignment.status_key(assignment.for_scope(scope).worker());
                    let status: Status = serde_json::from_value(storage::read(&slot.path(KIND, &status_key))?.body)
                        .map_err(|e| e.to_string())?;
                    if status.settings != version || !status.can_suggest {
                        return Err(
                            "the memory agent is not ready for suggestions; check its version and assignment".into()
                        );
                    }
                }
                Update::Send { settings, .. } => {
                    let (version, assignment) = active()?;
                    if !assignment.on || version != *settings {
                        return Err("the automatic memory assignment changed".into());
                    }
                    let scope = fastctx_types::memories::dialogue::scope(key).expect("dialogue key");
                    let status_key = assignment.status_key(assignment.for_scope(scope).worker());
                    let status: Status = serde_json::from_value(storage::read(&slot.path(KIND, &status_key))?.body)
                        .map_err(|e| e.to_string())?;
                    if status.settings != version || !status.can_message {
                        return Err("update the hub and the computer running the agent to message the organizer".into());
                    }
                }
                Update::Considered { settings, .. }
                | Update::Receive { settings, .. }
                | Update::Reply { settings, .. } => {
                    authorize(*settings, fastctx_types::memories::dialogue::scope(key))?
                }
            }
            let mut dialogue = previous()?
                .map(serde_json::from_value::<Dialogue>)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            retain_sources(records, &mut dialogue);
            if !dialogue.apply(update, jiff::Timestamp::now())? {
                return Ok(records.entries.get(&(KIND.into(), key.into())).map(|r| r.metadata.clone()));
            }
            *body = serde_json::to_value(dialogue).map_err(|e| e.to_string())?;
            return Ok(None);
        }
        if progress_key(key) {
            let update: Progress = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
            authorize(update.settings, None)?;
            for pos in update.positions.values() {
                authorize(update.settings, Some(pos.project.as_ref().map_or(PERSONAL, |id| id.as_str())))?;
            }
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
        prior_visibility(records, &mut book);
        if let Some(delta) = body.get_mut("changes") {
            let delta: Change = serde_json::from_value(delta.take()).map_err(|e| e.to_string())?;
            if let Some(token) = body["dream"].as_str() {
                let (revision, settings) = active()?;
                self.check_dream(&book, &delta, token, revision, &settings)?;
            } else if body["note"].as_bool() == Some(true) {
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
                // The organizer may have selected a second archive. Authenticate
                // the source assignment as well as the destination grant.
                let assigned = body["assigned"].as_str().unwrap_or(key);
                if !fastctx_types::memories::scope_key(assigned) || !visible(directory, account, assigned) {
                    return Err("unknown organizer scope".into());
                }
                authorize(delta.settings, Some(assigned))?;
            }
            if body["note"].as_bool() == Some(true) && delta.put.first().is_none_or(|e| e.id <= book.next) {
                return Err("a supplement cannot change earlier records".into());
            }
            // A legacy writer may still submit quotes or an expiry. The
            // accepted article has the same plain format as a human edit.
            delta.apply(&mut book)?;
        } else {
            if active()?.1.import.is_some() {
                return Err("finish migrating classic notes before editing memories".into());
            }
            let edit: Manual = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
            if let Manual::Save { id, title, description, text } = &edit
                && book.already_pinned(*id, title, description.as_deref(), text)
            {
                let prior = records.entries.get(&(KIND.into(), key.into())).ok_or("this memory was removed")?;
                return Ok(Some(prior.metadata.clone()));
            }
            if let Manual::Save { id: Some(id), .. }
            | Manual::Delete { id }
            | Manual::File { edit: fastctx_types::memories::FileEdit { id: Some(id), .. } } = &edit
            {
                let prior = book.entries.iter_mut().find(|e| e.id == *id).ok_or("this memory was removed")?;
                if prior.reference.is_some() {
                    let mut root = storage::read(&slot.path(KIND, key))?;
                    root.body = Value::Null;
                    *prior = topics::fetch(&hub.assets, account, opened, &root, prior)?;
                }
            }
            match edit {
                Manual::Format { settings, articles } => {
                    authorize(settings, Some(key))?;
                    self.format_articles(key, &mut book, articles)?;
                }
                Manual::File { edit } => {
                    let (version, settings) = active()?;
                    if !settings.on || edit.settings != version {
                        return Err("the memory assignment changed".into());
                    }
                    book.edit_file(edit, jiff::Timestamp::now())?;
                }
                Manual::Save { id, title, description, text } => {
                    book.save(id, title, description, text, jiff::Timestamp::now())?
                }
                Manual::Delete { id } => book.delete(id)?,
                Manual::Clear => book.clear(jiff::Timestamp::now()),
            }
        }
        for article in book.entries.iter_mut().filter(|e| e.reference.is_none()) {
            article.plain();
        }
        if book.entries.iter().filter(|e| e.about_owner()).count() > usize::from(book.project.is_none()) {
            return Err("there can only be one personal introduction".into());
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
