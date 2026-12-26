//! Use the current item index, not raw host files or the login ledger.
//! A revision belongs to exactly one stream, holding period, and source.

use super::Book;
use fastctx_content::{
    Content, State, StreamKey,
    v2::{Kind as _, Library, Timeline, ViewChange},
};
use fastctx_types::ipc::Failure;

const ITEMS: u32 = 512;
const BYTES: u32 = 2 << 20;

pub enum Source {
    Assets { library: Library, scope: String, replica: bool },
    Local { content: Content, stream: StreamKey },
}

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}

impl Source {
    pub fn assets(held: &crate::timeline_copy::Copy, replica: bool) -> Self {
        Self::Assets { library: held.library().clone(), scope: held.scope().to_owned(), replica }
    }

    pub(super) fn key(&self) -> String {
        match self {
            Self::Assets { scope, .. } => format!("assets/{scope}"),
            Self::Local { stream, .. } => format!("local/{}", stream.scope),
        }
    }

    pub(super) fn turn_totals(&self) -> bool {
        let scope = match self {
            Self::Assets { scope, .. } => scope,
            Self::Local { stream, .. } => &stream.scope,
        };
        scope.rsplit('/').next().is_some_and(|id| id.starts_with("antigravity-"))
    }

    /// A pulling replica can retain the last full holding. Never report
    /// an isolated recent window as the entire conversation.
    pub(super) fn complete(&self) -> Result<Option<bool>, Failure> {
        let Self::Assets { library, scope, replica } = self else { return Ok(Some(true)) };
        let current = if *replica {
            let Some(current) = library.complete_copy(scope).map_err(failure)? else { return Ok(None) };
            current
        } else {
            true
        };
        let coverage = library.coverage(scope, Timeline::STREAM).map_err(failure)?;
        let whole = coverage.is_empty()
            || coverage.iter().any(|c| c.high.is_none() && c.low.0.is_empty() && c.low.1.is_empty());
        Ok(whole.then_some(current))
    }

    pub(super) fn same_era(&self, through: u64) -> Result<bool, Failure> {
        let Self::Assets { library, scope, .. } = self else { return Ok(true) };
        let now = library.view_revision(scope, Timeline::STREAM).map_err(failure)?;
        Ok(now.is_some_and(|r| {
            fastctx_content::v2::view_sequence(r, 0) == fastctx_content::v2::view_sequence(through, 0)
        }))
    }

    pub(super) fn advance(&self, book: &mut Book) -> Result<bool, Failure> {
        match self {
            Self::Assets { library, scope, .. } => {
                if book.through == 0 {
                    let Some(revision) = library.view_revision(scope, Timeline::STREAM).map_err(failure)? else {
                        return Err(failure("the conversation's timeline is no longer held"));
                    };
                    book.through = fastctx_content::v2::view_sequence(revision, 0);
                }
                let read =
                    library.view_changes(scope, Timeline::STREAM, book.through, ITEMS, BYTES).map_err(failure)?;
                let Some(read) = read else {
                    *book = Book { turn_totals: self.turn_totals(), ..Book::default() };
                    return Ok(true);
                };
                for change in read.changes {
                    match change {
                        ViewChange::Is(entry) => book.apply(entry.item, entry.order, Some(&entry.body)),
                        ViewChange::Gone { item } => book.apply(item, Vec::new(), None),
                    }
                }
                book.through = read.through;
                Ok(read.more)
            }
            Self::Local { content, stream } => {
                if book.through == 0 || book.older.is_some() {
                    // Start at the live index, not a replay of every replaced
                    // row. Keep the first page's watermark: subsequent changes
                    // to any page are applied before the report is published.
                    use fastctx_content::Anchor;
                    let anchor = book.older.take().map_or(Anchor::Latest, Anchor::Before);
                    let page = content.page(stream, &anchor, ITEMS, BYTES).map_err(failure)?;
                    if book.through == 0 {
                        book.through = page.through;
                    }
                    book.older = page.older;
                    for entry in page.items {
                        book.apply(entry.item, entry.order, Some(&entry.body));
                    }
                    return Ok(book.older.is_some() || page.through != book.through);
                }
                let Some(read) = content.changes(stream, book.through, ITEMS, BYTES).map_err(failure)? else {
                    *book = Book { turn_totals: self.turn_totals(), ..Book::default() };
                    return Ok(true);
                };
                for change in read.changes {
                    let record = change.record;
                    match record.state {
                        State::Is { body, .. } => book.apply(record.item, record.order, Some(&body)),
                        State::Gone => book.apply(record.item, Vec::new(), None),
                    }
                }
                book.through = read.through;
                Ok(read.more)
            }
        }
    }
}
