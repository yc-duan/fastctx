//! Human corrections and evidence-preserving changes to a collection.
use super::{Book, Category, Entry};
use jiff::Timestamp;
use sha2::{Digest, Sha256};

/// Active topics must distinguish decimal points, case and operators.
/// A broader fingerprint is used only for suppression after a deletion.
pub(super) fn identity(text: &str) -> String {
    format!("raw:{:x}", Sha256::digest(text.trim().as_bytes()))
}

fn suppressed(text: &str) -> String {
    let mut normalized = String::new();
    for word in text.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        normalized.extend(word.chars().flat_map(char::to_lowercase));
    }
    format!("words:{:x}", Sha256::digest(normalized.as_bytes()))
}

// Honor existing removals even when their broader fingerprint is ambiguous.
fn legacy_suppression(text: &str) -> String {
    let words: String = text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    format!("{:x}", Sha256::digest(words.as_bytes()))
}

impl Book {
    fn excluded(&self, text: &str) -> bool {
        if self.forgotten.is_empty() {
            return false;
        }
        self.forgotten.contains(&suppressed(text))
            || (self.forgotten.iter().any(|id| id.len() == 64) && self.forgotten.contains(&legacy_suppression(text)))
    }

    fn reserve(&mut self) -> Result<u64, String> {
        self.next = self.next.checked_add(1).ok_or("no more memory ids")?;
        Ok(self.next)
    }

    pub fn add_note(&mut self, mut note: Entry) -> Result<bool, String> {
        let body = identity(&note.text);
        if self.excluded(&note.text) || self.entries.iter().any(|e| e.text_hash() == body) {
            return Ok(false);
        }
        if !note.supplemental() {
            return Err("an agent note needs its original source".into());
        }
        note.id = self.reserve()?;
        self.settings = None;
        self.entries.push(note);
        Ok(true)
    }

    /// A lost receipt can bring the same manual addition back with a
    /// different expected version. Only an exact owner-written match
    /// is already satisfied. An automatic entry still needs pinning.
    pub fn already_pinned(&self, id: Option<u64>, title: &str, text: &str) -> bool {
        let key = identity(text);
        let heading = identity(title);
        self.entries
            .iter()
            .any(|e| e.pinned && id.is_none_or(|id| e.id == id) && e.text_hash() == key && e.title_hash() == heading)
    }

    pub fn save(&mut self, id: Option<u64>, title: String, text: String, now: Timestamp) -> Result<(), String> {
        let title = title.trim().to_owned();
        let text = text.trim().to_owned();
        if title.is_empty() || text.is_empty() {
            return Err("a memory needs both a title and text".into());
        }
        self.settings = None;
        let id = match id {
            Some(id) => {
                self.delete(id)?;
                id
            }
            None => self.reserve()?,
        };
        self.entries.push(Entry {
            id,
            title,
            description: String::new(),
            section: String::new(),
            reference: None,
            text,
            category: Category::Preference,
            changed: now,
            pinned: true,
            evidence: Vec::new(),
            expires: None,
            terms: Vec::new(),
        });
        Ok(())
    }

    pub fn delete(&mut self, id: u64) -> Result<(), String> {
        let i = self.entries.iter().position(|e| e.id == id).ok_or("this memory was removed")?;
        if self.entries[i].reference.is_some() {
            return Err("open the topic before removing its contents".into());
        }
        let prior = self.entries.remove(i);
        self.settings = None;
        for mark in [suppressed(&prior.title), suppressed(&prior.text)]
            .into_iter()
            .chain(prior.evidence.iter().map(|e| suppressed(&e.quote)))
        {
            if !self.forgotten.contains(&mark) {
                self.forgotten.push(mark);
            }
        }
        Ok(())
    }

    pub fn clear(&mut self, now: Timestamp) {
        self.settings = None;
        self.cleared = Some(now);
        self.entries.clear();
        self.forgotten.clear();
    }

    /// Entries corrected while the organizer was running win. Source time
    /// takes precedence over arrival order across computers.
    pub fn remember(&mut self, mut incoming: Entry) -> Result<bool, String> {
        let title = identity(&incoming.title);
        let body = identity(&incoming.text);
        if incoming.evidence.is_empty()
            || self.excluded(&incoming.title)
            || self.excluded(&incoming.text)
            || incoming.evidence.iter().any(|e| self.excluded(&e.quote))
        {
            return Ok(false);
        }
        let same = self.entries.iter().position(|e| e.title_hash() == title || e.text_hash() == body);
        let index = if incoming.id == 0 {
            same
        } else {
            let Some(i) = self.entries.iter().position(|e| e.id == incoming.id) else { return Ok(false) };
            if same.is_some_and(|other| other != i) {
                return Ok(false);
            }
            Some(i)
        };
        incoming.pinned = false;
        if let Some(i) = index {
            let old = &self.entries[i];
            if old.pinned || old.changed > incoming.changed {
                return Ok(false);
            }
            if old.has_user_evidence() && !incoming.has_user_evidence() {
                return Ok(false);
            }
            incoming.id = old.id;
            if old.accepts(&incoming) {
                return Ok(false);
            }
            self.entries[i] = incoming;
        } else {
            incoming.id = self.reserve()?;
            self.entries.push(incoming);
        }
        Ok(true)
    }
}
