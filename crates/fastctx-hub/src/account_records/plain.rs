//! Accept a bounded list of heading repairs. Values other than the
//! headings are recovered locally, including the exact original Markdown.
use super::{memories::Access, storage};
use crate::assets::mirror::topics;
use fastctx_types::memories::{Book, EDIT_BYTES, FormatArticle, KIND, PAGE_ENTRIES};

impl Access<'_> {
    pub(super) fn format_articles(
        &self,
        key: &str,
        book: &mut Book,
        articles: Vec<FormatArticle>,
    ) -> Result<(), String> {
        if articles.is_empty() || articles.len() > PAGE_ENTRIES {
            return Err("choose a page of existing articles".into());
        }
        let mut record = storage::read(&self.slot.path(KIND, key))?;
        record.body = serde_json::Value::Null;
        let mut bytes = 0usize;
        for edit in articles {
            let row = book.entries.iter_mut().find(|e| e.id == edit.id).ok_or("the article was removed")?;
            if !row.legacy() {
                return Err("this article is already in the current format".into());
            }
            if bytes > 0 && bytes.saturating_add(row.resident_bytes()) > EDIT_BYTES {
                return Err("choose a smaller page".into());
            }
            bytes = bytes.saturating_add(row.resident_bytes());
            let mut prior = topics::fetch(&self.hub.assets, self.account, self.opened, &record, row)?;
            prior.format_article(edit)?;
            *row = prior;
        }
        Ok(())
    }
}
