//! Account storage preferences. Device keys are stable across renames.
//! File bodies never appear in these records.

use crate::{AccountName, HubName, MachineName, ResidentId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const KIND: &str = "storage";
pub const KEY: &str = "preferences";
pub const FILE_KIND: &str = "stored-file";
/// Device selections and individual pins travel together in one revision.
pub const POLICY_BYTES: usize = 1 << 20;

/// A pin identifies the entire stable conversation scope, including its
/// birthplace. The same resident name can occur on another computer.
pub fn history_key(scope: &str) -> String {
    use base64::Engine as _;
    use sha2::{Digest as _, Sha256};
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&Sha256::digest(scope.as_bytes())[..16])
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Files {
    /// Keep on the sending computer if it belongs to the account.
    #[default]
    Sender,
    /// Use the selected storage computer on every device.
    Designated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum History {
    #[default]
    OnDemand,
    Recent {
        days: u16,
    },
    All,
}

impl History {
    pub fn includes(self, last_active_ms: Option<i64>, now_ms: i64) -> bool {
        match self {
            Self::All => true,
            Self::Recent { days } => {
                last_active_ms.is_some_and(|at| now_ms.saturating_sub(at) < i64::from(days) * 86_400_000)
            }
            Self::OnDemand => false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub files: Files,
    pub computer: Option<String>,
    /// One account-owned computer may always follow the entire readable history.
    pub archive: Option<String>,
    pub history: History,
    pub devices: BTreeMap<String, History>,
    /// Full conversations kept in addition to the device's ordinary selection.
    pub pinned: BTreeMap<String, BTreeSet<String>>,
    /// Only inactive conversation replicas are eligible. Age is measured
    /// since the last known activity. Selected history always stays.
    pub cache_days: Option<u16>,
    pub cache_mib: Option<u64>,
}

impl Policy {
    pub fn history_on(&self, device: &str) -> History {
        if self.archive.as_deref() == Some(device) {
            History::All
        } else {
            self.devices.get(device).copied().unwrap_or(self.history)
        }
    }

    pub fn follows(&self, device: &str, scope: &str, active: Option<i64>, now: i64) -> bool {
        self.pinned.get(device).is_some_and(|kept| kept.contains(&history_key(scope)))
            || self.history_on(device).includes(active, now)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self
            .devices
            .values()
            .chain([&self.history])
            .any(|history| matches!(history, History::Recent { days } if !matches!(*days, 3 | 7 | 30 | 90)))
        {
            return Err("recent conversations can cover 3, 7, 30 or 90 days".into());
        }
        if self
            .pinned
            .values()
            .flatten()
            .any(|key| key.len() != 22 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        {
            return Err("invalid history selection".into());
        }
        if self.cache_mib == Some(0) || self.cache_days == Some(0) {
            return Err("choose a positive cache limit or leave it unset".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: MachineName,
    pub online: bool,
    pub here: bool,
    pub computer: bool,
    pub direct: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub hub: HubName,
    pub network: crate::access::HubId,
    pub account: AccountName,
    pub version: Option<u64>,
    pub policy: Policy,
    pub devices: Vec<Device>,
    pub default_computer: Option<String>,
    pub supported: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action")]
pub enum Request {
    Settings,
    Transfer { transfer: Box<Transfer> },
    Files { after: Option<crate::NoticeId> },
    File { id: crate::NoticeId },
    Keep { id: crate::NoticeId, expected: u64, kept: bool },
    Delete { id: crate::NoticeId, expected: u64 },
    Save { expected: Option<u64>, policy: Policy },
}

impl Request {
    pub fn purpose(&self) -> crate::sync::transfer::Purpose {
        use crate::sync::transfer::Purpose;
        match self {
            Self::Settings | Self::Files { .. } | Self::File { .. } => Purpose::Observation,
            Self::Transfer { .. } | Self::Keep { .. } | Self::Delete { .. } | Self::Save { .. } => Purpose::AssetSync,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum Answer {
    Settings { view: Box<View> },
    Files { page: Page },
    Changed { entry: Option<Box<Entry>> },
    Attached { attachment: Box<crate::attachments::Attachment>, composer: Option<Box<crate::composer::Updated>> },
}

/// Actual route of the original upload, independent of subsequent moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Received {
    #[default]
    Local,
    Direct,
    Relay,
}

/// An account incarnation and immutable file identity. Neither a rename
/// nor moving the original changes what a message refers to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Original {
    pub account: crate::access::HubAccount,
    pub opened: i64,
    pub id: crate::NoticeId,
}

/// A file sent to its storage computer rather than its conversation host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub home: MachineName,
    pub target: crate::attachments::UploadTarget,
    pub file: crate::attachments::UploadFile,
    pub operation: String,
    pub composer: Option<crate::composer::UploadScope>,
}

/// The uploader is the author of the draft even if storage is elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub sender: MachineName,
    pub original: Original,
}

/// One independent use of an original. Forks on the same conversation
/// machine are covered by that machine's existing reverse pin index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    pub conversation: crate::Address,
    pub attachment: crate::NoticeId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub original: Original,
    pub file: crate::attachments::UploadFile,
    pub computer: String,
    pub name: MachineName,
    pub created: jiff::Timestamp,
    pub kept: bool,
    #[serde(default)]
    pub received: Received,
    pub first: Use,
    pub uses: Vec<Use>,
}

impl File {
    pub fn check(&self, origin: &Original) -> Result<(), String> {
        if self.original != *origin {
            return Err("the file belongs to another account or identity".into());
        }
        let Some(digest) = self.original.id.as_str().strip_prefix("file-") else {
            return Err("invalid storage identifier".into());
        };
        if digest.is_empty()
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
            || self.file.sha256.len() != 64
            || !self.file.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("invalid storage identity or digest".into());
        }
        let mut unique = BTreeSet::new();
        if self.uses.iter().any(|u| !unique.insert(&u.attachment)) {
            return Err("duplicate use of a stored file".into());
        }
        if !self.kept && self.uses.is_empty() {
            return Err("a file needs a conversation or an explicit keep".into());
        }
        Ok(())
    }
}

/// Revision and controller are returned together so a confirmation cannot
/// delete a file somebody else has since used in another conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub version: u64,
    pub file: File,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub entries: Vec<Entry>,
    pub after: Option<crate::NoticeId>,
}

impl File {
    /// For an explicit download from the account library. The storage
    /// computer resolves the path from its own verified receipt.
    pub fn download(&self) -> crate::attachments::Attachment {
        let reference = self.uses.first().unwrap_or(&self.first);
        crate::attachments::Attachment {
            original: Some(Box::new(self.original.clone())),
            id: reference.attachment.clone(),
            owner: crate::Address { machine: self.name.clone(), resident: reference.conversation.resident.clone() },
            conversation: Some(Box::new(reference.conversation.clone())),
            town: None,
            path: String::new(),
            file: self.file.clone(),
        }
    }
}

/// The target computer pulls a move from the current holder. Reusing an
/// original registers a new reference, with no file stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    pub computer: String,
    pub id: crate::NoticeId,
    pub expected: u64,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Move,
    Attach {
        home: MachineName,
        target: Box<crate::attachments::UploadTarget>,
        operation: String,
        composer: Option<crate::composer::UploadScope>,
    },
}

/// A conversation confirmed by the replicated directory. No job folders
/// or unfinished upload reservations enter this list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    /// Stable within a network even when a computer is renamed.
    pub key: String,
    pub resident: ResidentId,
    pub machine: MachineName,
    pub agent: crate::AgentName,
    pub title: String,
    pub project: Option<crate::TownName>,
    pub archived: bool,
    pub active_ms: i64,
    pub local: bool,
    /// At least one timeline page is available here.
    pub readable: bool,
    pub bytes: u64,
    /// A cache candidate. Clearing always checks live ownership again.
    pub cached: Option<crate::data::CopyHeld>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub entries: Vec<Conversation>,
    pub after: Option<String>,
}
