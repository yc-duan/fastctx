//! Numbered reads and regular-expression searches operate on the
//! authorized version of each article, regardless of file availability.

use super::{Archive, Book, Entry, Library, Value, json, tools::parse};
use serde::Deserialize;

const PAGE: usize = 28_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lines {
    topic: String,
    start_line: Option<usize>,
    end_line: Option<usize>,
    offset: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    pattern: String,
    #[serde(default)]
    ignore_case: bool,
    #[serde(default)]
    literal: bool,
    #[serde(default)]
    topics: Vec<String>,
    #[serde(default)]
    start: usize,
    #[serde(default)]
    line: usize,
}

impl Archive {
    async fn body(&self, library: &Library, handle: &str, entry: &Entry) -> Result<Entry, String> {
        if entry.reference.is_none() {
            return Ok(entry.clone());
        }
        if let Some(loaded) = self.loaded.get(handle).filter(|body| entry.accepts(body)) {
            return Ok(loaded.clone());
        }
        let personal = handle.starts_with('p');
        let version = if personal { library.books.versioned(None).and_then(|(v, _)| v) } else { self.version };
        let mut page = Book {
            project: if personal { None } else { self.project.clone() },
            entries: vec![entry.clone()],
            ..Book::default()
        };
        library.articles.fill(library, version, &mut page).await?;
        page.entries.pop().filter(|body| entry.accepts(body)).ok_or_else(|| "the article changed".into())
    }

    pub(super) async fn read_lines(&self, library: &Library, input: Value) -> Result<String, String> {
        let q: Lines = parse(input)?;
        let (handle, entry) = self.topics().find(|(name, _)| *name == q.topic).ok_or("unknown topic")?;
        let body = self.body(library, &handle, entry).await?;
        let mut row = self.summary(&handle, &body);
        row["version"] = json!(entry.stamp());
        let first = q.start_line.unwrap_or(1);
        let last = q.end_line.unwrap_or(usize::MAX);
        if first == 0 || first > last {
            return Err("use one-based inclusive line numbers".into());
        }
        let mut text = String::new();
        let mut offset = q.offset.unwrap_or_default();
        let mut left = PAGE;
        for (index, line) in body.text.split('\n').enumerate().skip(first - 1) {
            if index >= last {
                break;
            }
            let rest = line.get(offset..).ok_or("use the offset returned by read")?;
            if left < 40 {
                row["next_line"] = json!(index + 1);
                break;
            }
            let room = (left - 24) / 2;
            let end = rest.floor_char_boundary(room.min(rest.len()));
            let piece = format!("{}\t{}\n", index + 1, &rest[..end]);
            left = left.saturating_sub(serde_json::to_string(&piece).expect("text").len());
            text.push_str(&piece);
            if end < rest.len() {
                row["next_line"] = json!(index + 1);
                row["next_offset"] = json!(offset + end);
                break;
            }
            offset = 0;
        }
        row["numbered"] = json!(text);
        Ok(row.to_string())
    }

    pub(super) async fn find(&self, library: &Library, input: Value) -> Result<String, String> {
        let q: Search = parse(input)?;
        if q.pattern.is_empty() || q.pattern.len() > 4096 {
            return Err("supply a pattern of up to 4096 bytes".into());
        }
        let pattern = if q.literal { regex::escape(&q.pattern) } else { q.pattern };
        let re = regex::RegexBuilder::new(&pattern)
            .size_limit(1 << 20)
            .case_insensitive(q.ignore_case)
            .build()
            .map_err(|e| e.to_string())?;
        let mut rows = Vec::new();
        let mut next = None;
        let mut bytes = 0usize;
        let mut examined = 0usize;
        'articles: for (index, (handle, head)) in self.topics().enumerate().skip(q.start) {
            if !q.topics.is_empty() && !q.topics.contains(&handle) {
                continue;
            }
            if examined >= 2 << 20 || index.saturating_sub(q.start) >= 128 {
                next = Some(json!({"start":index,"line":0}));
                break;
            }
            let entry = self.body(library, &handle, head).await?;
            examined += entry.resident_bytes();
            let header = format!("{} — {}", entry.title, entry.description);
            let start = if index == q.start { q.line } else { 0 };
            for (number, line) in std::iter::once(header.as_str()).chain(entry.text.split('\n')).enumerate().skip(start)
            {
                if let Some(hit) = re.find(line) {
                    let lo = line.floor_char_boundary(hit.start().saturating_sub(320));
                    let hi = line.floor_char_boundary((lo + 1500).min(line.len()));
                    let item = json!({"topic":handle,"line":number,"text":&line[lo..hi],
                        "version":head.stamp(),"partial":lo>0 || hi<line.len()});
                    let size = item.to_string().len() + 1;
                    if bytes + size > PAGE {
                        next = Some(json!({"start":index,"line":number}));
                        break 'articles;
                    }
                    bytes += size;
                    rows.push(item);
                }
            }
        }
        Ok(json!({"matches":rows,"next":next}).to_string())
    }
}
