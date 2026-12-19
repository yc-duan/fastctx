//! Convert in place without handing article bodies to a writer. The hub
//! resolves the old digest under the same lock as the new directory.
use super::{
    Entry,
    directory::{DESCRIPTION_CHARS, NAME_CHARS, check_heading},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormatArticle {
    pub id: u64,
    pub stamp: String,
    pub name: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub about_owner: bool,
}

impl Entry {
    pub fn legacy(&self) -> bool {
        self.reference
            .as_ref()
            .map_or_else(|| !self.evidence.is_empty() || self.expires.is_some() || !self.terms.is_empty(), |r| !r.plain)
    }
    pub fn needs_name(&self) -> bool {
        self.title.trim().is_empty() || self.title.chars().count() > NAME_CHARS || self.title.contains(char::is_control)
    }
    pub fn needs_description(&self) -> bool {
        self.description.trim().is_empty()
            || self.description.chars().count() > DESCRIPTION_CHARS
            || self.description.contains(char::is_control)
    }
    pub fn plain(&mut self) {
        self.evidence.clear();
        self.expires = None;
        self.terms.clear();
        if !self.about_owner() {
            self.section.clear();
        }
    }
    pub fn format_article(&mut self, change: FormatArticle) -> Result<(), String> {
        if self.reference.is_some() || self.id != change.id || self.stamp() != change.stamp {
            return Err("the article changed during conversion".into());
        }
        if self.needs_name() {
            self.title = change.name.ok_or("a name is required")?;
        }
        if self.needs_description() {
            self.description = change.description.ok_or("a description is required")?;
        }
        if self.needs_description() {
            return Err("an article needs a concise description".into());
        }
        check_heading(None, &self.title, &self.description)?;
        if change.about_owner {
            self.section = super::OWNER_ARTICLE.into();
        }
        self.plain();
        Ok(())
    }
}
