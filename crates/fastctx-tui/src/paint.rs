//! How every page is laid out, the way a page of a book is: a margin on the
//! left that carries the short headings, flush against the text; the text in
//! one column right of it, everything read beginning on its edge; the page's
//! name at the top and the keys at the foot. Things are told apart by
//! weight, brightness and space, never by lines; the row the keys are on is
//! told by its ground alone.

use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::design::{Look, Role};
use crate::text;

/// The cells a page keeps clear at each side.
const SIDE: u16 = 2;
/// How wide the margin is, where a screen has room for one.
pub const MARGIN: u16 = 10;
/// The cells between the margin and the text: one clear, then the two the
/// ground of the row the keys are on reaches back over.
const GAP: u16 = 3;
/// The narrowest screen that keeps a margin.
const WIDE: u16 = 84;
/// The widest a column of text grows: about as wide as a line is still
/// comfortable to read, with room for a fact on the right.
const COLUMN: u16 = 76;
/// The narrowest and the widest a column grows with a sheet beside it.
const BESIDE: (u16, u16) = (42, 56);
/// The narrowest screen that shows a sheet beside a list.
const TWO: u16 = 100;

/// Where the text of a page goes, inside `area`.
pub fn column(area: Rect) -> Rect {
    let x = if area.width >= WIDE { SIDE + MARGIN + GAP } else { SIDE };
    let width = area.width.saturating_sub(x + SIDE).min(COLUMN);
    Rect { x: area.x + x, y: area.y, width, height: area.height }
}

/// The margin beside the column of `area`; none on a screen too narrow.
fn margin(area: Rect) -> Option<Rect> {
    (area.width >= WIDE).then_some(Rect { x: area.x + SIDE, y: area.y, width: MARGIN, height: area.height })
}

/// The margin beside `column`, a page's own, as high as it; none where the
/// page has none.
pub fn margin_beside(column: Rect) -> Option<Rect> {
    (column.x >= SIDE + MARGIN + GAP).then(|| Rect { x: column.x - GAP - MARGIN, width: MARGIN, ..column })
}

/// One row of a page: text on the left, a quieter fact on the right, and
/// the item it belongs to when it can be selected.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub left: Line<'static>,
    pub right: Line<'static>,
    pub item: Option<usize>,
    /// The row is a section's title.
    pub rule: bool,
    /// The heading hung in the margin beside it (`hung`).
    pub head: Option<Line<'static>>,
}

impl Row {
    pub fn blank() -> Self {
        Self::default()
    }

    pub fn new(left: impl Into<Line<'static>>) -> Self {
        Self { left: left.into(), ..Self::default() }
    }

    pub fn right(mut self, right: impl Into<Line<'static>>) -> Self {
        self.right = right.into();
        self
    }

    pub fn item(mut self, item: usize) -> Self {
        self.item = Some(item);
        self
    }

    fn is_blank(&self) -> bool {
        !self.rule
            && self.item.is_none()
            && self.head.is_none()
            && text::line_width(&self.left) == 0
            && text::line_width(&self.right) == 0
    }
}

/// Rows of the same item, with `indent` cells before each.
pub fn indented(lines: Vec<Line<'static>>, indent: usize, item: Option<usize>) -> Vec<Row> {
    lines
        .into_iter()
        .map(|mut line| {
            if indent > 0 {
                line.spans.insert(0, Span::raw(" ".repeat(indent)));
            }
            Row { left: line, item, ..Row::default() }
        })
        .collect()
}

/// Fills `area` with the ground.
pub fn ground(buffer: &mut Buffer, area: Rect, look: &Look) {
    fill(buffer, area, look.ground());
}

/// Fills `area` with one style, emptied of what was drawn there.
pub fn fill(buffer: &mut Buffer, area: Rect, style: Style) {
    let area = area.intersection(buffer.area);
    buffer.set_style(area, style);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            buffer[(x, y)].set_symbol(" ").set_diff_option(CellDiffOption::None);
        }
    }
}

