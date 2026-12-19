//! What the account can see before first use and after an organizing turn.

use crate::access::TownId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intake {
    pub used_classic: bool,
    pub notes: u32,
    pub projects: u32,
    pub plans: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkSource {
    pub project: Option<TownId>,
    pub kind: SourceKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub direct: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Note,
    Plan,
    Conversation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    pub at: Timestamp,
    pub source: WorkSource,
    pub added: u32,
    pub updated: u32,
    pub removed: u32,
    pub topics: Vec<u64>,
}

impl Activity {
    pub const KEPT: usize = 24;
    pub const LINKS: usize = 6;
}
