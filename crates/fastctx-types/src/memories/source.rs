//! The source computer supplies only filtered conversation material.

use super::{Evidence, Position};
use crate::{ResidentId, access::TownId, timeline_pages::TimelinePlace};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cursor {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<TimelinePlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<String>,
    pub excluded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<crate::NoticeId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    pub offset: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub settings: u64,
    pub resident: ResidentId,
    pub project: Option<TownId>,
    pub entered: Timestamp,
    pub position: Position,
    pub running: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    /// A requesting agent's words, never a statement by the user.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requester: bool,
    pub evidence: Evidence,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Batch {
    pub passages: Vec<Passage>,
    pub cursor: Cursor,
    pub more: bool,
    pub input_found: bool,
    pub end_found: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Request {
    Read { target: Target, after: Box<Cursor>, since: Timestamp },
    Inspect { resident: ResidentId, cite: Citation },
}

/// Reference a committed citation by topic and number. The caller cannot
/// substitute an arbitrary text fragment, file path or timeline cursor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Citation {
    pub settings: u64,
    pub project: Option<TownId>,
    pub topic: u64,
    pub stamp: String,
    pub number: u32,
}

impl Request {
    pub fn purpose(&self) -> crate::sync::transfer::Purpose {
        use crate::sync::transfer::Purpose;
        match self {
            Self::Read { .. } | Self::Inspect { .. } => Purpose::Observation,
        }
    }

    pub fn resident(&self) -> &ResidentId {
        match self {
            Self::Read { target, .. } => &target.resident,
            Self::Inspect { resident, .. } => resident,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Told {
    Page { batch: Batch },
    Surroundings { text: String },
}
