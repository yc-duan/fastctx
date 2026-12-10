//! The pages of the TUI and what they share.

pub mod form;
pub mod journal;
mod logins;
pub mod machines;
pub(crate) mod program;
pub mod project;
mod project_acts;
pub mod talk;
pub mod world;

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
    World(Box<world::WorldPage>),
    Project(Box<project::ProjectPage>),
    Talk(Box<talk::TalkPage>),
    Journal(Box<journal::JournalPage>),
    Machines(Box<machines::MachinesPage>),
    Form(Box<form::FormPage>),
    /// A page of the newer kind (`crate::view`).
    View(Box<dyn View>),
}

impl Page {
    /// Whether the page belongs to talking with agents, which shows only
    /// while conversations are on (`world-gui.md`, 功能).
    pub fn of_conversations(&self) -> bool {
        match self {
            Page::View(page) => page.of_conversations(),
            _ => matches!(self, Page::Project(_) | Page::Talk(_) | Page::Journal(_)),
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
            Page::World(page) => page.key(ctx, key),
            Page::Project(page) => page.key(ctx, key),
            Page::Talk(page) => page.key(ctx, key),
            Page::Journal(page) => page.key(ctx, key),
            Page::Machines(page) => page.key(ctx, key),
            Page::Form(page) => page.key(ctx, key),
            Page::View(page) => page.key(ctx, key),
        }
    }

    /// What the page asks of the World as it opens.
    pub fn starts(&mut self, ctx: &Ctx) -> Vec<Work> {
        match self {
            Page::Journal(page) => page.start().map(|job| Work::Job(Box::new(job))).into_iter().collect(),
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
            _ => Act::Stay,
        }
    }

    pub fn data(&mut self, ctx: &Ctx, data: Data) -> Act {
        match self {
            Page::World(page) => page.data(data),
            Page::Project(page) => page.data(ctx, data),
            Page::Talk(page) => page.data(ctx, data),
            Page::Journal(page) => page.data(data),
            Page::Machines(page) => page.data(data),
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
            Page::World(page) => Some(page.feed()),
            Page::Project(page) => Some(page.feed()),
            Page::Talk(page) => page.feed(),
            Page::Journal(_) | Page::View(_) => None,
            Page::Machines(_) => Some(Feed::Nodes),
            Page::Form(page) => page.feed(),
        }
    }

    /// What a page of the newer kind follows.
    pub fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        match self {
            Page::Talk(page) => page.subs(ctx, top),
            Page::View(page) => page.subs(ctx, top),
            _ => Vec::new(),
        }
    }

    pub fn animating(&self) -> bool {
        match self {
            Page::World(page) => page.animating(),
            Page::Project(page) => page.animating(),
            Page::Talk(page) => page.animating(),
            Page::Journal(_) | Page::Machines(_) | Page::Form(_) => false,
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
            Page::World(page) => page.draw(ctx, frame, area),
            Page::Project(page) => page.draw(ctx, frame, area),
            Page::Talk(page) => page.draw(ctx, frame, area, pasting),
            Page::Journal(page) => page.draw(ctx, frame, area),
            Page::Machines(page) => page.draw(ctx, frame, area),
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
    let parts = paint::frame(area);
    let buffer = frame.buffer_mut();
    match sheet.place {
        Some(place) => crate::places::header(ctx, buffer, parts.header, place, &sheet.right),
        None => paint::header(buffer, parts.header, &ctx.look, &sheet.crumbs, &sheet.right),
    }
    let height = parts.body.height as usize;
    let any_item = sheet.rows.iter().any(|row| row.item.is_some());
    if any_item && let Some((first, last)) = paint::item_rows(&sheet.rows, list.selected) {
        // The section title just above an item comes into view with it.
        let first = if first > 0 && sheet.rows[first - 1].item.is_none() { first - 1 } else { first };
        list.top = paint::keep_in_view(list.top, first, last, height);
    }
    list.top = list.top.min(sheet.rows.len().saturating_sub(height));
    let selected = any_item.then_some(list.selected);
    paint::rows(buffer, parts.body, &sheet.rows, list.top, selected, &ctx.look);
    if list.top > 0 {
        text::Layout::default().write_line(
            buffer,
            Rect::new(parts.body.right().saturating_sub(1), parts.body.y, 1, 1),
            &Line::styled("↑", ctx.look.text(Role::Faint)),
        );
    }
    if list.top + height < sheet.rows.len() {
        text::Layout::default().write_line(
            buffer,
            Rect::new(parts.body.right().saturating_sub(1), parts.body.bottom().saturating_sub(1), 1, 1),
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
