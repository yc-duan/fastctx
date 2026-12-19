//! The directory and full-text reads share the same continuation. A long
//! human correction can occupy several rows without hiding later matches.

use super::{Archive, Book, Entry, Library, Value, json};
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Read {
    topics: Vec<String>,
    suggestions: bool,
    terms: Vec<String>,
    start: usize,
}

impl Read {
    pub(super) fn checked(mut self) -> Result<Self, String> {
        if self.suggestions && self.full() {
            return Err("read suggestions separately from articles".into());
        }
        if self.terms.iter().any(|t| t.len() > 256 || t.is_empty()) {
            return Err("use search terms of 1 to 256 UTF-8 bytes".into());
        }
        for t in &mut self.terms {
            *t = t.to_lowercase();
        }
        Ok(self)
    }
    fn full(&self) -> bool {
        !self.topics.is_empty() || !self.terms.is_empty()
    }

    fn matches(&self, name: &str, entry: &Entry) -> bool {
        if !self.topics.is_empty() && !self.topics.iter().any(|v| v == name) {
            return false;
        }
        if self.terms.is_empty() {
            return true;
        }
        let body =
            format!("{} {} {} {}", entry.title, entry.description, entry.section, entry.terms.join(" ")).to_lowercase();
        self.terms.iter().any(|s| body.contains(s))
    }
}

/// Reserve room for the handle, escaped title and source. Split at UTF-8
/// boundaries and count the escapes in the JSON, not just the input bytes.
fn part_bytes(text: &str) -> usize {
    const LIMIT: usize = 17_000;
    let mut bytes = 0;
    let mut end = 0;
    for &b in text.as_bytes() {
        bytes += match b {
            b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 8 | 12 => 2,
            b if b < 32 => 6,
            _ => 1,
        };
        if bytes > LIMIT {
            break;
        }
        end += 1;
    }
    text.floor_char_boundary(end)
}

impl Archive {
    /// Body requests are bounded separately from the model's read window.
    pub(super) async fn load_topics(&mut self, library: &Library, query: &Read) -> Result<(), String> {
        if !query.full() {
            return Ok(());
        }
        let mut bytes = 0;
        let mut requests = [Book::default(), Book::default()];
        requests[0].project = self.project.clone();
        for (handle, entry) in self
            .topics()
            .filter(|(k, e)| e.reference.is_some() && !self.loaded.contains_key(k) && query.matches(k, e))
            .take(12)
        {
            // Do not load a megabyte of neighboring topics for a single
            // model page. One long article can still span many replies.
            if bytes > 0 && bytes + entry.resident_bytes() > 32 * 1024 {
                break;
            }
            bytes += entry.resident_bytes();
            let personal = self.project.is_some() && handle.starts_with('p');
            requests[usize::from(personal)].entries.push(entry.clone());
        }
        for (i, mut book) in requests.into_iter().enumerate() {
            if book.entries.is_empty() {
                continue;
            }
            let version = if i == 0 { self.version } else { library.books.versioned(None).and_then(|(v, _)| v) };
            library.articles.fill(library, version, &mut book).await?;
            for entry in book.entries {
                let key = if i == 0 { self.handle(entry.id) } else { format!("p{}", entry.id) };
                self.loaded.insert(key, entry);
            }
        }
        Ok(())
    }

    fn pieces(&self, handle: &str, topic: &Entry) -> Vec<Value> {
        let mut chunks = Vec::new();
        let mut text = topic.text.as_str();
        loop {
            let mut row = self.summary(handle, topic);
            row["version"] = json!(topic.stamp());
            let (part, rest) = text.split_at(part_bytes(text));
            text = rest;
            row["text"] = json!(part);
            let more = !text.is_empty();
            if more || !chunks.is_empty() {
                row["part"] = json!(chunks.len() + 1);
                row["continued"] = json!(more);
            }
            chunks.push(row);
            if !more {
                break;
            }
        }
        chunks
    }

    pub(super) fn read(&mut self, request: Read) -> Result<String, String> {
        if request.suggestions {
            return Ok(self.suggestions(request.start).to_string());
        }
        let mut rows = Vec::new();
        let mut bytes = 0;
        let mut skip = request.start;
        let mut next = None;
        'topics: for (handle, topic) in self.topics().filter(|(k, t)| request.matches(k, t)) {
            let group = if !request.full() {
                vec![self.summary(&handle, topic)]
            } else {
                let item = if topic.reference.is_some() {
                    let Some(item) = self.loaded.get(&handle) else {
                        next = Some(request.start + rows.len());
                        break;
                    };
                    item
                } else {
                    topic
                };
                self.pieces(&handle, item)
            };
            for row in group {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                bytes += row.to_string().len() + 1;
                if bytes > 30_000 || rows.len() >= 80 {
                    if rows.is_empty() {
                        return Err("this topic exceeds the archive read window".into());
                    }
                    next = Some(request.start + rows.len());
                    break 'topics;
                }
                rows.push(row);
            }
        }
        Ok(json!({"topics":rows,"next_start":next}).to_string())
    }
}

impl Archive {
    fn suggestions(&self, start: usize) -> Value {
        let mut rows = Vec::new();
        let mut bytes = 0;
        let mut next = None;
        for item in
            self.received.iter().filter(|r| r.wake.key() == self.key()).flat_map(|r| &r.wake.suggestions).skip(start)
        {
            if bytes >= 16_000 {
                next = Some(start + rows.len());
                break;
            }
            let row = json!({"speaker":"assistant","at":item.at,"text":item.text});
            bytes += row.to_string().len();
            rows.push(row);
        }
        json!({"suggestions":rows,"next_start":next})
    }
}
