//! An optional calendar for consolidating an account's existing memories.
//! The lease fences writers across reconnects. It is renewed for as long as
//! the agent is working and imposes no time budget on the task.

use super::Runner;
use jiff::{SignedDuration, Timestamp, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};

pub const KEY: &str = "dream";
pub const RENEW_SECONDS: u64 = 40;
pub const LEASE_SECONDS: i64 = 150;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calendar {
    pub every_days: u16,
    /// Minutes after midnight in the time zone the owner chose.
    pub minute: u16,
    pub zone: String,
}

impl Calendar {
    fn zone(&self) -> Result<TimeZone, String> {
        if self.every_days == 0 || self.minute >= 1440 || self.zone.is_empty() || self.zone.len() > 128 {
            return Err("choose a positive day interval, a time of day and a time zone".into());
        }
        TimeZone::get(&self.zone).map_err(|_| "choose a recognized time zone".into())
    }

    fn on(&self, date: Date, zone: TimeZone) -> Result<Timestamp, String> {
        date.at((self.minute / 60) as i8, (self.minute % 60) as i8, 0, 0)
            .to_zoned(zone)
            .map(|z| z.timestamp())
            .map_err(|e| e.to_string())
    }

    pub fn first(&self, now: Timestamp) -> Result<Timestamp, String> {
        let zone = self.zone()?;
        let today = now.to_zoned(zone.clone()).date();
        let today_at = self.on(today, zone.clone())?;
        if today_at > now {
            return Ok(today_at);
        }
        self.on(today.tomorrow().map_err(|e| e.to_string())?, zone)
    }

    /// Count calendar dates, not elapsed 24-hour periods. A DST transition
    /// changes the interval between two runs but not the chosen wall clock.
    pub fn advance(&self, due: Timestamp, now: Timestamp) -> Result<(Timestamp, Timestamp, u64), String> {
        let zone = self.zone()?;
        let first = due.to_zoned(zone.clone()).date();
        let today = now.to_zoned(zone.clone()).date();
        let days = today.duration_since(first).as_secs().max(0) / 86400;
        let interval = i64::from(self.every_days);
        let mut skip = days / interval;
        let at = |n: i64| -> Result<Timestamp, String> {
            let day = first.checked_add(jiff::Span::new().days(n * interval)).map_err(|e| e.to_string())?;
            self.on(day, zone.clone())
        };
        if skip > 0 && at(skip)? > now {
            skip -= 1;
        }
        Ok((at(skip)?, at(skip + 1)?, skip as u64))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct View {
    pub version: Option<u64>,
    pub schedule: Option<Schedule>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Schedule {
    pub on: bool,
    pub runner: Runner,
    pub calendar: Calendar,
    pub next: Timestamp,
    pub requested: Option<Timestamp>,
    pub active: Option<Run>,
    pub last: Option<Outcome>,
    #[serde(default)]
    pub skipped: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub settings: u64,
    pub due: Timestamp,
    pub started: Timestamp,
    pub until: Timestamp,
    pub accepted: bool,
    #[serde(default)]
    pub revised: u32,
    #[serde(default)]
    pub removed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Completed,
    Cancelled,
    Interrupted,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Outcome {
    pub at: Timestamp,
    pub end: End,
    pub revised: u32,
    pub removed: u32,
}

impl Schedule {
    pub fn new(runner: Runner, calendar: Calendar, now: Timestamp) -> Result<Self, String> {
        runner.validate()?;
        let next = calendar.first(now)?;
        Ok(Self { on: true, runner, calendar, next, requested: None, active: None, last: None, skipped: 0 })
    }
    pub fn live(&self, revision: u64, now: Timestamp) -> Option<&Run> {
        self.active.as_ref().filter(|r| self.on && r.settings == revision && r.until > now)
    }
    pub fn due(&self, now: Timestamp) -> bool {
        self.on && (self.requested.is_some() || self.next <= now)
    }
    pub fn finish(&mut self, end: End, now: Timestamp) {
        if let Some(run) = self.active.take() {
            self.last = Some(Outcome { at: now, end, revised: run.revised, removed: run.removed });
        }
    }
    pub fn start(&mut self, id: String, revision: u64, now: Timestamp) -> Result<(), String> {
        if !self.due(now) || self.live(revision, now).is_some() {
            return Err("Dream is not due or is already running".into());
        }
        let due = if self.next <= now {
            let (due, next, skipped) = self.calendar.advance(self.next, now)?;
            self.next = next;
            self.skipped = self.skipped.saturating_add(skipped);
            due
        } else {
            self.requested.unwrap_or(now)
        };
        self.requested = None;
        self.active = Some(Run {
            id,
            settings: revision,
            due,
            started: now,
            until: now + SignedDuration::from_secs(LEASE_SECONDS),
            accepted: false,
            revised: 0,
            removed: 0,
        });
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Configure { runner: Runner, calendar: Calendar },
    Enable { on: bool },
    Request,
    Cancel,
}

/// User controls are a separate type from the scheduler's and worker's
/// receipts. The account writer checks the sending device on every step.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Update {
    Manage {
        change: Change,
    },
    /// Move the idle worker without changing the schedule or requesting a run.
    Relocate {
        runner: Runner,
    },
    Start {
        settings: u64,
    },
    Accept {
        id: String,
    },
    Renew {
        id: String,
        revised: u32,
        removed: u32,
    },
    Finish {
        id: String,
        revised: u32,
        removed: u32,
        success: bool,
    },
    Expire {
        id: String,
    },
}
