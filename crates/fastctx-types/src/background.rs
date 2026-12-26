//! Independent permissions for private background tasks. A setting never
//! confers access to another task's inputs, tools or saved results.

use crate::{
    Address, NoticeId,
    goals::runtime::Verdict,
    memories::{Choice, Runner},
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub mod brief;

/// The host builds its own prompt and tool policy. A caller cannot supply
/// executable paths, MCP configuration or arbitrary host instructions.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "task", rename_all = "snake_case")]
pub enum Job {
    Organize { project: bool, migrating: bool },
    Headings,
    Dream,
    Summary { illustrate: bool },
    Drawing,
    Review { cause: crate::goals::runtime::ReviewCause },
}
impl Job {
    pub fn purpose(self) -> &'static str {
        match self {
            Self::Organize { .. } | Self::Headings => "organize_memories",
            Self::Dream => "dream",
            Self::Review { .. } => Role::Goal.purpose(),
            Self::Summary { .. } | Self::Drawing => Role::Plan.purpose(),
        }
    }

    pub fn archive(self) -> Option<bool> {
        match self {
            Self::Organize { .. } => Some(false),
            Self::Dream => Some(true),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Execution {
    pub runner: Runner,
    pub job: Job,
    pub opened: Timestamp,
}
pub mod film;

pub const SETTINGS: &str = "codex_tasks";
pub const BRIEF: &str = "plan_brief";
pub const WORK_PAGE: usize = 256;
pub const REVIEW: &str = "goal_review";
/// A derived read of the selected reviewer, without login or model details.
pub const REVIEW_TARGET: &str = "review-at";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReviewTarget {
    pub machine: crate::MachineName,
    pub version: u64,
}
pub const UPGRADE: &str = "update the hub and the selected workbench computer to use background tasks";

pub fn private_kind(kind: &str) -> bool {
    matches!(kind, SETTINGS | BRIEF | REVIEW)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Plan,
    Goal,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Goal => "goal",
        }
    }

    pub fn purpose(self) -> &'static str {
        match self {
            Self::Plan => "summarize_plan",
            Self::Goal => "review_goal",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub runner: Runner,
    pub on: bool,
    pub since: Timestamp,
    /// Plan summaries only. Older settings included illustrations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub illustrate: Option<bool>,
}

impl Settings {
    pub fn illustrated(&self) -> bool {
        self.illustrate.unwrap_or(true)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct View {
    pub version: Option<u64>,
    pub settings: Option<Settings>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    View {
        role: Role,
    },
    Logins,
    Configure {
        role: Role,
        expected: Option<u64>,
        runner: Runner,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        illustrate: Option<bool>,
    },
    Enable {
        role: Role,
        expected: u64,
        on: bool,
    },
    BriefPage {
        owner: Address,
        before: u64,
    },
    Brief {
        owner: Address,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Answer {
    View { view: View },
    Logins { choices: Vec<Choice> },
    Saved,
    Brief { result: Option<brief::Publication> },
    BriefPage { page: brief::Page },
}

/// Only the conversation's computer can request a review. The target reads
/// the authoritative goal and compares its pending work before every use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judgment {
    pub request: NoticeId,
    pub settings: u64,
    pub materials: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub owner: Address,
    pub request: NoticeId,
    pub settings: u64,
    pub verdict: Verdict,
}
