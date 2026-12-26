//! Personal memories. Each account owns its settings and one collection
//! per project incarnation. Acknowledgements are stored separately so an
//! unchanged archive is never retransmitted just to advance the reader.

mod activity;
mod assignment;
pub use assignment::{Handoff, Host, Station, status_key};
mod archive;
mod catalog;
mod plain;
pub use plain::FormatArticle;
pub mod dialogue;
pub use activity::{Activity, Intake, SourceKind, WorkSource};
pub mod directory;
mod document;
pub mod dream;
pub use catalog::{INDEX_BYTES, Manual, PAGE_ENTRIES, Reference, TOPIC_BYTES, topic_key};
pub use document::{FileEdit, OWNER_ARTICLE};
pub mod problems;
mod ranking;
pub use ranking::Ranking;
mod selection;
pub use selection::Selection;
pub mod source;
pub use archive::{
    Change, Checkpoint, Origin, Position, Progress, TOOL_BYTES, TOOLS, archive_tools, progress_key, scope_key,
};
mod revision;

use crate::{Address, MachineName, TownName, access::TownId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Folder {
    Current,
    Personal,
}

pub const KIND: &str = "memories";
pub const SETTINGS: &str = "settings";
pub const STATUS: &str = "status";
pub const PERSONAL: &str = "personal";
/// Maximum JSON payload of a single write or progress shard.
pub const EDIT_BYTES: usize = 2 * 1024 * 1024;
pub const PRIVATE_UPGRADE: &str = "Update Fastctx on the client, hub and target computer to open a private chat.";
pub const UPGRADE: &str = "update the hub and the computer running the agent to use automatic memory";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runner {
    #[serde(default, skip_serializing_if = "Host::codex")]
    pub host: Host,
    /// When the selected login is not on a private computer, its machine
    /// only runs the host. The account's own computer retains the records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Box<Handoff>>,
    /// A membership identity, stable through a rename but not reenrollment.
    pub device: String,
    pub machine: MachineName,
    pub dir: PathBuf,
    /// None chooses an available model from the official host's catalog.
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub on: bool,
    pub runner: Runner,
    /// A project's immutable ID survives rename and changes on recreation.
    #[serde(default)]
    pub by_project: BTreeMap<String, Runner>,
    /// Only new activity schedules work. Research has its own source checks.
    pub since: Timestamp,
    /// Required by beta.33 hubs at the account-record boundary only.
    #[serde(default = "compat_daily", rename = "daily")]
    pub legacy_allowance: u16,
    pub requested: Option<Timestamp>,
    /// The owner elected to import pre-existing classic notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import: Option<Timestamp>,
}

pub fn compat_daily() -> u16 {
    120
}

impl Runner {
    pub fn validate(&self) -> Result<(), String> {
        if self.device.is_empty() || self.dir.as_os_str().is_empty() {
            return Err("choose a workbench login".into());
        }
        if let Some(via) = &self.via
            && (self.device.len() != 43
                || via.grant.is_some() && !self.host.codex()
                || via.keeper.as_ref().is_some_and(|k| k.device.len() != 43 || k.device == self.device))
        {
            return Err("invalid workbench assignment".into());
        }
        if self.model.as_ref().is_some_and(|m| !model_id(m)) {
            return Err("choose a valid model ID for the selected workbench login".into());
        }
        if self.effort.as_ref().is_some_and(|effort| {
            effort.is_empty() || effort.len() > 32 || !effort.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        }) {
            return Err("choose a reasoning effort offered by the selected model".into());
        }
        Ok(())
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        self.runner.validate()?;
        for (key, runner) in &self.by_project {
            crate::access::TownId::try_from(key.clone()).map_err(|_| "invalid memory project")?;
            runner.validate()?;
        }
        Ok(())
    }
}

/// Model IDs are opaque provider names. The executing app-server checks
/// availability and capabilities against its own catalog before use.
pub fn model_id(model: &str) -> bool {
    !model.is_empty() && model.len() <= 512 && !model.contains(|c: char| c.is_control() || c.is_whitespace())
}

/// Hubs and executors through beta.34 accept only these IDs.
pub fn legacy_model(model: &str) -> bool {
    model.strip_prefix("gpt-").is_some_and(|id| id.starts_with(|c: char| c.is_ascii_digit()))
        && model.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    #[serde(alias = "limited")]
    Ready,
    Running,
    Waiting,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub settings: u64,
    pub stage: Stage,
    pub at: Option<Timestamp>,
    pub completed: Option<Timestamp>,
    pub requested: Option<Timestamp>,
    pub retry: Option<Timestamp>,
    pub problem: Option<String>,
    /// Stop automatic retries after persistent failures. A new assignment
    /// or an explicit retry starts a fresh series, even on another device.
    #[serde(alias = "failed_turns")]
    pub failures: u8,
    pub day: String,
    pub input: u64,
    pub cached: u64,
    /// Requests reported by the host. Steering can interrupt an in-flight
    /// response before the host counts it.
    pub requests: u32,
    pub import: Option<Timestamp>,
    pub output: u64,
    pub model: Option<String>,
    pub changed: u32,
    pub pending: u32,
    /// Only stable references belong here. Titles and evidence are read under current permissions.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<Activity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<WorkSource>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub active_agents: Vec<WorkSource>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub can_message: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub can_suggest: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work: Option<dialogue::Work>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub import_complete: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub awaiting_completion: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: TownId,
    pub name: TownName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Preference,
    Decision,
    Lesson,
    Handoff,
}

/// A passage in transit, also decoded when validating a legacy article digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<Address>,
    #[serde(default)]
    pub origin: Origin,
    pub turn: Option<String>,
    /// Stable timeline identity. The source relocates it after late merges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<crate::timeline_pages::TimelinePlace>,
    pub at: Timestamp,
    pub user: bool,
    pub quote: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub category: Category,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    /// Only the hub can replace a body by a versioned reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<Reference>,
    pub text: String,
    /// Alternative names and concise retrieval cues, not a second summary.
    pub terms: Vec<String>,
    pub changed: Timestamp,
    pub expires: Option<Timestamp>,
    /// Whether the latest revision came from its owner (wire name from beta.33).
    pub pinned: bool,
    pub evidence: Vec<Evidence>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub project: Option<Project>,
    /// The settings revision that authorized an automatic publication.
    /// Manual edits clear this field.
    pub settings: Option<u64>,
    pub entries: Vec<Entry>,
    pub cleared: Option<Timestamp>,
    pub next: u64,
}

