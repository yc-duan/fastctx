//! The first memory assignment is also the cutover from classic notes.
//! The settings record is authoritative. The in-memory bit only projects
//! it onto the old directory switch for clients that predate memory.

use super::{memories::Access, storage};
use fastctx_net::authorization::Action;
use fastctx_types::{
    AccountName,
    memories::{Intake, KIND, SETTINGS, STATUS, Settings, Stage, Status},
};
use jiff::Timestamp;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

#[derive(Default)]
pub(crate) struct Transition {
    hidden: AtomicBool,
    writers: Arc<RwLock<()>>,
}

impl Transition {
    pub fn hidden(&self) -> bool {
        self.hidden.load(Ordering::Acquire)
    }

    pub fn project(&self, record: &fastctx_types::account_records::Record) -> bool {
        if record.metadata.kind != KIND || record.metadata.key != SETTINGS || record.metadata.deleted {
            return false;
        }
        // Even a paused migration owns this account's choice. Restoring
        // an old switch would let a legacy client write into its sources.
        !self.hidden.swap(true, Ordering::AcqRel)
    }

    pub fn editing(&self) -> Result<OwnedRwLockReadGuard<()>, String> {
        let guard = self.writers.clone().try_read_owned().map_err(|_| "memory settings are being changed")?;
        if self.hidden() {
            return Err("classic notes are no longer editable for this account; the originals can be exported".into());
        }
        Ok(guard)
    }

    pub fn switching(&self) -> Result<OwnedRwLockWriteGuard<()>, String> {
        self.writers.clone().try_write_owned().map_err(|_| "a classic note is being saved; try again".into())
    }
}

pub(crate) fn editing(hub: &crate::Hub, actor: &AccountName) -> Result<OwnedRwLockReadGuard<()>, String> {
    let store = hub.store();
    let user = store.indexed().account(actor).ok_or("the notes account no longer exists")?;
    hub.account_records.account(actor, user.opened).transition.editing()
}

pub(super) fn active_note(records: &storage::Account, row: &storage::Entry) -> bool {
    !row.metadata.deleted
        && row.history.as_ref().is_some_and(|v| !v.retired && !v.deleted)
        && row.metadata.key.split_once('/').is_some_and(|(resident, _)| {
            !records
                .entries
                .get(&(fastctx_types::owned_records::KIND.into(), resident.into()))
                .is_some_and(|entry| entry.metadata.deleted)
        })
}

