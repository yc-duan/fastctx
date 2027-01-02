//! Admission and completion of an exclusive consolidation share the
//! account writer with ordinary memory edits. No lock outlives a request.

use super::memories::Access;
use fastctx_net::memories;
use fastctx_types::memories::{
    Book, Change as Delta, KIND, Settings, Status,
    dream::{Change, End, KEY, LEASE_SECONDS, Schedule, Update},
};
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

impl Access<'_> {
    fn schedule(&self) -> Result<Option<Schedule>, String> {
        let Some(record) = self.held(KIND, KEY)? else { return Ok(None) };
        let mut schedule: Schedule = serde_json::from_value(record.body).map_err(|e| e.to_string())?;
        super::assignment::resolve(self.hub, &self.hub.store().book.directory, self.account, &mut schedule.runner);
        Ok(Some(schedule))
    }

    pub(super) fn dream_live(&self, settings: u64) -> Result<bool, String> {
        Ok(self.schedule()?.is_some_and(|s| s.live(settings, Timestamp::now()).is_some()))
    }

    pub(super) fn check_dream(
        &self,
        book: &Book,
        delta: &Delta,
        id: &str,
        revision: u64,
        settings: &Settings,
    ) -> Result<(), String> {
        let schedule = self.schedule()?.ok_or("Dream is not configured")?;
        let store = self.hub.store();
        if !settings.on
            || settings.import.is_some()
            || delta.settings != revision
            || schedule.live(revision, Timestamp::now()).is_none_or(|r| r.id != id || !r.accepted)
            || memories::runner(&store.book.directory, self.account, schedule.runner.worker())
                .is_none_or(|m| &m.name != self.from)
        {
            return Err("the Dream assignment ended or changed".into());
        }
        if delta.next != book.next
            || delta.put.iter().any(|e| book.find(e.id).is_none())
            || delta.remove.iter().any(|id| book.find(*id).is_none())
        {
            return Err("Dream may only revise, merge and remove existing memories".into());
        }
        Ok(())
    }

    pub(super) fn update_dream(&self, body: &mut Value, revision: u64, settings: &Settings) -> Result<(), String> {
        let command: Update = serde_json::from_value(body.take()).map_err(|e| e.to_string())?;
        let now = Timestamp::now();
        let prior = self.schedule()?;
        let store = self.hub.store();
        let directory = &store.book.directory;
        let runner = |device: &str| {
            memories::runner(directory, self.account, device).ok_or("choose a private computer for Dream")
        };
        let ordinary = || -> Result<(), String> {
            if runner(settings.runner.worker())?.name != *self.from {
                return Err("only the daily organizer can yield its assignment".into());
            }
            Ok(())
        };
        let enabled = settings.on && settings.import.is_none();
        let mut schedule =
            if let Update::Manage { change: Change::Configure { runner: mut target, calendar } } = command {
                if !enabled {
                    return Err("finish migration and enable memory before configuring Dream".into());
                }
                if prior.as_ref().is_some_and(|s| s.live(revision, now).is_some()) {
                    return Err("stop Dream before changing its assignment".into());
                }
                super::assignment::assign(self.hub, directory, self.account, &mut target)?;
                let mut state = Schedule::new(target, calendar, now)?;
                if let Some(old) = prior {
                    state.last = old.last;
                    state.skipped = old.skipped;
                }
                state
            } else {
                let mut state = prior.ok_or("configure Dream first")?;
                let expired = state.active.is_some() && state.live(revision, now).is_none();
                if expired {
                    state.finish(End::Interrupted, now);
                }
                match command {
                    Update::Relocate { runner: mut moved } => {
                        if state.active.is_some()
                            || state.runner.via.is_some()
                            || moved.via.is_some()
                            || moved.host != state.runner.host
                            || moved.model != state.runner.model
                            || moved.effort != state.runner.effort
                            || moved.machine != *self.from
                        {
                            return Err("only an idle, private Dream assignment may move to this computer".into());
                        }
                        super::assignment::assign(self.hub, directory, self.account, &mut moved)?;
                        if moved.machine != *self.from {
                            return Err("Dream belongs to another computer".into());
                        }
                        state.runner = moved;
                    }
                    Update::Manage { change } => match change {
                        Change::Configure { .. } => unreachable!(),
                        Change::Enable { on } => {
                            if on {
                                if !enabled {
                                    return Err("enable memory before Dream".into());
                                }
                                super::assignment::assign(self.hub, directory, self.account, &mut state.runner)?;
                                if !state.on {
                                    state.next = state.calendar.first(now)?;
                                }
                            } else {
                                state.finish(End::Cancelled, now);
                                state.requested = None;
                            }
                            state.on = on;
                        }
                        Change::Request => {
                            if !enabled || !state.on || state.active.is_some() {
                                return Err("Dream must be enabled and idle".into());
                            }
                            state.requested.get_or_insert(now);
                        }
                        Change::Cancel => {
                            state.finish(End::Cancelled, now);
                            state.requested = None;
                            if state.next <= now {
                                state.next = state.calendar.advance(state.next, now)?.1;
                            }
                        }
                    },
                    Update::Start { settings: expected } => {
                        ordinary()?;
                        let target = runner(state.runner.worker())?;
                        let login = memories::routing::execution(directory, self.account, &state.runner)
                            .ok_or(memories::routing::UNAVAILABLE)?;
                        // Stored membership is independent of the currently connected session.
                        let ready = {
                            let sessions = self.hub.sessions();
                            sessions.get(&login.name).is_some_and(|s| s.key == login.key)
                                && sessions.get(&target.name).is_some_and(|s| s.key == target.key)
                        };
                        if !enabled || expected != revision || !ready {
                            return Err("the Dream computer or memory assignment is unavailable".into());
                        }
                        let devices = settings.workers().map(|r| r.worker()).collect::<std::collections::BTreeSet<_>>();
                        for device in devices {
                            let Some(m) = memories::runner(directory, self.account, device) else { continue };
                            if self.hub.sessions().get(&m.name).is_none_or(|s| s.key != m.key) {
                                continue;
                            }
                            let key = settings.status_key(device);
                            let status: Status =
                                serde_json::from_value(self.held(KIND, &key)?.ok_or("organizer not ready")?.body)
                                    .map_err(|e| e.to_string())?;
                            if status.settings != revision || status.busy() {
                                return Err("ordinary memory work is still active".into());
                            }
                        }
                        let id = fastctx_net::sign::random::<16>()
                            .map_err(|e| e.to_string())?
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect();
                        state.start(id, revision, now)?;
                    }
                    Update::Expire { id } => {
                        ordinary()?;
                        if !expired || id.is_empty() {
                            return Err("this assignment is still active".into());
                        }
                    }
                    Update::Accept { .. } | Update::Renew { .. } | Update::Finish { .. } => {
                        if !enabled || &runner(state.runner.worker())?.name != self.from {
                            return Err("only the assigned Dream computer can report work".into());
                        }
                        let run = state.active.as_mut().ok_or("the Dream assignment expired")?;
                        match command {
                            Update::Accept { id } if run.id == id && !run.accepted => {
                                run.accepted = true;
                                run.until = now + SignedDuration::from_secs(LEASE_SECONDS);
                            }
                            Update::Renew { id, revised, removed } if run.id == id && run.accepted => {
                                run.until = now + SignedDuration::from_secs(LEASE_SECONDS);
                                run.revised = revised;
                                run.removed = removed;
                            }
                            Update::Finish { id, revised, removed, success } if run.id == id && run.accepted => {
                                run.revised = revised;
                                run.removed = removed;
                                state.finish(if success { End::Completed } else { End::Failed }, now);
                            }
                            _ => return Err("the Dream assignment changed".into()),
                        }
                    }
                }
                state
            };
        if !enabled {
            schedule.finish(End::Interrupted, now);
        }
        *body = serde_json::to_value(schedule).map_err(|e| e.to_string())?;
        Ok(())
    }
}