impl Book {
    pub fn key(&self) -> &str {
        self.project.as_ref().map_or(PERSONAL, |p| p.id.as_str())
    }

    pub fn validate(&self, key: &str) -> Result<(), String> {
        if key != self.key() {
            return Err("this memory belongs to another project".into());
        }
        let mut ids = std::collections::HashSet::new();
        for e in &self.entries {
            if e.id == 0
                || e.id > self.next
                || !ids.insert(e.id)
                || e.title.trim().is_empty()
                || (e.reference.is_none() && e.text.trim().is_empty())
                || (e.reference.is_some() && (!e.text.is_empty() || !e.evidence.is_empty()))
            {
                return Err("a memory needs a unique id, a title and text".into());
            }
        }
        if crate::json_size(&self.directory()).map_err(|e| e.to_string())? > INDEX_BYTES {
            return Err("this collection is full; export it or remove old memories before continuing".into());
        }
        Ok(())
    }
}

/// Commands offered to a signed-in user. The frontends never publish model
/// output or request arbitrary changes to provenance or extraction cursors.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Overview,
    Dream {
        expected: Option<u64>,
        change: dream::Change,
    },
    Logins,
    Directory {
        key: String,
    },
    Dialogue {
        key: String,
    },
    Tell {
        key: String,
        expected: u64,
        id: String,
        text: String,
    },
    Page {
        key: String,
        ids: Vec<u64>,
        version: u64,
    },
    ProjectRunner {
        expected: u64,
        project: String,
        runner: Option<Runner>,
    },
    Configure {
        expected: Option<u64>,
        runner: Runner,
    },
    Enable {
        expected: u64,
        on: bool,
    },
    Run {
        expected: u64,
    },
    Migrate {
        runner: Runner,
    },
    Save {
        key: String,
        expected: Option<u64>,
        id: Option<u64>,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        text: String,
    },
    Delete {
        key: String,
        expected: u64,
        id: u64,
    },
    Clear {
        key: String,
        expected: u64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Collection {
    pub key: String,
    pub version: Option<u64>,
    pub project: Option<Project>,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Summary {
    pub key: String,
    pub version: u64,
    pub at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Overview {
    #[serde(default)]
    pub routing: bool,
    pub projects: Vec<Project>,
    pub version: Option<u64>,
    pub settings: Option<Settings>,
    pub status: Option<Status>,
    pub collections: Vec<Summary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dream: Option<dream::View>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dialogues: Vec<Summary>,
    #[serde(default)]
    pub intake: Option<Intake>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Choice {
    pub runner: Runner,
    pub name: Option<String>,
    pub models: Vec<String>,
    #[serde(default)]
    pub efforts: BTreeMap<String, Vec<String>>,
}

impl Choice {
    /// A cold login may have no model snapshot yet. Its host always
    /// validates the concrete selection again before starting the task.
    pub fn select(self, model: Option<String>, effort: Option<String>) -> Result<Runner, String> {
        if let Some(model) = &model {
            if !self.models.is_empty() && !self.models.contains(model) {
                return Err("the selected workbench login does not offer that model".into());
            }
            if let Some(level) = &effort
                && self.efforts.get(model).is_some_and(|all| !all.contains(level))
            {
                return Err("the selected model does not offer that reasoning effort".into());
            }
        }
        let runner = Runner { model, effort, ..self.runner };
        runner.validate()?;
        Ok(runner)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Answer {
    Logins { choices: Vec<Choice> },
    Overview { view: Box<Overview> },
    Collection { collection: Collection },
    Dialogue { key: String, dialogue: dialogue::Dialogue },
    Saved,
}
