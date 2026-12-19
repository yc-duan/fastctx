//! Stable provenance and compact, version-checked archive changes.

use super::{Book, Entry, Evidence, PERSONAL, Project};
use crate::{ResidentId, access::TownId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const TOOLS: [&str; 13] = [
    "read",
    "revise",
    "remove",
    "reply",
    "browse",
    "run",
    "select_archive",
    "complete_migration",
    "write",
    "edit",
    "batch",
    "rg",
    "pending",
];

pub fn archive_tools(dream: bool) -> &'static [&'static str] {
    if dream { &["read", "remove", "run", "select_archive", "write", "edit", "batch", "rg"] } else { &TOOLS }
}

pub const TOOL_BYTES: usize = 512 * 1024 + 16 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Origin {
    #[default]
    Conversation,
    Plan {
        version: u64,
    },
    History {
        name: String,
        version: String,
    },
    Note,
}

impl Evidence {
    pub fn source(&self) -> String {
        let mut place = self.address.as_ref().map(|a| a.tag()).unwrap_or_default();
        match &self.origin {
            Origin::Conversation => {
                if let Some(turn) = &self.turn {
                    place.push_str(&format!(" turn {turn}"));
                }
            }
            Origin::History { name, version } => place.push_str(&format!(" {name} ({version})")),
            Origin::Plan { version } => place.push_str(&format!(" plan v{version}")),
            Origin::Note => place.push_str(" agent note"),
        }
        place.trim().to_string()
    }
}

impl Entry {
    pub fn stamp(&self) -> String {
        if let Some(reference) = &self.reference {
            return reference.digest.clone();
        }
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(serde_json::to_vec(self).expect("memory serializes")))
    }
    pub fn supplemental(&self) -> bool {
        !self.pinned && matches!(self.evidence.as_slice(),[e] if e.origin==Origin::Note && e.quote==self.text)
    }
}

/// Only the changed topics cross the network. The enclosing account record
/// provides ordering, conflict detection and one durable commit.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Change {
    pub settings: u64,
    pub project: Option<Project>,
    pub put: Vec<Entry>,
    pub remove: Vec<u64>,
    pub next: u64,
}

impl Change {
    pub fn between(old: &Book, new: &Book, settings: u64) -> Self {
        let before = old.entries.iter().map(|e| (e.id, e)).collect::<BTreeMap<_, _>>();
        let ids = new.entries.iter().map(|e| e.id).collect::<BTreeSet<_>>();
        Self {
            settings,
            project: new.project.clone(),
            next: new.next,
            put: new.entries.iter().filter(|e| before.get(&e.id).copied() != Some(*e)).cloned().collect(),
            remove: old.entries.iter().filter(|e| !ids.contains(&e.id)).map(|e| e.id).collect(),
        }
    }
    pub fn empty(&self) -> bool {
        self.put.is_empty() && self.remove.is_empty()
    }
    pub fn apply(self, book: &mut Book) -> Result<(), String> {
        if book.project.as_ref().map(|p| &p.id) != self.project.as_ref().map(|p| &p.id) || self.next < book.next {
            return Err("the memory collection changed".into());
        }
        let mut old = book.entries.iter().map(|e| (e.id, e)).collect::<BTreeMap<_, _>>();
        let mut changed = BTreeSet::new();
        for id in &self.remove {
            if old.remove(id).is_none() || !changed.insert(*id) {
                return Err("the selected memory has already been removed".into());
            }
        }
        for item in &self.put {
            if item.pinned
                || item.reference.is_some()
                || !changed.insert(item.id)
                || (item.id <= book.next && !old.contains_key(&item.id))
            {
                return Err("a memory was removed or corrected".into());
            }
        }
        book.entries.retain(|e| !changed.contains(&e.id));
        book.entries.extend(self.put);
        book.entries.sort_by_key(|e| e.id);
        book.settings = Some(self.settings);
        book.next = self.next;
        book.project = self.project;
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Position {
    pub input: Option<crate::NoticeId>,
    pub ended: Option<String>,
    pub plan: Option<u64>,
}

/// A checkpoint is text-free. Unfinished long pages retain the next place
/// and intra-message offset. Project switches begin a new reading.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Checkpoint {
    pub project: Option<TownId>,
    pub entered: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<Timestamp>,
    pub position: Position,
    pub cursor: super::source::Cursor,
    pub document_offset: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imported: Option<String>,
}

pub fn scope_key(key: &str) -> bool {
    key == PERSONAL
        || (!matches!(key, super::SETTINGS | super::STATUS)
            && !key.starts_with("progress/")
            && TownId::try_from(key.to_owned()).is_ok())
}

pub fn progress_key(key: &str) -> bool {
    key.strip_prefix("progress/").is_some_and(|n| n.len() == 2 && n.bytes().all(|c| c.is_ascii_hexdigit()))
}

/// Distribute a large account across a bounded number of independently
/// versioned records. Keys are opaque so a directory carries no subjects.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub settings: u64,
    pub positions: BTreeMap<String, Checkpoint>,
}

impl Progress {
    pub fn key(name: &str) -> (String, String) {
        use sha2::{Digest, Sha256};
        let digest = format!("{:x}", Sha256::digest(name.as_bytes()));
        (format!("progress/{}", &digest[..2]), digest)
    }

    pub fn conversation(id: &ResidentId) -> String {
        format!("chat/{id}")
    }
}
