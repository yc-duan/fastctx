//! The pages of the TUI and what they share.

pub mod form;
pub(crate) mod program;
pub mod project;
mod project_acts;
pub mod talk;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx, Data, Feed, Work};
use crate::design::Role;
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Offer, Sub, View};

pub enum Page {
    Project(Box<project::ProjectPage>),
    Talk(Box<talk::TalkPage>),
    Form(Box<form::FormPage>),
    /// A page of the newer kind (`crate::view`).
    View(Box<dyn View>),
}

impl Page {
    /// Whether the page belongs to talking with agents, which shows only
    /// while conversations are on.
    pub fn of_conversations(&self) -> bool {
        match self {
            Page::View(page) => page.of_conversations(),
            _ => matches!(self, Page::Project(_) | Page::Talk(_)),
        }
    }

    /// A turn's end to tell the user of, from a conversation.
    pub fn take_notice(&mut self) -> Option<(String, String)> {
        match self {
            Page::Talk(page) => page.take_notice(),
            Page::View(page) => page.take_notice(),
            _ => None,
        }
    }

    pub fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        match self {
            Page::Project(page) => page.key(ctx, key),
            Page::Talk(page) => page.key(ctx, key),
            Page::Form(page) => page.key(ctx, key),
            Page::View(page) => page.key(ctx, key),
        }
    }

    /// What the page asks of the World as it opens.
    pub fn starts(&mut self, ctx: &Ctx) -> Vec<Work> {
        match self {
            Page::Talk(page) => page.start().into_iter().map(Work::Ask).collect(),
            Page::View(page) => page.start(ctx).into_iter().map(Work::Ask).collect(),
            _ => Vec::new(),
        }
    }

    pub fn paste(&mut self, ctx: &Ctx, text: String) -> Act {
        match self {
            Page::Talk(page) => page.paste(ctx, text),
            Page::Form(page) => page.paste(text),
            Page::View(page) => page.paste(ctx, text),
            Page::Project(page) => {
                page.acts_paste(&text);
                Act::Stay
            }
        }
    }

    pub fn data(&mut self, ctx: &Ctx, data: Data) -> Act {
        match self {
            Page::Project(page) => page.data(ctx, data),
            Page::Talk(page) => page.data(ctx, data),
            Page::Form(page) => page.data(ctx, data),
            Page::View(page) => match data {
                Data::Got(got) => page.got(ctx, got),
                Data::Returned(returned) => page.got(ctx, Box::new(crate::view::Returned(returned))),
                _ => Act::Stay,
            },
        }
    }

    pub fn feed(&self) -> Option<Feed> {
        match self {
            Page::Project(page) => Some(page.feed()),
            Page::Talk(page) => page.feed(),
            Page::View(_) => None,
            Page::Form(page) => page.feed(),
        }
    }

    /// What a page of the newer kind follows.
    pub fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        match self {
            Page::Project(page) => page.subs(ctx, top),
            Page::Talk(page) => page.subs(ctx, top),
            Page::View(page) => page.subs(ctx, top),
            _ => Vec::new(),
        }
    }

    pub fn animating(&self) -> bool {
        match self {
            Page::Project(page) => page.animating(),
            Page::Talk(page) => page.animating(),
            Page::Form(_) => false,
            Page::View(page) => page.animating(),
        }
    }

    /// Whether something written on it is not saved.
    pub fn unsaved(&self) -> bool {
        match self {
            Page::View(page) => page.unsaved(),
            _ => false,
        }
    }

    /// Whether this is the help (`crate::places::help`).
    pub fn is_help(&self) -> bool {
        matches!(self, Page::View(page) if page.is_help())
    }

    /// Whether the keys go to words being typed.
    pub fn typing(&self) -> bool {
        match self {
            Page::Talk(_) | Page::Form(_) => true,
            Page::View(page) => page.typing(),
            _ => false,
        }
    }

    /// What can be done here, for the palette.
    pub fn menu(&self, ctx: &Ctx) -> Vec<Offer> {
        match self {
            Page::Talk(page) => page.menu(ctx),
            Page::View(page) => page.menu(ctx),
            _ => Vec::new(),
        }
    }

    /// One of the things it offered was chosen.
    pub fn chosen(&mut self, ctx: &Ctx, id: &str) -> Act {
        match self {
            Page::Talk(page) => page.chosen(ctx, id),
            Page::View(page) => page.chosen(ctx, id),
            _ => Act::Stay,
        }
    }

    /// It is on the screen again after the page over it closed.
    pub fn shown(&mut self, ctx: &Ctx) -> Vec<Ask> {
        match self {
            Page::View(page) => page.shown(ctx),
            _ => Vec::new(),
        }
    }

    /// The page closes: what it leaves to be done.
    pub fn left(&mut self, ctx: &Ctx) -> Vec<Ask> {
        match self {
            Page::Talk(page) => page.left(),
            Page::View(page) => page.left(ctx),
            _ => Vec::new(),
        }
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect, pasting: Option<usize>) {
        paint::ground(frame.buffer_mut(), area, &ctx.look);
        match self {
            Page::Project(page) => page.draw(ctx, frame, area),
            Page::Talk(page) => page.draw(ctx, frame, area, pasting),
            Page::Form(page) => page.draw(ctx, frame, area, pasting),
            Page::View(page) => page.draw(ctx, frame, area),
        }
    }
}