impl Access<'_> {
    pub(super) fn intake(&self, check_prior: bool) -> Result<Intake, String> {
        let store = self.hub.store();
        let index = store.indexed();
        let account =
            index.account(self.account).filter(|a| a.opened == self.opened).ok_or("the memory account changed")?;
        let mut notes = self
            .records
            .of_kind(fastctx_types::history::RECORD_KIND)
            .filter(|row| active_note(self.records, row))
            .count();
        let mut projects = 0;
        for batch in index.projects_by_account(self.account).chunks(64) {
            let ledgers = self.hub.ledgers.lock();
            for &at in batch {
                let id = &index.all.projects[at].town;
                if index.authorize(self.account, Action::Project(id)).is_err() {
                    continue;
                }
                // The hub opens every existing ledger at startup. A new
                // project acquires its first ledger on its first commit.
                let count = ledgers.towns.get(id).map_or(0, |ledger| ledger.history.live_count());
                if count != 0 {
                    projects += 1;
                    notes += count;
                }
            }
        }
        let used_classic = account.history
            || notes != 0
            || (check_prior && crate::store::log_store::used_classic(&store.shelf.0, self.account, self.opened)?);
        Ok(Intake { notes: notes.try_into().unwrap_or(u32::MAX), plans: 0, projects, used_classic })
    }

    pub(super) fn settings(&self, value: &mut serde_json::Value) -> Result<(), String> {
        let prior = self.records.entries.get(&(KIND.into(), SETTINGS.into())).filter(|e| !e.metadata.deleted);
        let store = self.hub.store();
        let now = Timestamp::now();
        let has_routes = value.get("by_project").is_some();
        let offer = value.get("login_handoff").cloned();
        let finishing = value["finish_import"].as_bool() == Some(true);
        let mut next: Settings = serde_json::from_value(value.take()).map_err(|e| e.to_string())?;
        next.validate()?;
        let dir = &store.book.directory;
        let mut previous = None;
        if let Some(prior) = prior {
            let mut old: Settings = serde_json::from_value(storage::read(&self.slot.path(KIND, SETTINGS))?.body)
                .map_err(|e| e.to_string())?;
            // A switch written by a client predating per-project assignments
            // does not clear the assignments it cannot represent.
            if !has_routes {
                next.by_project = old.by_project.clone();
            }
            super::assignment::resolve_all(self.hub, dir, self.account, &mut old);
            // A switch from an older client must not erase a handoff the
            // client did not understand or turn it into a local login.
            let preserve = |old: &fastctx_types::memories::Runner, new: &mut fastctx_types::memories::Runner| {
                if new.via.is_none()
                    && old.via.is_some()
                    && new.host == old.host
                    && new.device == old.device
                    && new.dir == old.dir
                {
                    new.via.clone_from(&old.via);
                }
            };
            preserve(&old.runner, &mut next.runner);
            for (key, worker) in &mut next.by_project {
                if let Some(before) = old.by_project.get(key) {
                    preserve(before, worker);
                }
            }
            if !next.on {
                super::assignment::dormant(self, offer, &old.runner, &mut next.runner)?;
            }
            super::assignment::resolve_all(self.hub, dir, self.account, &mut next);
            next.since = if old.on || !next.on { old.since } else { now };
            previous = Some(old.clone());
            if finishing {
                // A rename preserves membership. Re-enrollment does not.
                super::assignment::assign(self.hub, &store.book.directory, self.account, &mut old.runner)?;
                let status: Status = serde_json::from_value(storage::read(&self.slot.path(KIND, STATUS))?.body)
                    .map_err(|e| e.to_string())?;
                if !old.on
                    || old.import.is_none()
                    || !next.on
                    || old.runner != next.runner
                    || next.runner.worker_name() != self.from
                    || status.settings != prior.metadata.version
                    || status.import != old.import
                    || !status.import_complete
                    || status.stage != Stage::Ready
                {
                    return Err("the first memory migration is not complete".into());
                }
                next = old;
                next.import = None;
                next.requested = None;
            } else if let Some(started) = old.import {
                // Reconfiguration must not skip the remaining original documents.
                next.import = Some(started);
            } else if next.import.is_some() {
                return Err("the first migration has already finished".into());
            }
        } else {
            if !next.on || finishing {
                return Err("choose a workbench login before enabling memory".into());
            }
            let notes = self.intake(false)?.notes;
            if notes != 0 && next.import.is_none() {
                return Err("migrate existing classic notes before enabling memory".into());
            }
            if next.import.is_some() && notes == 0 {
                return Err("no classic notes remain to migrate; refresh memory settings".into());
            }
            next.since = now;
            next.import = next.import.map(|_| now);
            next.requested = None;
        }
        if next.import.is_some() && !next.by_project.is_empty() {
            return Err("project assignments are available after migration".into());
        }
        // An expired grant in an unrelated project must not prevent its
        // owner from repairing another route or stopping the whole service.
        if next.on && previous.as_ref().is_none_or(|old| !old.on || !old.runner.same_assignment(&next.runner)) {
            super::assignment::assign(self.hub, dir, self.account, &mut next.runner)?;
        }
        if next.on {
            next.by_project.retain(|key, _| {
                fastctx_types::access::TownId::try_from(key.clone()).is_ok_and(|id| dir.in_project(self.account, &id))
            });
        }
        for (key, worker) in &mut next.by_project {
            if previous
                .as_ref()
                .and_then(|old| old.by_project.get(key))
                .is_none_or(|before| !before.same_assignment(worker))
            {
                super::assignment::assign(self.hub, dir, self.account, worker)?;
            }
        }
        *value = serde_json::to_value(next).map_err(|e| e.to_string())?;
        Ok(())
    }
}
