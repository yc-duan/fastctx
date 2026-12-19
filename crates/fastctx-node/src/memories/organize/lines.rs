//! One-based, inclusive ranges refer to the same pre-edit text. Exact
//! replacements remain available when an article has no convenient lines.
use serde::Deserialize;
use serde_json::{Value, json};
use std::ops::Range;

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Edit {
    Lines(Lines),
    Exact(Exact),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lines {
    start: usize,
    end: usize,
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exact {
    before: String,
    after: String,
}

fn starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

fn interval(text: &str, rows: &[usize], start: usize, end: usize) -> Result<Range<usize>, String> {
    if start == 0 || end < start || end > rows.len() {
        return Err(format!("lines {start}–{end} are outside 1–{}", rows.len()));
    }
    Ok(rows[start - 1]..rows.get(end).map_or(text.len(), |next| next - 1))
}

pub(super) fn apply(text: &str, changes: Vec<Edit>) -> Result<(String, Vec<Value>), String> {
    if changes.is_empty() {
        return Err("supply one or more edits".into());
    }
    let rows = starts(text);
    let mut patches = Vec::new();
    for (i, change) in changes.into_iter().enumerate() {
        let (span, after) = match change {
            Edit::Lines(Lines { start, end, text: mut replacement }) => {
                let mut span = interval(text, &rows, start, end)?;
                if replacement.is_empty() && span.end < text.len() {
                    span.end += 1;
                } else if span.end < text.len() && replacement.ends_with('\n') {
                    replacement.pop();
                }
                (span, replacement)
            }
            Edit::Exact(Exact { before, after }) => {
                let first = text.find(&before);
                if before.is_empty() || first.is_none() || first != text.rfind(&before) {
                    return Err(format!("edit {} needs one exact, nonempty match", i + 1));
                }
                let left = first.expect("one match");
                (left..left + before.len(), after)
            }
        };
        patches.push((span, after, i + 1));
    }
    patches.sort_by_key(|(span, _, _)| span.start);
    let mut result = String::new();
    let mut ranges = Vec::new();
    let mut from = 0;
    for (span, after, index) in patches {
        if span.start < from {
            return Err(format!("edit {index} overlaps another edit"));
        }
        let first = rows.partition_point(|v| *v <= span.start);
        let last = rows.partition_point(|v| *v <= span.end.saturating_sub(1)).max(first);
        ranges.push(json!([first, last]));
        result.push_str(&text[from..span.start]);
        result.push_str(&after);
        from = span.end;
    }
    result.push_str(&text[from..]);
    Ok((result, ranges))
}