/// Fade the page behind a dialog, keeping even faint labels legible on light paper.
pub fn dim(buffer: &mut Buffer, area: Rect, look: &Look) {
    use crate::design::{Depth, token};
    use ratatui::style::Color;
    let ground = token(look.theme, Role::Ground);
    let mix = |a: u8, b: u8| ((3 * u16::from(a) + 2 * u16::from(b)) / 5) as u8;
    let area = area.intersection(buffer.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            match (look.depth, cell.fg) {
                (Depth::TrueColor, Color::Rgb(r, g, b)) => {
                    cell.fg = Color::Rgb(mix(r, ground.0), mix(g, ground.1), mix(b, ground.2));
                }
                _ => cell.modifier.insert(Modifier::DIM),
            }
            if let (Depth::TrueColor, Color::Rgb(r, g, b)) = (look.depth, cell.bg) {
                cell.bg = Color::Rgb(mix(r, ground.0), mix(g, ground.1), mix(b, ground.2));
            }
        }
    }
}

/// Paints rows from `top` into `area` (a column), the ground of the item
/// the keys are on filled.
pub fn rows(buffer: &mut Buffer, area: Rect, rows: &[Row], top: usize, selected: Option<usize>, look: &Look) {
    for (offset, row) in rows.iter().skip(top).take(area.height as usize).enumerate() {
        let y = area.y + offset as u16;
        let on = row.item.is_some() && row.item == selected;
        // The ground reaches a little past the text on both sides.
        let band = Rect { x: area.x.saturating_sub(2), y, width: area.width + 3, height: 1 }.intersection(buffer.area);
        if on {
            buffer.set_style(band, look.cursor(Role::Text));
        }
        line(buffer, area.x, y, area.width, &row.left, &row.right, on, look);
        if on {
            lift_rules(buffer, band, look);
        }
    }
}

/// Rules, leaders and the empty part of bars in `area` step up half way to
/// the faint ink: on a raised ground or the selection's, in some themes
/// their own ink is all but the ground's.
pub fn lift_rules(buffer: &mut Buffer, area: Rect, look: &Look) {
    let area = area.intersection(buffer.area);
    let (Some(rule), Some(_), Some(lifted)) =
        (look.color(Role::Rule), look.color(Role::Cursor), look.faded(Role::Faint, 0.5).fg)
    else {
        return;
    };
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            if cell.fg == rule {
                cell.set_fg(lifted);
            }
        }
    }
}

/// Paints the headings hung beside the rows from `top`, in `margin`: each
/// flush against the text.
pub fn heads(buffer: &mut Buffer, margin: Rect, rows: &[Row], top: usize, look: &Look) {
    let layout = text::Layout::default();
    for (offset, row) in rows.iter().skip(top).take(margin.height as usize).enumerate() {
        let Some(head) = &row.head else { continue };
        let head = layout.fit_line(head, margin.width as usize);
        let width = layout.line_width(&head) as u16;
        let at = Rect::new(margin.right().saturating_sub(width), margin.y + offset as u16, width, 1);
        let _ = look;
        layout.write_line(buffer, at, &head);
    }
}

/// `rows` with each section's title hung in a margin `room` cells wide,
/// beside the row under it, in place of standing over its rows; as they
/// are where there is no margin or a title does not fit it.
pub fn hung(rows: &[Row], room: usize, look: &Look) -> Vec<Row> {
    let fits = room > 0 && rows.iter().filter(|row| row.rule).all(|row| text::line_width(&row.left) <= room);
    if !fits {
        return rows.to_vec();
    }
    let said = |line: &Line<'static>| -> Line<'static> {
        let title: String = line.spans.iter().map(|span| span.content.as_ref()).collect();
        Line::from(Span::styled(text::spread(&title, 8), look.text(Role::Muted).add_modifier(Modifier::BOLD)))
    };
    let mut out: Vec<Row> = Vec::with_capacity(rows.len());
    // A heading waiting for the row it hangs beside.
    let mut waiting: Option<Line<'static>> = None;
    let mut after_title = false;
    for row in rows {
        if row.rule {
            if let Some(head) = waiting.take() {
                out.push(Row { head: Some(head), ..Row::blank() });
            }
            // A title that says something on its right keeps a row of its
            // own for that.
            if text::line_width(&row.right) > 0 {
                out.push(Row { head: Some(said(&row.left)), right: row.right.clone(), ..Row::blank() });
            } else {
                waiting = Some(said(&row.left));
            }
            after_title = true;
            continue;
        }
        // The blank row a title has under it goes with it.
        if std::mem::take(&mut after_title) && row.is_blank() {
            continue;
        }
        let mut row = row.clone();
        if let Some(head) = waiting.take() {
            row.head = Some(head);
        }
        out.push(row);
    }
    if let Some(head) = waiting {
        out.push(Row { head: Some(head), ..Row::blank() });
    }
    out
}

