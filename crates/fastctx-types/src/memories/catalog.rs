//! A directory keeps a version of each topic, without requiring its prose.
//! A detached entry can only be filled by the exact body the directory named.

use super::{Book, Entry, revision::identity};
use crate::ResidentId;
use serde::{Deserialize, Serialize};

/// The existing record transport bounds an individual edit. A collection
/// can contain many such edits; its own bound applies only to the directory.
pub const INDEX_BYTES: usize = 6 << 20;
pub const PAGE_ENTRIES: usize = 64;
pub const TOPIC_BYTES: usize = crate::history::MAX_DOCUMENT_BYTES;
pub fn topic_key(collection: &str, id: u64) -> String {
    format!("topic/{collection}/{id}")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    pub digest: String,
    pub text_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_title_hash: Option<String>,
    /// Version marker for legacy body conversion. Empty compatibility
    /// fields below keep older directory readers working during rollout.
    #[serde(default)]
    pub plain: bool,
    pub sources: Vec<ResidentId>,
    pub user: bool,
    pub bytes: usize,
}

impl Entry {
    pub fn text_hash(&self) -> String {
        self.reference.as_ref().map_or_else(|| identity(&self.text), |r| r.text_hash.clone())
    }

    pub(super) fn title_hash(&self) -> String {
        self.reference.as_ref().and_then(|r| r.full_title_hash.clone()).unwrap_or_else(|| identity(&self.title))
    }

    pub fn from_deleted(&self, deleted: impl Fn(&ResidentId) -> bool) -> bool {
        if let Some(body) = &self.reference {
            body.sources.iter().any(deleted)
        } else {
            self.evidence.iter().any(|e| e.address.as_ref().is_some_and(|a| deleted(&a.resident)))
        }
    }

    pub fn resident_bytes(&self) -> usize {
        self.reference.as_ref().map_or_else(|| self.text.len(), |r| r.bytes)
    }

    pub fn heading(&self) -> Self {
        // Pending notes are short, and the archivist must receive their
        // original words even before it decides which topics to open.
        if self.reference.is_some() || self.supplemental() {
            return self.clone();
        }
        let digest = self.stamp();
        let bytes = serde_json::to_vec(self).expect("a topic serializes").len();
        let reference = Reference {
            digest,
            text_hash: self.text_hash(),
            full_title_hash: (self.title.len() > 600).then(|| identity(&self.title)),
            plain: self.evidence.is_empty() && self.expires.is_none() && self.terms.is_empty(),
            sources: Vec::new(),
            user: false,
            bytes,
        };
        Self {
            id: self.id,
            title: self.title[..self.title.floor_char_boundary(600)].to_owned(),
            description: self.description.clone(),
            section: self.section.clone(),
            terms: self.terms.clone(),
            changed: self.changed,
            expires: self.expires,
            category: self.category,
            pinned: self.pinned,
            text: String::new(),
            evidence: Vec::new(),
            reference: Some(reference),
        }
    }

    pub fn accepts(&self, entry: &Entry) -> bool {
        entry.reference.is_none() && self.id == entry.id && self.stamp() == entry.stamp()
    }
}

impl Book {
    pub fn directory(&self) -> Self {
        Self {
            project: self.project.clone(),
            settings: self.settings,
            cleared: self.cleared,
            next: self.next,
            entries: self.entries.iter().map(Entry::heading).collect(),
        }
    }
    /// Validate a bounded reply and populate only previously detached bodies.
    pub fn fill_page(
        &mut self,
        version: u64,
        requested: &[u64],
        response: crate::account_records::Response,
    ) -> Result<(), String> {
        let crate::account_records::Response::Read { record: Some(record) } = response else {
            return Err("the topic directory changed; refresh and try again".into());
        };
        if record.metadata.version != version
            || record.metadata.kind != super::KIND
            || record.metadata.key != self.key()
            || record.metadata.deleted
        {
            return Err("this reply belongs to a different memory collection".into());
        }
        let contents: Vec<Entry> = serde_json::from_value(record.body).map_err(|e| e.to_string())?;
        if contents.is_empty() || contents.len() > requested.len() {
            return Err("the hub returned an incomplete topic page".into());
        }
        for (id, entry) in requested.iter().zip(contents) {
            let known = self.entries.iter_mut().find(|e| e.id == *id).ok_or("unknown memory entry")?;
            if known.reference.is_none() || !known.accepts(&entry) {
                return Err("the article is no longer current".into());
            }
            *known = entry;
        }
        Ok(())
    }

    pub fn request_page(&self, version: u64, ids: &[u64]) -> crate::account_records::Request {
        crate::account_records::Request::MemoryPage {
            key: self.key().into(),
            version,
            ids: ids.to_vec(),
            known: Vec::new(),
        }
    }

    pub fn missing(&self) -> Vec<u64> {
        self.entries.iter().filter(|e| e.reference.is_some()).map(|e| e.id).take(PAGE_ENTRIES).collect()
    }

    pub fn find(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
}

/// Explicit edits from the owner travel independently of the rest of the directory.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Manual {
    Format {
        settings: u64,
        articles: Vec<super::FormatArticle>,
    },
    File {
        edit: super::FileEdit,
    },
    Save {
        id: Option<u64>,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        text: String,
    },
    Delete {
        id: u64,
    },
    Clear,
}
