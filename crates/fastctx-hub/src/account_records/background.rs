//! Enforce task separation at the account writer. A late answer cannot
//! supersede a newer revision, or restart a withdrawn assignment.

use super::{memories::Access, storage};
use fastctx_net::memories;
use fastctx_types::{
    account_records::Record,
    background::{BRIEF, REVIEW, Receipt, Role, SETTINGS, Settings, brief::Publication},
    owned_records, plan,
};
use jiff::Timestamp;
use serde_json::Value;

pub(super) fn route(request: &fastctx_types::account_records::Request) -> bool {
    matches!(request,fastctx_types::account_records::Request::ReadOnce{kind,key} if kind==SETTINGS&&key==fastctx_types::background::REVIEW_TARGET)
}

impl Access<'_> {
    pub(super) fn held(&self, kind: &str, key: &str) -> Result<Option<Record>, String> {
        if self.records.entries.get(&(kind.into(), key.into())).is_none_or(|e| e.metadata.deleted) {
            return Ok(None);
        }
        storage::read(&self.slot.path(kind, key)).map(Some)
    }

    pub(super) fn reviewer(&self) -> Result<Option<Record>, String> {
        let Some(mut record) = self.held(SETTINGS, Role::Goal.key())? else { return Ok(None) };
        let mut settings: Settings = serde_json::from_value(record.body).map_err(|e| e.to_string())?;
        let store = self.hub.store();
        super::assignment::resolve(self.hub, &store.book.directory, self.account, &mut settings.runner);
        let pc = memories::runner(&store.book.directory, self.account, settings.runner.worker());
        let Some(target) = pc.filter(|_| settings.on) else { return Ok(None) };
        record.metadata.by = None;
        record.metadata.key = fastctx_types::background::REVIEW_TARGET.into();
        record.body = serde_json::json!({"machine":target.name,"version":record.metadata.version});
        Ok(Some(record))
    }

    pub(super) fn pending_plans(
        &self,
        revision: u64,
        after: Option<String>,
        only: Option<fastctx_types::ResidentId>,
    ) -> Result<Vec<fastctx_types::account_records::Metadata>, String> {
        let settings = self.check_worker(Role::Plan, revision)?;
        let wanted = |entry: &storage::Entry| {
            let item = &entry.metadata;
            !item.deleted
                && item.at >= settings.since
                && self.records.summarized.get(&item.key).is_none_or(|saved| {
                    saved.plan != item.version || (settings.illustrated() && saved.drawing == Some(revision))
                })
                && !self
                    .records
                    .entries
                    .get(&(owned_records::KIND.into(), item.key.clone()))
                    .is_some_and(|e| e.metadata.deleted)
        };
        let kind = plan::KIND.to_owned();
        if let Some(key) = only {
            return Ok(self
                .records
                .entries
                .get(&(kind, key.to_string()))
                .filter(|entry| wanted(entry))
                .map(|e| e.metadata.clone())
                .into_iter()
                .collect());
        }
        let start = after.unwrap_or_default();
        Ok(self
            .records
            .entries
            .range((kind, start.clone())..)
            .take_while(|((k, _), _)| k == plan::KIND)
            .filter(|((_, key), entry)| key > &start && wanted(entry))
            .take(fastctx_types::background::WORK_PAGE)
            .map(|(_, entry)| entry.metadata.clone())
            .collect())
    }

    fn check_worker(&self, role: Role, revision: u64) -> Result<Settings, String> {
        let error = "the background assignment changed";
        let record = self.held(SETTINGS, role.key())?.filter(|r| r.metadata.version == revision).ok_or(error)?;
        let mut settings: Settings = serde_json::from_value(record.body).map_err(|e| e.to_string())?;
        let store = self.hub.store();
        super::assignment::resolve(self.hub, &store.book.directory, self.account, &mut settings.runner);
        if !settings.on
            || memories::runner(&store.book.directory, self.account, settings.runner.worker())
                .is_none_or(|computer| computer.name != *self.from)
        {
            return Err(error.into());
        }
        Ok(settings)
    }

    pub(super) fn background(&self, kind: &str, key: &str, body: &mut Value) -> Result<(), String> {
        let store = self.hub.store();
        let directory = &store.book.directory;
        super::memories::reader(directory, self.account, self.from)?;
        match kind {
            SETTINGS if matches!(key, "plan" | "goal") => {
                let offer = body.get("login_handoff").cloned();
                let mut settings: Settings = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
                settings.runner.validate()?;
                let before = self
                    .held(kind, key)?
                    .map(|r| serde_json::from_value::<Settings>(r.body))
                    .transpose()
                    .map_err(|e| e.to_string())?;
                if settings.on {
                    super::assignment::assign(self.hub, directory, self.account, &mut settings.runner)?;
                } else {
                    let saved = &before.as_ref().ok_or("choose a workbench login first")?.runner;
                    super::assignment::dormant(self, offer, saved, &mut settings.runner)?;
                }
                // A client changing only the login or the master switch
                // must not silently start spending calls on artwork.
                if key == Role::Plan.key() {
                    let previous = before.as_ref().is_none_or(Settings::illustrated);
                    settings.illustrate =
                        Some(if settings.on { settings.illustrate.unwrap_or(previous) } else { previous });
                } else {
                    settings.illustrate = None;
                }
                settings.since = before.filter(|s| s.on || !settings.on).map_or_else(Timestamp::now, |s| s.since);
                *body = serde_json::to_value(settings).map_err(|e| e.to_string())?;
            }
            BRIEF => {
                let mut saved: Publication = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
                let settings = self.check_worker(Role::Plan, saved.settings)?;
                let plan = self.held(plan::KIND, key)?.ok_or("this plan is no longer available")?;
                if plan.metadata.version != saved.version || plan.metadata.at < settings.since {
                    return Err("the plan changed while it was being summarized".into());
                }
                let source: plan::Body = serde_json::from_value(plan.body).map_err(|e| e.to_string())?;
                let owner = source.of().ok_or("the plan has no confirmed owner")?;
                if owner.resident.as_str() != key
                    || owner.resident != saved.owner.resident
                    || !directory.same(&owner.machine, &saved.owner.machine)
                    || !memories::private(directory, self.account, &owner.machine)
                {
                    return Err("the plan belongs to another conversation".into());
                }
                if let Some(brief) = &saved.brief {
                    if brief.picture.is_some() != settings.illustrated() {
                        return Err("the picture does not match the selected plan summary format".into());
                    }
                    brief.validate()?;
                }
                saved.at = plan.metadata.at;
                *body = serde_json::to_value(saved).map_err(|e| e.to_string())?;
            }
            REVIEW => {
                let saved: Receipt = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
                self.check_worker(Role::Goal, saved.settings)?;
                let goal = self.held("goal", key)?.ok_or("this goal is no longer available")?;
                if saved.owner.resident.as_str() != key
                    || goal.body["runtime"]["pending"]["id"] != saved.request.as_str()
                    || goal.body["runtime"]["pending"]["task"]["task"] != "review"
                {
                    return Err("the goal is no longer awaiting review".into());
                }
                *body = serde_json::to_value(saved).map_err(|e| e.to_string())?;
            }
            _ => return Err("unknown background task".into()),
        }
        Ok(())
    }

    pub(super) fn presented(&self, record: &mut Option<Record>) -> Result<(), String> {
        let Some(one) = record.as_ref().filter(|r| !r.metadata.deleted) else { return Ok(()) };
        let kind = one.metadata.kind.as_str();
        let key = one.metadata.key.as_str();
        if kind == SETTINGS {
            let mut settings: Settings = serde_json::from_value(one.body.clone()).map_err(|e| e.to_string())?;
            super::assignment::resolve(self.hub, &self.hub.store().book.directory, self.account, &mut settings.runner);
            if let Some(entry) = record {
                entry.body = serde_json::to_value(settings).map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        let unavailable =
            self.records.entries.get(&(owned_records::KIND.into(), key.into())).is_some_and(|r| r.metadata.deleted);
        if kind == BRIEF {
            let card: Publication = serde_json::from_value(one.body.clone()).map_err(|e| e.to_string())?;
            let settings = self.held(SETTINGS, Role::Plan.key())?;
            let visible = settings.as_ref().is_some_and(|s| {
                s.body["on"] == true
                    && serde_json::from_value::<Timestamp>(s.body["since"].clone()).is_ok_and(|since| card.at >= since)
            }) && self
                .records
                .entries
                .get(&(plan::KIND.into(), key.into()))
                .is_some_and(|p| !p.metadata.deleted && p.metadata.version == card.version)
                && memories::private(&self.hub.store().book.directory, self.account, &card.owner.machine);
            if unavailable || !visible {
                // Keep the revision for the writer's next compare-and-swap.
                if let Some(item) = record {
                    item.body = Value::Null;
                    item.metadata.deleted = true;
                }
            } else if let (Some(item), Some(setting), Some(brief)) = (record, settings, card.brief)
                && (setting.body["illustrate"] == false || brief.pending() && setting.metadata.version != card.settings)
            {
                // Changing the display preference takes effect on existing
                // cards without rewriting them or resubmitting their plans.
                item.body["brief"]["picture"] = Value::Null;
            }
        } else if unavailable {
            *record = None;
        }
        Ok(())
    }
}
