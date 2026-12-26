//! A bounded reading of the conversation, not of its login or the UI's
//! current window. Request ranges are zero-based and half-open.

use crate::session::ToolStatus;
use crate::timeline_pages::TimelinePlace;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOrder {
    #[default]
    Recent,
    Duration,
    Output,
    Problems,
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    pub range: Option<[u32; 2]>,
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub search: String,
    pub order: ToolOrder,
    pub offset: u32,
    /// A relative page is stable when a new call arrives ahead of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Anchor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub at: i64,
    pub place: TimelinePlace,
    pub value: Option<u64>,
    pub direction: Direction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    At,
    After,
    Before,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub fresh: u64,
    pub read: u64,
    pub write: u64,
    pub output: u64,
}

impl Tokens {
    pub fn input(&self) -> u64 {
        self.fresh.saturating_add(self.read).saturating_add(self.write)
    }

    pub fn add(&mut self, other: Self) {
        self.fresh = self.fresh.saturating_add(other.fresh);
        self.read = self.read.saturating_add(other.read);
        self.write = self.write.saturating_add(other.write);
        self.output = self.output.saturating_add(other.output);
    }
}

/// Minima and maxima preserve short cache drops and context peaks even
/// when thousands of requests have to share a few hundred screen pixels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Band {
    pub range: [u32; 2],
    pub at: [i64; 2],
    pub tokens: Tokens,
    pub input: [u64; 2],
    /// Hundredths of a percent. No input means no cache ratio.
    pub hit: Option<[u16; 2]>,
    pub compactions: u32,
}

/// Sum only measured calls. An unknown duration or return size is not a
/// measured zero. Concurrent calls contribute separately to elapsed_ms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measures {
    pub elapsed_ms: u64,
    pub timed: u32,
    pub text_bytes: u64,
    pub sized: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolGroup {
    pub name: String,
    pub count: u32,
    pub problems: u32,
    #[serde(default)]
    pub measures: Measures,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    pub at: i64,
    pub name: String,
    pub subject: Option<String>,
    pub machine: Option<String>,
    pub status: ToolStatus,
    pub duration_ms: Option<u64>,
    /// UTF-8 text only. Not a token estimate or the size of a media file.
    pub text_bytes: Option<u64>,
    pub place: TimelinePlace,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub requests: u32,
    pub range: [u32; 2],
    pub at: Option<[i64; 2]>,
    pub tokens: Tokens,
    pub latest: Option<Tokens>,
    pub latest_at: Option<i64>,
    pub bands: Vec<Band>,
    /// Full-axis mean input and lowest cache hit per bin, only when zoomed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overview: Vec<(u64, Option<u16>)>,
    pub compactions: u32,
    /// Turn totals or cumulative deltas with no reliable request split.
    pub aggregate: u32,
    /// Unreadable timeline entries. These are never interpreted as zero.
    pub missing: u32,
    /// A previously complete, still-authorized copy awaiting a fresh pull.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub previous_copy: bool,
    pub tools: u32,
    pub filtered: u32,
    pub problems: u32,
    #[serde(default)]
    pub measures: Measures,
    pub groups: Vec<ToolGroup>,
    pub matching: u32,
    pub offset: u32,
    pub calls: Vec<Call>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Reading {
    Preparing { examined: u64 },
    Ready { report: Box<Report> },
    Unsupported,
}