/// Paints one line, its right side flush with the column's edge; the left
/// side gives way when both do not fit.
#[allow(clippy::too_many_arguments)]
pub fn line(
    buffer: &mut Buffer,
    x: u16,
    y: u16,
    width: u16,
    left: &Line<'_>,
    right: &Line<'_>,
    raised: bool,
    look: &Look,
) {
    line_with_layout(buffer, x, y, width, left, right, raised, look, &text::Layout::default());
}

/// Paints with the same terminal measurements used to wrap the content.
#[allow(clippy::too_many_arguments)]
pub fn line_with_layout(
    buffer: &mut Buffer,
    x: u16,
    y: u16,
    width: u16,
    left: &Line<'_>,
    right: &Line<'_>,
    raised: bool,
    look: &Look,
    layout: &text::Layout<'_>,
) {
    let width = width as usize;
    let right_width = layout.line_width(right);
    let (right_width, room) =
        if right_width > 0 && right_width + 2 < width { (right_width, width - right_width - 2) } else { (0, width) };
    let mut left = layout.fit_line(left, room);
    let lift = |style: Style| if raised { on_cursor(style, look) } else { style };
    left.style = lift(left.style);
    for span in &mut left.spans {
        span.style = lift(span.style);
    }
    layout.write_line(buffer, Rect::new(x, y, room as u16, 1), &left);
    if right_width > 0 {
        let mut right = layout.fit_line(right, right_width);
        right.style = lift(right.style);
        for span in &mut right.spans {
            span.style = lift(span.style);
        }
        let at = x + (width - right_width) as u16;
        layout.write_line(buffer, Rect::new(at, y, right_width as u16, 1), &right);
    }
}

/// The same style on the ground of the row the keys are on.
fn on_cursor(style: Style, look: &Look) -> Style {
    match look.color(Role::Cursor) {
        Some(ground) => style.bg(ground),
        None => style.add_modifier(Modifier::REVERSED),
    }
}

/// A line cut to `max` cells, ending in `…` when anything was cut.
pub fn fit_line(line: &Line<'_>, max: usize) -> Line<'static> {
    text::Layout::default().fit_line(line, max)
}

/// Keeps the item spanning rows `first..=last` in view in `height` rows.
pub fn keep_in_view(top: usize, first: usize, last: usize, height: usize) -> usize {
    if first < top {
        first
    } else if last >= top + height {
        (last + 1).saturating_sub(height).min(first)
    } else {
        top
    }
}

/// The rows an item spans.
pub fn item_rows(rows: &[Row], item: usize) -> Option<(usize, usize)> {
    let first = rows.iter().position(|row| row.item == Some(item))?;
    let last = rows.iter().rposition(|row| row.item == Some(item))?;
    Some((first, last))
}

/// The page's name at its top: where it is in the World, and on the right
/// what is true of it now.
pub fn header(buffer: &mut Buffer, area: Rect, look: &Look, crumbs: &[String], right: &Line<'_>) {
    let mut spans = Vec::new();
    for (index, crumb) in crumbs.iter().enumerate() {
        let last = index + 1 == crumbs.len();
        if index > 0 {
            spans.push(Span::styled("  ›  ", look.text(Role::Faint)));
        }
        let style = if last { look.text(Role::Text).add_modifier(Modifier::BOLD) } else { look.text(Role::Muted) };
        spans.push(Span::styled(crumb.clone(), style));
    }
    line(buffer, area.x, area.y, area.width, &Line::from(spans), right, false, look);
}

/// The keys of a page at its bottom: each key a little brighter than what
/// it does.
pub fn footer(buffer: &mut Buffer, area: Rect, look: &Look, keys: &[(&str, &str)]) {
    let size = |(key, label): &(&str, &str)| text::width(key) + 1 + text::width(label);
    let room = area.width as usize;
    let mut keys = keys.to_vec();
    let mut used: usize = keys.iter().map(size).sum();
    while keys.len() > 2 && used + 2 * keys.len().saturating_sub(1) > room {
        used -= size(&keys.remove(keys.len() - 2));
    }
    let chips = used + keys.len() * 2 + keys.len().saturating_sub(1) <= room && look.color(Role::Raised).is_some();
    let mut spans = Vec::new();
    for (i, (key, does)) in keys.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(if chips { " " } else { "  " }));
        }
        let (key, ink) = if chips {
            (format!(" {key} "), look.raised(Role::Text))
        } else {
            (key.to_string(), look.text(Role::Text))
        };
        spans.push(Span::styled(key, ink.add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(format!(" {does}"), look.text(Role::Muted)));
    }
    line(buffer, area.x, area.y, area.width, &Line::from(spans), &Line::default(), false, look);
}

