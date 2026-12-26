//! Media is decoded at the file. A model receives a bounded page, never a
//! request to open a path on the computer running its agent.

use serde::{Deserialize, Serialize};
use serde_json::Number;

pub const TOOL: &str = "read_media";
pub const PREPARE: &str = "prepare_media";

/// A file for an official Codex tool. Only the current thread's own
/// generated pictures can be addressed without a machine or receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reference {
    Source { source: Source },
    Picture { turn: String, item: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prepared {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub preview: Option<String>,
}

/// A path belongs to the specified machine. Only the conversation home
/// turns an attachment id into a receipt for the machine holding the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    File { machine: crate::access::Written, path: String },
    Attachment { id: crate::NoticeId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Input {
    File { path: String },
    Upload { receipt: Box<crate::attachments::Attachment> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modality {
    Frames,
    Audio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Resolution {
    Quality(Quality),
    Pixels(u16),
    Exact { width: u16, height: u16 },
}

/// Times are in seconds from the start of the recording. An empty list of
/// modalities requests metadata alone. A cursor continues this same selection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub start: Option<Number>,
    pub end: Option<Number>,
    pub fps: Option<Number>,
    pub resolution: Option<Resolution>,
    pub modalities: Option<Vec<Modality>>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub timestamp_us: u64,
    pub jpeg: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub duration_us: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub source_fps: Option<Number>,
    pub has_audio: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_accepts_audio: Option<bool>,
    pub window_us: [u64; 2],
    pub frames: Vec<Frame>,
    pub wav: Option<String>,
    pub next_cursor: Option<String>,
}
