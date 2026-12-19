//! Account-owned JSON records. Revisions survive deletion, preventing stale writes
//! from succeeding after a key is deleted and created again.

pub mod words;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AccountName, MachineName};

pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// Live records of one kind: a listing answers with the metadata of each, well
/// under 1 KiB apiece, in one answer of at most 16 MiB.
pub const MAX_KIND_KEYS: usize = 16 * 1024;

/// Computers opt in to metadata hints for these kinds by record or by listing.
pub fn selective(kind: &str) -> bool {
    matches!(kind, crate::plan::KIND | crate::placement::KIND | crate::skills::KIND | crate::background::BRIEF)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Metadata {
    pub kind: String,
    pub key: String,
    pub version: u64,
    /// Omitted when this reader may not know the writing machine. Stored records always contain it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<MachineName>,
    pub at: Timestamp,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub metadata: Metadata,
    /// A deleted record has a null body. A live JSON null is distinct by metadata.
    pub body: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Request {
    /// A bounded page of already-published plan cards for the conversation view.
    BriefPage {
        owner: crate::Address,
        before: Option<u64>,
    },
    /// Plans not yet covered by a card. A single-key read checks a pending
    /// revision immediately before it goes to the selected Codex login.
    SummaryWork {
        settings: u64,
        after: Option<String>,
        only: Option<crate::ResidentId>,
    },
    /// First-use summary, evaluated under the account writer without reading note bodies.
    MemoryIntake {
        /// Some requests a page of active conversation note metadata.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notes_after: Option<String>,
    },
    /// Read a bounded set of topic bodies from one committed directory.
    MemoryPage {
        key: String,
        version: u64,
        ids: Vec<u64>,
        /// Matching immutable bodies can be confirmed by their headings.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        known: Vec<String>,
    },
    FilePage {
        after: Option<crate::NoticeId>,
    },
    /// Release one local pin after the last inheriting conversation is gone.
    ReleaseFile {
        original: crate::storage::Original,
        reference: crate::storage::Use,
    },
    /// A plan covered by a listing watch. This read does not subscribe to a second stream.
    ReadOnce {
        kind: String,
        key: String,
    },
    Read {
        kind: String,
        key: String,
    },
    List {
        kind: String,
    },
    /// `expected == None` requires a key with no revision. A deleted key still
    /// has a revision, which must be supplied explicitly to recreate it.
    Write {
        kind: String,
        key: String,
        expected: Option<u64>,
        body: Value,
    },
    Delete {
        kind: String,
        key: String,
        /// None records a tombstone only if this key has never been written.
        expected: Option<u64>,
    },
}

impl Request {
    pub fn purpose(&self) -> crate::sync::transfer::Purpose {
        use crate::sync::transfer::Purpose;
        match self {
            Self::SummaryWork { .. }
            | Self::BriefPage { .. }
            | Self::MemoryIntake { .. }
            | Self::ReadOnce { .. }
            | Self::Read { .. }
            | Self::List { .. }
            | Self::MemoryPage { .. }
            | Self::FilePage { .. } => Purpose::Observation,
            Self::Write { .. } | Self::Delete { .. } | Self::ReleaseFile { .. } => Purpose::AssetSync,
        }
    }

    pub fn kind(&self) -> &str {
        match self {
            Self::SummaryWork { .. } | Self::BriefPage { .. } => crate::background::BRIEF,
            Self::MemoryIntake { .. } | Self::MemoryPage { .. } => crate::memories::KIND,
            Self::FilePage { .. } | Self::ReleaseFile { .. } => crate::storage::FILE_KIND,
            Self::ReadOnce { kind, .. }
            | Self::Read { kind, .. }
            | Self::List { kind }
            | Self::Write { kind, .. }
            | Self::Delete { kind, .. } => kind,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        validate_kind(self.kind())?;
        if let Self::ReadOnce { kind, .. } = self
            && kind != crate::plan::KIND
            && !crate::background::private_kind(kind)
        {
            return Err("only plan and background reads can opt out of a per-record subscription".into());
        }
        let key = match self {
            Self::BriefPage { before, .. } => {
                if before.is_some_and(|n| n == 0 || n > i64::MAX as u64) {
                    return Err("invalid continuation for plan cards".into());
                }
                return Ok(());
            }
            Self::SummaryWork { after, only, .. } => {
                if after.as_ref().is_some_and(|s| s.len() > 256 || only.is_some()) {
                    return Err("invalid continuation for plan summaries".into());
                }
                return Ok(());
            }
            Self::MemoryPage { key, ids, known, .. } => {
                if !crate::memories::scope_key(key)
                    || ids.is_empty()
                    || ids.len() > crate::memories::PAGE_ENTRIES
                    || ids.contains(&0)
                    || (!known.is_empty()
                        && (known.len() != ids.len()
                            || known.iter().any(|d| {
                                !d.is_empty() && (d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()))
                            })))
                {
                    return Err("invalid topic selection".into());
                }
                key
            }
            Self::ReadOnce { key, .. }
            | Self::Read { key, .. }
            | Self::Write { key, .. }
            | Self::Delete { key, .. } => key,
            Self::MemoryIntake { notes_after } if notes_after.as_ref().is_some_and(|s| s.len() > 2048) => {
                return Err("invalid continuation for classic notes".into());
            }
            Self::MemoryIntake { .. } | Self::List { .. } | Self::FilePage { .. } | Self::ReleaseFile { .. } => {
                return Ok(());
            }
        };
        if key.is_empty() || key.len() > 256 || key.chars().any(char::is_control) {
            return Err(words::KEY.into());
        }
        if let Self::Write { body, .. } = self {
            let size = crate::json_size(body).map_err(|error| error.to_string())?;
            let limit = if self.kind() == crate::history::RECORD_KIND {
                let stored: crate::history::stored::Stored =
                    serde_json::from_value(body.clone()).map_err(|error| error.to_string())?;
                stored.validate()?;
                crate::history::MAX_DOCUMENT_BYTES * 6 + 16 * 1024
            } else if self.kind() == crate::skills::KIND || self.kind() == crate::skills::INDEX_KIND {
                crate::skill_files::ENCODED_LIMIT
            } else if self.kind() == crate::memories::KIND {
                crate::memories::EDIT_BYTES
            } else if self.kind() == crate::storage::KIND {
                crate::storage::POLICY_BYTES
            } else if self.kind() == crate::plan::KIND {
                crate::plan::MAX_KEPT_BYTES + 16 * 1024
            } else {
                MAX_BODY_BYTES
            };
            if size > limit {
                return Err(words::body_limit(size, limit));
            }
        }
        Ok(())
    }
}

pub fn validate_kind(kind: &str) -> Result<(), String> {
    if kind.is_empty()
        || kind.len() > 32
        || !kind.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
    {
        return Err(words::KIND.into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Response {
    BriefPage {
        page: crate::background::brief::Page,
    },
    MemoryIntake {
        intake: crate::memories::Intake,
    },
    FilePage {
        page: crate::storage::Page,
    },
    Released,
    Read {
        record: Option<Record>,
    },
    Listed {
        entries: Vec<Metadata>,
    },
    Written {
        metadata: Metadata,
    },
    /// No body is returned: the caller must read before choosing another write.
    Conflict {
        current: Option<Metadata>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Changed {
    pub account: AccountName,
    pub metadata: Metadata,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Watched {
    /// A paginated directory must be read from its first page. Sending
    /// every filename here would duplicate a potentially large listing.
    Reload,
    /// A fresh authoritative listing, including after a reconnect or missed hints.
    Current {
        entries: Vec<Metadata>,
    },
    Changed {
        metadata: Metadata,
    },
}

impl Watched {
    pub fn watch_purpose(&self) -> crate::sync::transfer::Purpose {
        use crate::sync::transfer::Purpose;
        match self {
            Self::Current { .. } | Self::Changed { .. } | Self::Reload => Purpose::Observation,
        }
    }
}
