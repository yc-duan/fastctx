//! Article replacement and consolidation within one selected archive.

use super::Archive;
use crate::memories::evidence;
use fastctx_types::memories::{Category, Entry, TOPIC_BYTES, directory::check_heading};
use jiff::Timestamp;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    topic: Option<String>,
    category: Option<Category>,
    #[serde(alias = "name")]
    title: Option<String>,
    description: Option<String>,
    about_owner: Option<bool>,
    text: Option<String>,
    patch: Option<Patch>,
    #[serde(default)]
    absorb: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    before: String,
    after: String,
}

impl Revision {
    pub(super) fn targets(&self) -> impl Iterator<Item = &str> {
        self.topic.iter().chain(&self.absorb).map(String::as_str)
    }
}

impl Revision {
    fn article(&self, prior: Option<&Entry>) -> Result<String, String> {
        let text = match (&self.text, &self.patch, prior) {
            (Some(s), None, _) => s.clone(),
            (None, None, Some(entry)) => entry.text.clone(),
            (None, Some(p), Some(entry)) if !p.before.is_empty() && entry.text.matches(&p.before).count() == 1 => {
                entry.text.replacen(&p.before, &p.after, 1)
            }
            _ => return Err("supply text, or one patch matching exactly once in the selected article".into()),
        };
        let text = text.trim();
        if text.is_empty() || text.len() > TOPIC_BYTES || evidence::private(text) {
            return Err("use non-sensitive Markdown, up to 512 KiB".into());
        }
        Ok(text.into())
    }
}

impl Archive {
    pub(super) fn writable(&self, name: &str) -> Result<&Entry, String> {
        let heading = self
            .current
            .entries
            .iter()
            .find(|e| self.handle(e.id) == name)
            .ok_or("the topic is outside this archive")?;
        if heading.reference.is_none() {
            return Ok(heading);
        }
        self.loaded
            .get(name)
            .filter(|e| heading.accepts(e))
            .ok_or_else(|| "read the current version of this article".into())
    }

    fn merge(&self, change: &Revision, id: u64) -> Result<Vec<u64>, String> {
        let mut absorbed = Vec::new();
        for handle in &change.absorb {
            let old = self.writable(handle)?;
            if old.id == id || absorbed.contains(&old.id) {
                return Err("merge a different article once".into());
            }
            if self.dream.is_some() && old.supplemental() {
                return Err("this finding is still pending".into());
            }
            absorbed.push(old.id);
        }
        Ok(absorbed)
    }

    pub(super) fn revise(&mut self, change: Revision) -> Result<String, String> {
        let prior = change.topic.as_deref().map(|name| self.writable(name)).transpose()?;
        if self.dream.is_some() && prior.is_none_or(|old| old.supplemental()) {
            return Err("Dream can only consolidate existing articles".into());
        }
        let title = change.title.as_deref().or_else(|| prior.map(|e| e.title.as_str())).unwrap_or_default().trim();
        let description =
            change.description.as_deref().or_else(|| prior.map(|e| e.description.as_str())).unwrap_or_default().trim();
        let about = change.about_owner.unwrap_or_else(|| prior.is_some_and(Entry::about_owner));
        let section = if about {
            if self.project.is_some() {
                return Err("select the personal archive for the owner introduction".into());
            }
            if let Some(other) = self.current.entries.iter().find(|e| {
                e.about_owner() && prior.is_none_or(|old| old.id != e.id) && !change.absorb.contains(&self.handle(e.id))
            }) {
                return Err(format!("revise the existing owner introduction, topic {}", self.handle(other.id)));
            }
            fastctx_types::memories::OWNER_ARTICLE
        } else {
            ""
        };
        check_heading(prior, title, description)?;
        if evidence::private(title) || evidence::private(description) {
            return Err("use non-sensitive labels".into());
        }
        let text = change.article(prior)?;
        let id = prior.map_or(0, |e| e.id);
        let absorbed = self.merge(&change, id)?;
        let changed = Timestamp::now();
        let incoming = Entry {
            id,
            category: change.category.or_else(|| prior.map(|e| e.category)).unwrap_or(Category::Lesson),
            title: title.into(),
            description: description.into(),
            section: section.into(),
            text,
            terms: Vec::new(),
            changed,
            expires: None,
            pinned: false,
            evidence: Vec::new(),
            reference: None,
        };
        let mut next = (*self.current).clone();
        next.entries.retain(|e| !absorbed.contains(&e.id));
        next.remember(incoming)?;
        next.settings = None;
        next.validate(self.key())?;
        // Each edit is an atomic account publication.
        let delta = super::Change::between(&self.original, &next, u64::MAX);
        let size = fastctx_types::json_size(&delta).map_err(|e| e.to_string())?;
        if size + br#"{"changes":}"#.len() > fastctx_types::memories::EDIT_BYTES {
            return Err("This edit exceeds the publication limit. Submit a smaller revision.".into());
        }
        let handle = self.handle(if id == 0 { next.next } else { id });
        for name in change.absorb.iter().chain(std::iter::once(&handle)) {
            self.loaded.remove(name);
        }
        self.current = Arc::new(next);
        Ok(handle)
    }
}
