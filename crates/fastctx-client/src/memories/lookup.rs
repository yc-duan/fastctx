//! A foreground agent can browse by subject when it does not know the
//! archive's wording. Explicit browsing also reaches omitted pages. Each scope
//! gets space on every page, including when both use the same numeric IDs.

use fastctx_types::memories::{Book, Entry, Origin, PAGE_ENTRIES, Ranking, Selection};
use jiff::Timestamp;
use std::{fmt::Write, num::NonZeroU32};

struct Page {
    limit: usize,
    skip: u32,
    used: usize,
    text: String,
}

impl Page {
    /// Keep an entry together whenever it fits on a page. A long manual
    /// correction may span pages; each part retains the scope and ID.
    fn take(&mut self, source: &str, mut body: &str) -> bool {
        while !body.is_empty() {
            if self.used > 0 && self.used + source.len() + body.len() > self.limit {
                if self.skip == 0 {
                    return false;
                }
                self.skip -= 1;
                self.used = 0;
            }
            let size = body.floor_char_boundary(self.limit - self.used - source.len());
            if self.skip == 0 {
                self.text.push_str(source);
                self.text.push_str(&body[..size]);
            }
            self.used += source.len() + size;
            body = &body[size..];
        }
        true
    }
}

fn brief(text: &str, limit: usize) -> String {
    let end = text.floor_char_boundary(limit);
    let mut line = text[..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if end < text.len() {
        line.push('…');
    }
    line
}

fn entry_text(entry: &Entry) -> String {
    let mut line = format!("{}\n{}\n", entry.title, entry.text);
    if entry.pinned {
        line.push_str("User revision\n");
    } else if let Some(until) = entry.expires {
        let _ = writeln!(line, "Expires {until}");
    }
    for (at, proof) in entry.evidence.iter().enumerate() {
        let speaker = if proof.user {
            "user"
        } else if proof.origin == Origin::Conversation {
            "assistant"
        } else {
            "source"
        };
        let _ = writeln!(
            line,
            "  [{}] {} · {} · {speaker} {:?}",
            at + 1,
            proof.at.strftime("%Y-%m-%d"),
            proof.source(),
            proof.quote
        );
    }
    line
}

/// Collect compact scores one page at a time. Looking up a handle, browsing
/// titles and reading in date order need no prior reads of topic bodies.
pub(super) async fn ordered<F, Fut>(mut book: Book, needle: &str, fill: &F) -> Result<Book, String>
where
    F: Fn(Book) -> Fut,
    Fut: Future<Output = Result<Book, String>>,
{
    if needle.is_empty() {
        book.entries.sort_unstable_by_key(|e| std::cmp::Reverse((e.changed, e.id)));
        return Ok(book);
    }
    let mut rank = Ranking::new(needle);
    for batch in batches(&book.entries) {
        let page = fill(Book { project: book.project.clone(), entries: batch.to_vec(), ..Book::default() }).await?;
        rank = fastctx_platform::task::blocking(move || {
            for e in &page.entries {
                rank.add(e);
            }
            rank
        })
        .await;
    }
    let mut entries: std::collections::HashMap<_, _> = book.entries.into_iter().map(|e| (e.id, e)).collect();
    book.entries = rank.finish().into_iter().filter_map(|id| entries.remove(&id)).collect();
    Ok(book)
}

pub(super) fn batches(mut entries: &[Entry]) -> impl Iterator<Item = &[Entry]> {
    std::iter::from_fn(move || {
        if entries.is_empty() {
            return None;
        }
        let mut total = 0;
        let mut count = 0;
        for e in entries.iter().take(PAGE_ENTRIES) {
            total += e.resident_bytes();
            if count > 0 && total > 1 << 20 {
                break;
            }
            count += 1;
        }
        let (part, rest) = entries.split_at(count);
        entries = rest;
        Some(part)
    })
}

/// Topic handles, headings and explicit full-text queries use a common
/// bounded output page. Only a full-text search has to visit every body.
pub async fn lookup<F, Fut>(
    first: &Book,
    second: Option<&Book>,
    query: &str,
    number: NonZeroU32,
    short_output: bool,
    fill: F,
) -> Result<String, String>
where
    F: Fn(Book) -> Fut,
    Fut: Future<Output = Result<Book, String>>,
{
    let query = query.trim();
    let selected = Selection::parse(query);
    let needle = match selected {
        Selection::Words(words) if words != "*" => words,
        _ => "",
    };
    let mut result = String::new();
    let mut more = false;
    let now = Timestamp::now();
    // The shortest host cuts off a complete tool answer at 10,000 bytes.
    let bytes = if short_output { 8400 } else { 20000 };
    let has_items = |b: &Book| b.entries.iter().any(|e| e.current(now) && selected.visible(b.project.is_none(), e));
    let both = has_items(first) && second.is_some_and(has_items);
    let limit = if both { bytes / 2 } else { bytes };
    for book in std::iter::once(first).chain(second) {
        let mut page = Page { limit, skip: number.get() - 1, used: 0, text: String::new() };
        let (prefix, label) = match &book.project {
            Some(p) => ("t", format!("project {}", brief(p.name.as_str(), 232))),
            None => ("p", "personal".to_owned()),
        };
        let selected_book = Book {
            project: book.project.clone(),
            entries: book
                .entries
                .iter()
                .filter(|entry| entry.current(now) && selected.visible(book.project.is_none(), entry))
                .cloned()
                .collect(),
            ..Book::default()
        };
        let sorted = ordered(selected_book, needle, &fill).await?;
        if selected.titles() {
            for entry in &sorted.entries {
                if !page.take(&format!("\n#{prefix}{} ", entry.id), &brief(&entry.title, 192)) {
                    more = true;
                    break;
                }
            }
        } else {
            'bodies: for batch in batches(&sorted.entries) {
                let found =
                    fill(Book { project: sorted.project.clone(), entries: batch.to_vec(), ..Book::default() }).await?;
                for entry in found.entries {
                    if !page.take(&format!("\n[{label} #{prefix}{}] ", entry.id), &entry_text(&entry)) {
                        more = true;
                        break 'bodies;
                    }
                }
            }
        }
        if selected.titles() && !page.text.is_empty() {
            let _ = write!(result, "\n[{label}]");
        }
        result.push_str(&page.text);
    }
    if result.is_empty() {
        return Ok(if number.get() > 1 {
            "No more entries on this page.".into()
        } else if selected.titles() {
            "No current memories.".into()
        } else {
            "No matching memories. Omit the search words to browse topic titles.".into()
        });
    }
    if selected.titles() {
        result.push_str("\nRepeat with a quoted ID ('#p42' personal, '#t42' project) and the same project selection.");
    }
    if more {
        let _ = write!(result, "\nMore available. Repeat this search with --page {}.", number.get() + 1);
    }
    Ok(result)
}