/// A page of selectable items laid out as rows: which item is selected and
/// where the view starts.
#[derive(Default)]
pub struct List {
    pub selected: usize,
    top: usize,
}

impl List {
    /// Moves the selection for a key among `count` items; returns whether
    /// the key was one that moves it.
    pub fn key(&mut self, key: &KeyEvent, count: usize) -> bool {
        let last = count.saturating_sub(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(5),
            KeyCode::PageDown => self.selected = (self.selected + 5).min(last),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            _ => return false,
        }
        true
    }

    /// A long list can materialize a window around the selected item.
    /// Preserve the scroll position when its first visible candidate moves.
    pub fn shift_window(&mut self, before: usize, now: usize) {
        self.top = self.top.saturating_add(before).saturating_sub(now);
    }

    /// Keeps the selection within `count` items as they come and go.
    pub fn clamp(&mut self, count: usize) {
        self.selected = self.selected.min(count.saturating_sub(1));
    }
}

/// What a list page shows.
pub struct Sheet<'a> {
    /// The place it is, where it is one of those at the top: they are named
    /// along its top in place of the way it was come to.
    pub place: Option<crate::places::Place>,
    pub crumbs: Vec<String>,
    pub right: Line<'static>,
    pub rows: Vec<Row>,
    pub keys: Vec<(&'a str, &'a str)>,
    pub note: Option<Line<'static>>,
}

/// Paints a list page, keeping the selected item in view.
pub fn sheet(ctx: &Ctx, frame: &mut Frame, area: Rect, sheet: &Sheet<'_>, list: &mut List) {
    laid(ctx, frame, area, sheet, list, None, None);
}

/// How wide the rows of a list page are, with a sheet beside them where
/// the screen has room for one.
pub fn width_beside(area: Rect) -> usize {
    paint::frame_beside(area).0.body.width as usize
}

/// How wide what is laid on the sheet beside a list is; none where the
/// screen has no room for the sheet.
pub fn sheet_width(area: Rect) -> Option<usize> {
    paint::frame_beside(area).1.map(|sheet| inner(sheet).width as usize)
}

/// Paints a list page with `beside` laid on a sheet at its side: what is
/// said of the row the keys are on. A screen too narrow for both shows the
/// list alone.
pub fn sheet_beside(ctx: &Ctx, frame: &mut Frame, area: Rect, sheet: &Sheet<'_>, list: &mut List, beside: &[Row]) {
    laid(ctx, frame, area, sheet, list, Some(beside), None);
}

/// Paints a list page whose items go on beside it: `beside` holds more of
/// the same list's items, on the sheet at its side, and the keys go from
/// the rows on to them. `top` is where the sheet's view starts, kept by the
/// page: the item the keys are on is kept in view there too.
pub fn sheet_two(
    ctx: &Ctx,
    frame: &mut Frame,
    area: Rect,
    sheet: &Sheet<'_>,
    list: &mut List,
    beside: &[Row],
    top: &mut usize,
) {
    laid(ctx, frame, area, sheet, list, Some(beside), Some(top));
}

/// Where what is laid on a sheet goes inside it.
fn inner(sheet: Rect) -> Rect {
    Rect {
        x: sheet.x + 3,
        y: sheet.y + 1,
        width: sheet.width.saturating_sub(6),
        height: sheet.height.saturating_sub(2),
    }
}

