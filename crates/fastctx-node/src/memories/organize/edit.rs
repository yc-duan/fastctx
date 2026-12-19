//! Archive edits are scoped to the current project. Only original passages
//! and verified quotations from existing topics can supply evidence.

use super::Archive;
use crate::memories::evidence;
use fastctx_types::memories::{Category, Entry, Evidence, TOPIC_BYTES};
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    topic: Option<String>,
    category: Option<Category>,
    title: Option<String>,
    description: Option<String>,
    section: Option<String>,
    text: Option<String>,
    patch: Option<Patch>,
    terms: Option<Vec<String>>,
    days: Option<u16>,
    expires_from: Option<u64>,
    #[serde(default)]
    evidence: Vec<Citation>,
    keep_quotes: Option<Vec<usize>>,
    #[serde(default)]
    inherit: Vec<Inheritance>,
    #[serde(default)]
    absorb: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    before: String,
    after: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Citation {
    passage: u64,
    quote: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inheritance {
    topic: String,
    quotes: Vec<usize>,
}

impl Revision {
    pub(super) fn targets(&self) -> impl Iterator<Item = &str> {
        self.topic.iter().chain(&self.absorb).chain(self.inherit.iter().map(|v| &v.topic)).map(String::as_str)
    }
}

fn append(proof: &mut Vec<Evidence>, item: &Evidence) {
    if !proof.contains(item) {
        proof.push(item.clone());
    }
}

fn retain(proof: &mut Vec<Evidence>, article: &Entry, numbers: &[usize]) -> Result<(), String> {
    for number in numbers {
        let cited = number
            .checked_sub(1)
            .and_then(|i| article.evidence.get(i))
            .ok_or("use a citation number printed by read")?;
        append(proof, cited);
    }
    Ok(())
}

fn safe_label(value: &str, bytes: usize) -> bool {
    value.len() <= bytes && !value.chars().any(char::is_control) && !evidence::private(value)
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

    /// Classification alone is never authority to expire a topic. A
    /// separate source can change a location without moving its deadline.
    fn expire(&self, anchor: Option<Timestamp>, prior: Option<&Entry>) -> Result<Option<Timestamp>, String> {
        if self.category.or_else(|| prior.map(|e| e.category)).unwrap_or(Category::Lesson) != Category::Handoff {
            if self.days.unwrap_or(0) != 0 || self.expires_from.is_some() {
                return Err("omit days and expires_from for permanent knowledge".into());
            }
            return Ok(None);
        }
        if self.days.is_none() && self.expires_from.is_none() {
            return Ok(prior.and_then(|old| old.expires));
        }
        let days = self.days.ok_or("supply the number of days for this temporary arrangement")?;
        let start = if self.expires_from.is_some() {
            anchor.ok_or("choose an expiry source among the supplied citations")?
        } else {
            Timestamp::now()
        };
        let until =
            start.checked_add(SignedDuration::from_hours(24 * i64::from(days))).map_err(|_| "invalid expiry")?;
        if until <= Timestamp::now() {
            return Err("this would already have expired; skip stale handoffs".into());
        }
        Ok(Some(until))
    }
}

impl Archive {
    fn cite(&self, citation: &Citation) -> Result<Evidence, String> {
        if let Some(passage) = self.research.citable(citation.passage) {
            return evidence::cite(passage, &citation.quote).ok_or_else(|| "use exact text from the source".into());
        }
        Err("use a passage number from a recent source query".into())
    }

    fn writable(&self, name: &str) -> Result<&Entry, String> {
        let heading = self
            .current
            .entries
            .iter()
            .find(|e| self.handle(e.id) == name)
            .ok_or("the topic is outside this archive")?;
        if !heading.current(Timestamp::now()) {
            return Err("this topic has expired".into());
        }
        if heading.reference.is_none() {
            return Ok(heading);
        }
        self.loaded
            .get(name)
            .filter(|e| heading.accepts(e))
            .ok_or_else(|| "read the current version of this article".into())
    }

    fn merge(&self, change: &Revision, id: u64, proof: &mut Vec<Evidence>) -> Result<Vec<u64>, String> {
        let mut absorbed = Vec::new();
        for handle in &change.absorb {
            let old =
                self.current.entries.iter().find(|e| self.handle(e.id) == *handle).ok_or("missing topic to absorb")?;
            if old.id == id || absorbed.contains(&old.id) {
                return Err("absorb a separate topic once".into());
            }
            let earlier = self.writable(handle)?;
            for p in &earlier.evidence {
                append(proof, p);
            }
            absorbed.push(old.id);
        }
        Ok(absorbed)
    }

    pub(super) fn revise(&mut self, change: Revision) -> Result<String, String> {
        let prior = change.topic.as_deref().map(|name| self.writable(name)).transpose()?;
        let title = change.title.as_deref().or_else(|| prior.map(|e| e.title.as_str())).unwrap_or_default().trim();
        let description =
            change.description.as_deref().or_else(|| prior.map(|e| e.description.as_str())).unwrap_or_default().trim();
        let section =
            change.section.as_deref().or_else(|| prior.map(|e| e.section.as_str())).unwrap_or_default().trim();
        let terms = change.terms.as_deref().or_else(|| prior.map(|e| e.terms.as_slice())).unwrap_or_default();
        if title.is_empty()
            || !safe_label(title, 300)
            || !safe_label(description, 1536)
            || !safe_label(section, 120)
            || terms.len() > 12
            || terms.iter().any(|t| !safe_label(t, 160))
        {
            return Err("use a title, a concise description and up to twelve search terms".into());
        }
        let text = change.article(prior)?;
        let id = prior.map_or(0, |e| e.id);
        let mut proof = Vec::new();
        let mut anchor = None;
        for citation in &change.evidence {
            let original = self.cite(citation)?;
            if change.expires_from == Some(citation.passage) {
                anchor = Some(original.at);
            }
            append(&mut proof, &original);
        }
        if let Some(numbers) = &change.keep_quotes {
            if !numbers.is_empty() {
                retain(&mut proof, prior.ok_or("only an existing topic has earlier quotes")?, numbers)?;
            }
        } else if let Some(old) = prior {
            for p in &old.evidence {
                append(&mut proof, p);
            }
        }
        for inherited in &change.inherit {
            if inherited.quotes.is_empty() {
                return Err("select original citations by number".into());
            }
            retain(&mut proof, self.writable(&inherited.topic)?, &inherited.quotes)?;
        }
        let absorbed = self.merge(&change, id, &mut proof)?;
        let changed = Timestamp::now();
        let expires = change.expire(anchor, prior)?;
        let incoming = Entry {
            id,
            category: change.category.or_else(|| prior.map(|e| e.category)).unwrap_or(Category::Lesson),
            title: title.into(),
            description: description.into(),
            section: section.into(),
            text,
            terms: terms.to_vec(),
            changed,
            expires,
            pinned: false,
            evidence: proof,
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
