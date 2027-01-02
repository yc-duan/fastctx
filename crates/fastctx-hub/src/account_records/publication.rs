//! A directory snapshot authorizes preparation, not publication. Pin
//! authority for the final rename or durable frame. No record is loaded
//! from disk while validating the issuer at that boundary.

use super::{files, memories, permitted, preferences, storage};
use crate::store::Snapshot;
use fastctx_net::{authorization::Action, sign::PublicKey};
use fastctx_types::{account_records::Record, background, history::Author};
use std::ops::Deref;

pub(super) struct Write<'a> {
    pub files: &'a files::Access<'a>,
    pub records: &'a storage::Account,
    pub member_key: &'a PublicKey,
    pub access: Option<&'a crate::owned_records::Access>,
    pub history: Option<&'a (Author, bool)>,
    pub releasing: Option<&'a files::Release>,
    pub record: &'a Record,
    pub previous: Option<&'a Record>,
    pub by_hub: bool,
    pub moving: Option<&'a super::residence::Permit>,
}

impl Write<'_> {
    pub(super) fn verify(&self) -> Result<impl Deref<Target = Snapshot> + '_, String> {
        let store = self.files.hub.catalog.for_publication();
        self.check(&store)?;
        Ok(store)
    }

    pub(super) fn check(&self, store: &Snapshot) -> Result<(), String> {
        let files::Access { hub, from, account, opened, .. } = *self.files;
        if self.by_hub {
            return Ok(());
        }
        if let Some(permit) = self.moving {
            permit.check_publication(store, from, self.member_key, account, opened, self.record, self.previous)?;
            return registration(store, self.files, self.record, self.previous, true);
        }
        permitted(hub, store, from, self.member_key, account, opened, self.access)?;
        if let Some((author, submitted)) = self.history {
            crate::history_author::check(
                hub,
                store,
                from,
                self.member_key,
                self.access.map_or(account, |a| &a.actor),
                author,
                *submitted,
            )?;
        }
        let record = self.record;
        let key = &record.metadata.key;
        let directory = &store.book.directory;
        match record.metadata.kind.as_str() {
            fastctx_types::owned_records::KIND if !record.metadata.deleted => {
                registration(store, self.files, record, self.previous, false)?;
            }
            fastctx_types::storage::KIND => {
                if !directory.logged_in(from, account) {
                    return Err("only a signed-in device manages storage".into());
                }
                if !record.metadata.deleted {
                    preferences::check(
                        directory,
                        account,
                        &record.body,
                        self.previous.filter(|r| !r.metadata.deleted),
                    )?;
                }
            }
            fastctx_types::storage::FILE_KIND => {
                if let Some(release) = self.releasing {
                    release.check(directory, account, from)?;
                } else {
                    self.files.writing(
                        store,
                        self.records,
                        key,
                        &record.body,
                        record.metadata.deleted,
                        self.previous,
                    )?;
                }
            }
            fastctx_types::plan::KIND if self.access.is_none() => {
                crate::owned_records::legacy_plan(hub, &store.indexed(), account, key)?;
            }
            kind if kind == fastctx_types::memories::KIND || background::private_kind(kind) => {
                memories::reader(directory, account, from)?;
                if kind == fastctx_types::memories::KIND && !memories::visible(directory, account, key) {
                    return Err("the memory project is no longer accessible".into());
                }
                let old = self.previous.filter(|r| !r.metadata.deleted).map(|r| &r.body);
                let enabled = record.body["on"] == true && old.is_none_or(|before| before["on"] != true);
                let validate = |raw: &serde_json::Value,
                                prior: Option<&serde_json::Value>,
                                required: bool|
                 -> Result<(), String> {
                    let runner: fastctx_types::memories::Runner =
                        serde_json::from_value(raw.clone()).map_err(|_| "invalid background assignment")?;
                    if !required
                        && let Some(prior) = prior
                        && let Ok(saved) = serde_json::from_value::<fastctx_types::memories::Runner>(prior.clone())
                        && (runner.same_assignment(&saved)
                            || saved.worker().is_empty()
                                && runner.same_login(&saved)
                                && runner.model == saved.model
                                && runner.effort == saved.effort)
                    {
                        return Ok(());
                    }
                    super::assignment::authorize(directory, account, &runner).map(|_| ())
                };
                let memory = kind == fastctx_types::memories::KIND;
                if kind == background::SETTINGS && record.body["on"] == true {
                    validate(&record.body["runner"], None, true)?;
                }
                if memory && key == fastctx_types::memories::SETTINGS {
                    if record.body["on"] == true {
                        validate(&record.body["runner"], old.map(|r| &r["runner"]), enabled)?;
                    }
                    if let Some(routes) = record.body["by_project"].as_object() {
                        for (project, target) in routes {
                            let previous = old.and_then(|r| r["by_project"].get(project));
                            if !memories::visible(directory, account, project) {
                                if record.body["on"] == true || previous != Some(target) {
                                    return Err("a memory project is no longer available".into());
                                }
                                continue;
                            }
                            validate(target, previous, false)?;
                        }
                    }
                }
                // Releasing a lease must still work after the login or its
                // grant has disappeared. A new lease always rechecks it.
                if memory && key == fastctx_types::memories::dream::KEY && record.body["on"] == true {
                    validate(
                        &record.body["runner"],
                        old.map(|r| &r["runner"]),
                        enabled || record.body["active"].is_object(),
                    )?;
                }
                if kind == background::BRIEF {
                    let owner: fastctx_types::Address =
                        serde_json::from_value(record.body["owner"].clone()).map_err(|e| e.to_string())?;
                    if !fastctx_net::memories::private(directory, account, &owner.machine) {
                        return Err("the plan is no longer accessible".into());
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn registration(
    store: &Snapshot,
    files: &files::Access<'_>,
    record: &Record,
    before: Option<&Record>,
    moving: bool,
) -> Result<(), String> {
    let files::Access { hub, from, account, opened, .. } = *files;
    let key = &record.metadata.key;
    let ownership: fastctx_types::owned_records::Conversation =
        serde_json::from_value(record.body.clone()).map_err(|error| error.to_string())?;
    if store.book.directory.member(from).is_none_or(|member| !member.is_machine() || member.managed)
        || &ownership.account != account
        || ownership.address.resident.as_str() != key.as_str()
        || !store.book.directory.same(&ownership.address.machine, from)
    {
        return Err("a host registers only its own conversation for its acting account".into());
    }
    let inherits_files = || -> Result<bool, String> {
        let Some(arrival) = &ownership.arrival else { return Ok(false) };
        let Some(parent) = &arrival.file_parent else { return Ok(false) };
        if !ownership.previous.is_empty() {
            return Ok(false);
        }
        let expected =
            crate::owned_records::from_parent(hub, store, account, opened, from, &ownership.address.resident, parent)?;
        Ok(*arrival == expected)
    };
    if before.is_none() {
        if ownership.arrival.is_some() && !inherits_files()? {
            return Err("a new conversation has not been transferred".into());
        }
        // A permanently revoked grant cannot register an earlier birth.
        crate::owned_records::birth_kept(&store.book.directory, None, &ownership)?;
        let closed = crate::purges::closed(&store.book.purges);
        if [&ownership.birth.born_under, &ownership.birth.claimed_under]
            .into_iter()
            .flatten()
            .any(|grant| closed.contains(grant))
        {
            return Err("it was born under an assistance ended for good".into());
        }
        if crate::purges::deleting(&store.book.purges, account, opened, key) {
            return Err("a conversation of its id was deleted here with an assistance ended for good".into());
        }
    }
    if let Some(before) = before {
        if before.metadata.deleted {
            return Err("this conversation was deleted".into());
        }
        let old: fastctx_types::owned_records::Conversation =
            serde_json::from_value(before.body.clone()).map_err(|error| error.to_string())?;
        crate::owned_records::birth_kept(&store.book.directory, Some(&old), &ownership)?;
        // A move extends the address history without changing the birth.
        let moved = !store.book.directory.same(&ownership.address.machine, &old.address.machine);
        if moved && crate::purges::deleting(&store.book.purges, account, opened, key) {
            return Err("it is being deleted with an assistance ended for good".into());
        }
        let mut previous = old.previous.clone();
        if moved && !previous.contains(&old.address.machine) {
            previous.push(old.address.machine.clone());
        }
        let changed = !moving && old.arrival != ownership.arrival;
        if (changed && (old.arrival.is_some() || moved || !inherits_files()?))
            || (!moving && moved && old.arrival.is_some())
            || old.account != ownership.account
            || old.shared_on != ownership.shared_on
            || old.born_seal != ownership.born_seal
            || ownership.previous != previous
            || (old.identity.is_some() && old.identity != ownership.identity)
        {
            return Err("a conversation's birth ownership cannot be rewritten".into());
        }
    } else if let Some(source) = &ownership.shared_on {
        store.book.directory.authorize(account, Action::Work(source)).map_err(|error| error.to_string())?;
        // Born on that very machine: its key, not a name another may take.
        if !crate::owned_records::born_there(&store.book.directory, source, ownership.born_seal.as_deref()) {
            return Err("a shared birth names the key of the machine it was born on".into());
        }
    }
    Ok(())
}