fn laid(
    ctx: &Ctx,
    frame: &mut Frame,
    area: Rect,
    sheet: &Sheet<'_>,
    list: &mut List,
    beside: Option<&[Row]>,
    beside_top: Option<&mut usize>,
) {
    let look = &ctx.look;
    let (parts, side) = match beside {
        Some(_) => paint::frame_beside(area),
        None => (paint::frame(area), None),
    };
    let buffer = frame.buffer_mut();
    // With a sheet beside the rows, the page's name reaches to its far edge.
    let header = match side {
        Some(side) => Rect { width: side.right().saturating_sub(parts.header.x), ..parts.header },
        None => parts.header,
    };
    match sheet.place {
        Some(place) => crate::places::header(ctx, buffer, header, place, &sheet.right),
        None => paint::header(buffer, header, look, &sheet.crumbs, &sheet.right),
    }
    // The titles of its sections hang in the margin, where it has one.
    let rows = paint::hung(&sheet.rows, parts.margin.map_or(0, |margin| margin.width as usize), look);
    let height = parts.body.height as usize;
    let any_item = rows.iter().any(|row| row.item.is_some());
    if any_item && let Some((first, last)) = paint::item_rows(&rows, list.selected) {
        // The section title just above an item comes into view with it.
        let first = if first > 0 && rows[first - 1].item.is_none() { first - 1 } else { first };
        list.top = paint::keep_in_view(list.top, first, last, height);
    }
    list.top = list.top.min(rows.len().saturating_sub(height));
    let selected = any_item.then_some(list.selected);
    paint::rows(buffer, parts.body, &rows, list.top, selected, look);
    if let Some(margin) = parts.margin {
        paint::heads(buffer, margin, &rows, list.top, look);
    }
    if let (Some(beside), Some(side)) = (beside, side) {
        paint::fill(buffer, side, look.on(Role::Text, Role::Sheet));
        let within = inner(side);
        // Where its rows are items of the list too, the one the keys are on
        // is told and kept in view.
        let (top, on) = match beside_top {
            Some(top) => {
                if let Some((first, last)) = paint::item_rows(beside, list.selected) {
                    *top = paint::keep_in_view(*top, first, last, within.height as usize);
                }
                *top = (*top).min(beside.len().saturating_sub(within.height as usize));
                (*top, Some(list.selected))
            }
            None => (0, None),
        };
        paint::rows(buffer, within, beside, top, on, look);
        paint::reground(buffer, side, look, Role::Sheet);
    }
    let sheet_rows = &rows;
    // The marks of more above and below stand just past the rows, clear of
    // what is set flush right, where the screen has a cell there.
    let edge =
        if parts.body.right() < area.right() { parts.body.right() } else { parts.body.right().saturating_sub(1) };
    if list.top > 0 {
        text::Layout::default().write_line(
            buffer,
            Rect::new(edge, parts.body.y, 1, 1),
            &Line::styled("↑", ctx.look.text(Role::Faint)),
        );
    }
    if list.top + height < sheet_rows.len() {
        text::Layout::default().write_line(
            buffer,
            Rect::new(edge, parts.body.bottom().saturating_sub(1), 1, 1),
            &Line::styled("↓", ctx.look.text(Role::Faint)),
        );
    }
    if let Some(note) = &sheet.note {
        paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, note, &Line::default(), false, &ctx.look);
    }
    paint::footer(buffer, parts.footer, &ctx.look, &sheet.keys);
}

/// A note that something went wrong.
pub fn wrong(ctx: &Ctx, text: impl Into<String>) -> Line<'static> {
    Line::from(Span::styled(text.into(), ctx.look.text(Role::Wrong)))
}

/// A quiet note.
pub fn quiet(ctx: &Ctx, text: impl Into<String>) -> Line<'static> {
    Line::from(Span::styled(text.into(), ctx.look.text(Role::Faint)))
}

/// The name of a thing, as the eye should find it first.
pub fn title(ctx: &Ctx, text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), ctx.look.text(Role::Text).add_modifier(Modifier::BOLD))
}

/// One thing said of what a sheet is about: its name, set across the width
/// every name there takes, and what it is.
pub fn field(ctx: &Ctx, name: &str, value: Vec<Span<'static>>) -> Row {
    let name = text::spread(name, 8);
    let pad = 11usize.saturating_sub(text::width(&name)).max(2);
    let mut spans = vec![Span::styled(format!("{name}{}", " ".repeat(pad)), ctx.look.text(Role::Faint))];
    spans.extend(value);
    Row::new(Line::from(spans))
}

/// A row of a list that names a thing and says one fact of it: the name on
/// the left, the fact on the right, and dots leading the eye from one to
/// the other across `width`, as a table of contents sets them.
pub fn led(ctx: &Ctx, name: Vec<Span<'static>>, value: Span<'static>, width: usize) -> Row {
    let used: usize = name.iter().map(|span| text::width(&span.content)).sum();
    let room = width.saturating_sub(text::width(&value.content) + 2);
    let mut left = name;
    if room > used + 3 {
        // The dots stand in the same columns on every row.
        let dots: String = (used + 1..room).map(|at| if at % 2 == 0 { '·' } else { ' ' }).collect();
        left.push(Span::styled(format!(" {dots}"), ctx.look.text(Role::Rule)));
    }
    Row::new(Line::from(left)).right(Line::from(value))
}