/// A section's title: hung in the margin beside its first row where the
/// page has a margin it fits (`hung`), else a row over its rows.
pub fn section(title: &str, look: &Look) -> Row {
    Row { rule: true, ..Row::new(Span::styled(title.to_string(), look.text(Role::Muted).add_modifier(Modifier::BOLD))) }
}

/// Starts a section under what is there: a blank row above its title and
/// one under it, which goes with the title where the title is hung.
pub fn open_section(rows: &mut Vec<Row>, title: Row) {
    while rows.last().is_some_and(Row::is_blank) {
        rows.pop();
    }
    if !rows.is_empty() {
        rows.push(Row::blank());
    }
    rows.extend([title, Row::blank()]);
}

/// The parts of a page: its name, its body, its keys, and the margin
/// beside its body where it has one.
pub struct Frame {
    pub header: Rect,
    pub body: Rect,
    pub note: Rect,
    pub footer: Rect,
    pub margin: Option<Rect>,
}

/// Splits a screen into a page: the name, a blank line, the body, a line
/// for a note, the keys.
pub fn frame(area: Rect) -> Frame {
    framed(area, column(area))
}

/// A page whose text has a sheet beside it: the page, its column narrower,
/// and where the sheet goes; none on a screen too narrow for both.
pub fn frame_beside(area: Rect) -> (Frame, Option<Rect>) {
    if area.width < TWO {
        return (frame(area), None);
    }
    let whole = column(area);
    let room = area.width.saturating_sub(whole.x - area.x + SIDE);
    let width = (room * 2 / 5).clamp(BESIDE.0, BESIDE.1);
    let column = Rect { width, ..whole };
    let left = column.right() + 3;
    let sheet = Rect {
        x: left,
        y: area.y + 2,
        width: (area.right().saturating_sub(left + SIDE)).min(92),
        height: area.height.saturating_sub(4),
    };
    // The page's name, its note and its keys keep the whole width.
    let page = framed(area, whole);
    (Frame { body: Rect { width, ..page.body }, ..page }, Some(sheet))
}

fn framed(area: Rect, column: Rect) -> Frame {
    let at = |offset: u16| Rect { y: column.y + offset, height: 1, ..column };
    let bottom = column.height.saturating_sub(1);
    let body = Rect { y: column.y + 2, height: column.height.saturating_sub(4), ..column };
    Frame {
        header: at(0),
        body,
        note: at(bottom.saturating_sub(1)),
        footer: at(bottom),
        margin: margin(area).map(|margin| Rect { y: body.y, height: body.height, ..margin }),
    }
}

/// Lays what was drawn in `area` on another ground: every cell left on the
/// page's own ground takes `ground` in its place.
pub fn reground(buffer: &mut Buffer, area: Rect, look: &Look, ground: Role) {
    let (Some(from), Some(to)) = (look.color(Role::Ground), look.color(ground)) else { return };
    let area = area.intersection(buffer.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            if cell.bg == from {
                cell.bg = to;
            }
        }
    }
}

/// Tells what is drawn in `area` as the item the keys are on: the page's
/// ground under it takes the cursor's, and so does a block of `filled` laid
/// on the page, whose half rows keep their shape and change their colour.
/// Without a colour to fill with, it is told by its weight.
pub fn told(buffer: &mut Buffer, area: Rect, look: &Look, filled: Role) {
    let area = area.intersection(buffer.area);
    let (Some(ground), Some(cursor)) = (look.color(Role::Ground), look.color(Role::Cursor)) else {
        buffer.set_style(area, Style::default().add_modifier(Modifier::BOLD));
        return;
    };
    let filled = look.color(filled);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            let half = matches!(cell.symbol(), "▄" | "▀");
            if half && Some(cell.fg) == filled {
                cell.fg = cursor;
            } else if Some(cell.bg) == filled || cell.bg == ground {
                cell.bg = cursor;
            }
        }
    }
}
