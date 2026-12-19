//! The default and per-project organizers share an account but own
//! separate work queues on each participating computer.

use super::{Runner, STATUS, Settings, Stage, Status};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Host {
    #[default]
    Codex,
    Antigravity,
}
impl Host {
    pub fn codex(&self) -> bool {
        *self == Self::Codex
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
        }
    }
}

pub fn status_key(key: &str) -> bool {
    key == STATUS
        || key
            .strip_prefix("worker/")
            .is_some_and(|s| s.len() == 43 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

impl Settings {
    pub fn for_scope(&self, key: &str) -> &Runner {
        if self.import.is_some() {
            return &self.runner;
        }
        self.by_project.get(key).unwrap_or(&self.runner)
    }
    pub fn workers(&self) -> impl Iterator<Item = &Runner> {
        std::iter::once(&self.runner).chain(self.by_project.values().filter(|_| self.import.is_none()))
    }
    pub fn status_key(&self, device: &str) -> String {
        if self.runner.device == device { STATUS.to_owned() } else { format!("worker/{device}") }
    }
}

impl Status {
    pub fn busy(&self) -> bool {
        self.stage == Stage::Running || self.active.is_some() || !self.active_agents.is_empty()
    }
    /// The UI reads one overview. A remote organizer publishes only its own
    /// state and never overwrites the progress of the other machines.
    pub fn include_worker(&mut self, mut other: Self, online: bool) {
        if self.day < other.day {
            self.day = other.day.clone();
            self.requests = 0;
            self.input = 0;
            self.cached = 0;
            self.output = 0;
        }
        if self.day == other.day {
            self.requests = self.requests.saturating_add(other.requests);
            self.input = self.input.saturating_add(other.input);
            self.cached = self.cached.saturating_add(other.cached);
            self.output = self.output.saturating_add(other.output);
        }
        self.recent.append(&mut other.recent);
        self.recent.sort_by_key(|v| std::cmp::Reverse(v.at));
        self.recent.truncate(super::Activity::KEPT);
        self.completed = self.completed.max(other.completed);
        if online {
            self.pending = self.pending.saturating_add(other.pending);
            if other.busy() {
                self.stage = Stage::Running;
                self.active = self.active.take().or(other.active);
                self.active_agents.append(&mut other.active_agents);
            } else if other.problem.is_some() && self.problem.is_none() && !self.busy() {
                self.problem = other.problem;
                self.stage = other.stage;
                self.retry = other.retry;
            }
        }
        self.can_message |= other.can_message;
        self.can_suggest |= other.can_suggest;
    }
}
