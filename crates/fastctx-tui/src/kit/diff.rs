//! A change to a file, read as a unified diff: each row under the number of
//! its line before and after, a mark saying whether it was added or taken
//! out, hunks set apart. The rows come as text a host wrote (`@@ -a,b +c,d
//! @@`, then `+`, `-` and unmarked lines), or as the rows the World keeps
//! of what it wrote itself.

use fastctx_types::run_facts::DiffLine;
pub use fastctx_types::run_facts::DiffLineKind as Kind;
use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::text;

pub struct DiffRow {
    pub kind: Kind,
    /// Its line's number before the change and after it, where it has one.
    pub before: Option<u64>,
    pub after: Option<u64>,
    pub text: String,
}

/// The rows of a diff written as text.
pub fn parse(diff: &str) -> Vec<DiffRow> {
    let mut rows: Vec<_> = fastctx_types::session::patch::lines(diff)
        .map(|row| DiffRow {
            kind: row.kind,
            before: row.before,
            after: row.after,
            text: row.raw.strip_prefix(['+', '-', ' ']).unwrap_or(row.raw).to_string(),
        })
        .collect();
    // A hunk's mark above the first rows says nothing: the file's start.
    if rows.first().is_some_and(|row| row.kind == Kind::Hunk) {
        rows.remove(0);
    }
    rows
}

/// The rows the World keeps of a change it wrote.
pub fn kept(lines: &[DiffLine]) -> Vec<DiffRow> {
    let mut rows: Vec<DiffRow> = lines
        .iter()
        .map(|line| DiffRow { kind: line.kind, before: line.before, after: line.after, text: line.text.clone() })
        .collect();
    if rows.first().is_some_and(|row| row.kind == Kind::Hunk) {
        rows.remove(0);
    }
    rows
}

/// How many rows were added and how many taken out.
pub fn counted(rows: &[DiffRow]) -> (usize, usize) {
    let of = |kind: Kind| rows.iter().filter(|row| row.kind == kind).count();
    (of(Kind::Added), of(Kind::Removed))
}

/// The rows as lines `width` cells wide: the two numbers, the mark, the
/// text, cut at the width.
pub fn lines(ctx: &Ctx, rows: &[DiffRow], width: usize) -> Vec<Line<'static>> {
    let look = &ctx.look;
    let digits =
        |pick: fn(&DiffRow) -> Option<u64>| rows.iter().filter_map(pick).max().map_or(0, |most| most.to_string().len());
    let (before, after) = (digits(|row| row.before), digits(|row| row.after));
    let number = |number: Option<u64>, digits: usize| match number {
        Some(number) => format!("{number:>digits$}"),
        None => " ".repeat(digits),
    };
    let gutter = if before + after == 0 { 0 } else { before + after + 3 };
    rows.iter()
        .map(|row| {
            if row.kind == Kind::Hunk {
                return Line::from(Span::styled(format!("{}…", " ".repeat(gutter)), look.text(Role::Faint)));
            }
            let (mark, role) = match row.kind {
                Kind::Added => ("+", Role::Alive),
                Kind::Removed => ("-", Role::Wrong),
                _ => (" ", Role::Muted),
            };
            let mut spans = Vec::new();
            if gutter > 0 {
                let numbers = format!("{} {}  ", number(row.before, before), number(row.after, after));
                spans.push(Span::styled(numbers, look.text(Role::Faint)));
            }
            spans.push(Span::styled(format!("{mark} "), look.text(role)));
            let room = width.saturating_sub(gutter + 2);
            let shown = text::fit(&row.text.replace('\t', "    "), room);
            spans.push(Span::styled(shown, look.text(role)));
            Line::from(spans)
        })
        .collect()
}
