//! Read a single file's host patch without inventing a position for an
//! unnumbered hunk. A row inside a hunk may itself look like a file header.

use super::Change;
use crate::run_facts::DiffLineKind as Kind;

impl Change {
    /// Lines added and removed, excluding the file names in a unified diff.
    pub fn line_counts(&self) -> (usize, usize) {
        let (mut added, mut removed) = (0, 0);
        for row in lines(&self.diff) {
            match row.kind {
                Kind::Added => added += 1,
                Kind::Removed => removed += 1,
                _ => {}
            }
        }
        (added, removed)
    }
}

pub struct Row<'a> {
    pub kind: Kind,
    pub before: Option<u64>,
    pub after: Option<u64>,
    /// Original line including its mark or hunk heading.
    pub raw: &'a str,
}

fn advance(at: &mut Option<u64>) -> Option<u64> {
    let n = (*at)?;
    *at = n.checked_add(1);
    Some(n)
}

fn start(range: &str, sign: char) -> Option<u64> {
    range.strip_prefix(sign)?.split(',').next()?.parse().ok().filter(|n| *n > 0)
}

/// Host patches can also be just removed and added text, without headers.
pub fn lines(diff: &str) -> impl Iterator<Item = Row<'_>> {
    let (mut before, mut after) = (None, None);
    let mut header = diff.starts_with("@@") || diff.contains("\n@@");
    diff.lines().filter_map(move |raw| {
        if let Some(head) = raw.strip_prefix("@@") {
            header = false;
            let mut words = head.split_whitespace();
            (before, after) = match (words.next(), words.next(), words.next()) {
                (Some(left), Some(right), Some("@@")) => (start(left, '-'), start(right, '+')),
                _ => (None, None),
            };
            return Some(Row { kind: Kind::Hunk, before: None, after: None, raw });
        }
        if raw.starts_with('\\')
            || header
                && (raw.starts_with("--- ")
                    || raw.starts_with("+++ ")
                    || raw.starts_with("diff ")
                    || raw.starts_with("index "))
        {
            return None;
        }
        let (kind, old, new) = match raw.as_bytes().first() {
            Some(b'+') => (Kind::Added, None, advance(&mut after)),
            Some(b'-') => (Kind::Removed, advance(&mut before), None),
            _ => (Kind::Context, advance(&mut before), advance(&mut after)),
        };
        Some(Row { kind, before: old, after: new, raw })
    })
}
