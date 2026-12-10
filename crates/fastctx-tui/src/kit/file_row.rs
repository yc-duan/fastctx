//! A file's line in a list of files changed: a letter for how it was
//! changed, its path cut from its start where it does not fit, so that its
//! name stays, and its line counts, how many times and how long ago, each
//! in a column of one width down the list. Where the paths would keep too
//! little room, how many times and then how long ago give way, the whole
//! list alike.

use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::paint::Row;
use crate::text;

/// How a file was changed, as its letter says it.
#[derive(Clone, Copy)]
pub enum Mark {
    Added,
    Changed,
    Removed,
    Copied,
}

/// One file of a list.
pub struct FileLine<'a> {
    pub mark: Mark,
    pub path: &'a str,
    /// Said faintly after the path: its machine, or who changed it.
    pub beside: Option<String>,
    pub added: u64,
    pub removed: u64,
    pub times: usize,
    pub at: jiff::Timestamp,
}

/// The fewest cells a path keeps before the columns after it give way.
const PATH_ROOM: usize = 20;

/// How wide each column is, from all the files of a list; none for a
/// column that gave way.
pub struct Columns {
    lines: usize,
    times: usize,
    ago: usize,
}

impl Columns {
    /// The columns of `files`, laid `indent` cells in, in a list `width`
    /// cells wide.
    pub fn of<'a>(ctx: &Ctx, files: impl IntoIterator<Item = &'a FileLine<'a>>, indent: usize, width: usize) -> Self {
        let mut columns = Columns { lines: 0, times: 0, ago: 0 };
        let mut beside = 0;
        for file in files {
            columns.lines = columns.lines.max(text::width(&counts(file)));
            columns.times = columns.times.max(text::width(&times(ctx, file)));
            columns.ago = columns.ago.max(text::width(&ctx.words.ago(file.at, ctx.now)));
            beside = beside.max(file.beside.as_ref().map_or(0, |said| text::width(said) + 3));
        }
        // What a path keeps: the row less its letter, the gap before the
        // right, the columns with their gaps, and what is said beside it.
        let room = |columns: &Columns| {
            let gap = |cells: usize| if cells > 0 { cells + 3 } else { 0 };
            width.saturating_sub(indent + 3 + 2 + columns.lines + gap(columns.times) + gap(columns.ago) + beside)
        };
        if room(&columns) < PATH_ROOM {
            columns.times = 0;
        }
        if room(&columns) < PATH_ROOM {
            columns.ago = 0;
        }
        columns
    }
}

fn counts(file: &FileLine<'_>) -> String {
    format!("+{} −{}", file.added, file.removed)
}

/// How many times, said only where it was more than once.
fn times(ctx: &Ctx, file: &FileLine<'_>) -> String {
    if file.times > 1 { ctx.words.files_times(file.times) } else { String::new() }
}

/// The row of `file`, `indent` cells in, in a list `width` cells wide.
pub fn row(ctx: &Ctx, file: &FileLine<'_>, columns: &Columns, indent: usize, width: usize) -> Row {
    let look = &ctx.look;
    let lines = counts(file);
    let mut right = vec![Span::raw(" ".repeat(columns.lines.saturating_sub(text::width(&lines))))];
    right.push(Span::styled(format!("+{}", file.added), look.text(Role::Alive)));
    right.push(Span::styled(format!(" −{}", file.removed), look.text(Role::Wrong)));
    if columns.times > 0 {
        right.push(Span::styled(
            format!("   {}", text::flush(&times(ctx, file), columns.times)),
            look.text(Role::Faint),
        ));
    }
    if columns.ago > 0 {
        let ago = text::flush(&ctx.words.ago(file.at, ctx.now), columns.ago);
        right.push(Span::styled(format!("   {ago}"), look.text(Role::Faint)));
    }
    let right = Line::from(right);
    let (letter, role) = match file.mark {
        Mark::Added => ("A", Role::Alive),
        Mark::Changed => ("M", Role::Accent),
        Mark::Removed => ("D", Role::Wrong),
        Mark::Copied => ("C", Role::Muted),
    };
    let lead = format!("{}{letter}  ", " ".repeat(indent));
    let beside = file.beside.as_ref().map(|beside| format!("   {beside}")).unwrap_or_default();
    // As the row lays itself out: two cells between the left and the right.
    let room = width.saturating_sub(text::line_width(&right) + 2 + text::width(&lead) + text::width(&beside));
    let mut left = vec![
        Span::styled(lead, look.text(role)),
        Span::styled(text::fit_tail(file.path, room.max(8)), look.text(Role::Text)),
    ];
    if !beside.is_empty() {
        left.push(Span::styled(beside, look.text(Role::Faint)));
    }
    Row::new(Line::from(left)).right(right)
}
