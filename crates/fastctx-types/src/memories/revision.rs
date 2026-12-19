//! Article creation, replacement and removal in a collection.
use super::{Book, Category, Entry};
use jiff::Timestamp;
use sha2::{Digest, Sha256};

/// Active topics must distinguish decimal points, case and operators.
pub(super) fn identity(text: &str) -> String {
    format!("raw:{:x}", Sha256::digest(text.trim().as_bytes()))
}

impl Book {
    fn reserve(&mut self) -> Result<u64, String> {
        self.next = self.next.checked_add(1).ok_or("no more memory ids")?;
        Ok(self.next)
    }

    /// A lost receipt can bring the same manual addition back with a
    /// different expected version. Only an exact owner-written match
    /// is already satisfied. An automatic entry still needs pinning.
    pub fn already_pinned(&self, id: Option<u64>, title: &str, description: Option<&str>, text: &str) -> bool {
        let key = identity(text);
        let heading = identity(title);
        self.entries.iter().any(|e| {
            e.pinned
                && id.is_none_or(|id| e.id == id)
                && e.text_hash() == key
                && e.title_hash() == heading
                && description.is_none_or(|d| e.description == d.trim())
        })
    }

    pub fn save(
        &mut self,
        id: Option<u64>,
        title: String,
        description: Option<String>,
        text: String,
        now: Timestamp,
    ) -> Result<(), String> {
        let title = title.trim().to_owned();
        let text = text.trim().to_owned();
        if title.is_empty() || text.is_empty() {
            return Err("a memory needs both a title and text".into());
        }
        self.settings = None;
        let prior = id.and_then(|id| self.entries.iter().find(|e| e.id == id));
        let description = description
            .map(|value| value.trim().to_owned())
            .unwrap_or_else(|| prior.map(|e| e.description.clone()).unwrap_or_default());
        let section = prior.map(|e| e.section.clone()).unwrap_or_default();
        super::directory::check_heading(prior, &title, &description)?;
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
            description,
            section,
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
        self.entries.remove(i);
        self.settings = None;
        Ok(())
    }

    pub fn clear(&mut self, now: Timestamp) {
        self.settings = None;
        self.cleared = Some(now);
        self.entries.clear();
    }

    /// An explicit id names the only article this edit may replace.
    /// The ledger checks its expected version against concurrent human edits.
    pub fn remember(&mut self, mut incoming: Entry) -> Result<(), String> {
        incoming.pinned = false;
        if incoming.id == 0 {
            incoming.id = self.reserve()?;
            self.entries.push(incoming);
        } else {
            let old = self.entries.iter_mut().find(|e| e.id == incoming.id).ok_or("this article has been removed")?;
            *old = incoming;
        }
        Ok(())
    }
}
