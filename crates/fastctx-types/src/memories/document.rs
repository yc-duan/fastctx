//! Resolve the prior Markdown article under the account writer.

use super::{Book, Category, Entry, TOPIC_BYTES, directory::check_heading};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// A reserved existing metadata field keeps earlier topic readers and
/// content digests compatible when they encounter the personal introduction.
pub const OWNER_ARTICLE: &str = "fastctx:owner-introduction";

impl Entry {
    pub fn about_owner(&self) -> bool {
        self.section == OWNER_ARTICLE
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileEdit {
    pub settings: u64,
    pub id: Option<u64>,
    pub before: Option<String>,
    pub name: String,
    pub description: String,
    pub text: String,
    #[serde(default)]
    pub about_owner: bool,
}

impl FileEdit {
    pub fn validate(&self, prior: Option<&Entry>) -> Result<(), String> {
        if self.name.trim().is_empty() || self.text.trim().is_empty() || self.text.len() > TOPIC_BYTES {
            return Err("a memory needs a name and nonempty Markdown up to 512 KiB".into());
        }
        check_heading(prior, &self.name, &self.description)
    }
}

impl Book {
    pub fn edit_file(&mut self, edit: FileEdit, now: Timestamp) -> Result<(), String> {
        let prior = edit.id.and_then(|id| self.entries.iter().find(|e| e.id == id));
        if edit.id.is_some() != prior.is_some()
            || prior.map(Entry::stamp) != edit.before
            || prior.is_some_and(|e| e.reference.is_some() || e.about_owner() != edit.about_owner)
        {
            return Err("the original article has changed".into());
        }
        edit.validate(prior)?;
        if edit.about_owner
            && (self.project.is_some() || self.entries.iter().any(|e| e.about_owner() && Some(e.id) != edit.id))
        {
            return Err("revise the existing introduction in the personal archive".into());
        }
        let mut entry = prior.cloned().unwrap_or_else(|| Entry {
            id: 0,
            category: if edit.about_owner { Category::Preference } else { Category::Lesson },
            title: String::new(),
            description: String::new(),
            section: if edit.about_owner { OWNER_ARTICLE.to_owned() } else { String::new() },
            reference: None,
            text: String::new(),
            terms: Vec::new(),
            changed: now,
            expires: None,
            pinned: false,
            evidence: Vec::new(),
        });
        entry.plain();
        entry.title = edit.name;
        entry.description = edit.description;
        entry.text = edit.text;
        entry.changed = now;
        self.settings = None;
        if let Some(id) = edit.id {
            let stored = self.entries.iter_mut().find(|e| e.id == id).ok_or("this memory was removed")?;
            *stored = entry;
        } else {
            self.remember(entry)?;
        }
        Ok(())
    }
}
