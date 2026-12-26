//! The places at the top of the interface: each is the first page of the
//! stack while it is the one shown, named with the others along the top of
//! it. Tab and Shift+Tab lead to the next and the one before, a digit to
//! the one in its place; the palette finds them by name.

pub mod activity;
pub mod agents;
pub(crate) mod archive;
pub(crate) mod command;
pub mod events;
pub mod file;
pub mod help;
mod inventory;
pub mod lines;
pub mod machines;
pub mod me;
pub mod new_talk;
pub mod notes;
pub mod now;
pub mod projects;
pub mod reading;
pub mod settings;
pub mod side;
pub(crate) mod stored;
pub mod talks;
mod task_login;
mod words;
mod words_help;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::pages::Page;
use crate::paint;
use crate::words::Words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The World as it is now.
    World,
    /// The projects and every conversation, where conversations are on.
    Projects,
    Talks,
    /// The agents' logins on every machine.
    Agents,
    /// What agents changed on the machines.
    Activity,
    Machines,
    /// What is set for the account, and for this computer.
    Settings,
    /// The accounts this computer is logged in to, on each network.
    Me,
    Memories,
}

impl Place {
    /// The places there are, in their order along the top.
    pub fn all(ctx: &Ctx) -> Vec<Place> {
        let mut places = vec![Place::World];
        if ctx.conversations {
            places.extend([Place::Projects, Place::Talks]);
        }
        places.extend([Place::Agents, Place::Activity, Place::Machines, Place::Settings, Place::Me]);
        // Preserve the first eight keyboard shortcuts across upgrades.
        if ctx.conversations && settings::memory_available(ctx) {
            places.push(Place::Memories);
        }
        places
    }

    pub fn name(self, words: &Words) -> &'static str {
        match self {
            Place::World => words.world(),
            Place::Projects => words.projects(),
            Place::Talks => words.talks(),
            Place::Agents => words.agents(),
            Place::Activity => words.activity(),
            Place::Machines => words.machines(),
            Place::Settings => words.settings(),
            Place::Me => words.me(),
            Place::Memories => words.pick("记忆", "Memory"),
        }
    }

    /// Its first page, made anew.
    pub fn page(self, _ctx: &Ctx) -> Page {
        match self {
            Place::World => Page::View(Box::new(now::NowPage::new())),
            Place::Projects => Page::View(Box::new(projects::ProjectsPage::new())),
            Place::Talks => Page::View(Box::new(talks::TalksPage::new())),
            Place::Agents => Page::View(Box::new(agents::AgentsPage::new())),
            Place::Activity => Page::View(Box::new(activity::ActivityPage::new())),
            Place::Machines => Page::View(Box::new(machines::MachinesPage::new())),
            Place::Settings => Page::View(Box::new(settings::SettingsPage::new())),
            Place::Me => Page::View(Box::new(me::MePage::new())),
            Place::Memories => settings::memory(_ctx),
        }
    }

    /// The place a key leads to from `here`: the next or the one before,
    /// the one a digit counts to; none for any other key.
    pub fn by_key(ctx: &Ctx, here: Place, key: &KeyEvent) -> Option<Place> {
        let all = Self::all(ctx);
        let at = all.iter().position(|place| *place == here).unwrap_or(0);
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return None;
        }
        match key.code {
            KeyCode::BackTab => Some(all[(at + all.len() - 1) % all.len()]),
            KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => Some(all[(at + all.len() - 1) % all.len()]),
            KeyCode::Tab => Some(all[(at + 1) % all.len()]),
            KeyCode::Char(digit @ '1'..='9') => all.get(digit as usize - '1' as usize).copied(),
            _ => None,
        }
    }
}

/// The places along the top of the page of one of them: the one shown on a
/// raised ground, the rest quieter; the interface's name in the margin; on
/// the right, what is true of the page now, where the places leave room.
/// Where not all the places fit, those nearest the one shown do.
pub fn header(ctx: &Ctx, buffer: &mut Buffer, area: Rect, here: Place, right: &Line<'_>) {
    let look = &ctx.look;
    let all = Place::all(ctx);
    let at = all.iter().position(|place| *place == here).unwrap_or(0);
    let available = buffer.area.right().saturating_sub(area.x + 2);
    let area = Rect { width: area.width.max(available.min(156)), ..area };
    let numbered = all.iter().map(|place| crate::text::width(place.name(&ctx.words)) + 4).sum::<usize>() + 3
        <= area.width as usize;
    let wide = |place: &Place| crate::text::width(place.name(&ctx.words)) + if numbered { 4 } else { 2 };
    // The places shown: from the one shown outwards, while they fit beside
    // the marks of more before and after.
    let room = (area.width as usize + 1).saturating_sub(4);
    let (mut first, mut last, mut used) = (at, at, wide(&all[at]));
    loop {
        let before = first.checked_sub(1).filter(|before| used + wide(&all[*before]) <= room);
        if let Some(before) = before {
            first = before;
            used += wide(&all[before]);
        }
        let after = Some(last + 1).filter(|after| *after < all.len() && used + wide(&all[*after]) <= room);
        if let Some(after) = after {
            last = after;
            used += wide(&all[after]);
        }
        if before.is_none() && after.is_none() {
            break;
        }
    }
    let mut spans = Vec::new();
    if first > 0 {
        spans.push(Span::styled("‹ ", look.text(Role::Faint)));
    }
    for (i, place) in all[first..=last].iter().enumerate() {
        let active = *place == here;
        let style = if active { look.cursor(Role::Text).add_modifier(Modifier::BOLD) } else { look.text(Role::Muted) };
        if numbered {
            let ink = if active { look.cursor(Role::Text) } else { look.text(Role::Faint) };
            spans.push(Span::styled(format!(" {} ", first + i + 1), ink));
            spans.push(Span::styled(format!("{} ", place.name(&ctx.words)), style));
        } else {
            spans.push(Span::styled(format!(" {} ", place.name(&ctx.words)), style));
        }
    }
    if last + 1 < all.len() {
        spans.push(Span::styled(" ›", look.text(Role::Faint)));
    }
    // A place's name begins on the text's edge: its ground reaches a cell
    // back.
    let x = area.x.saturating_sub(1);
    let left = Line::from(spans);
    // What is said on the right gives way to the places.
    let said = crate::text::line_width(right);
    let right = if used + 4 + said <= room { right.clone() } else { Line::default() };
    paint::line(buffer, x, area.y, area.width + 1, &left, &right, false, look);
    if let Some(margin) = paint::margin_beside(area) {
        let name = Line::from(Span::styled("Fastctx", look.text(Role::Accent).add_modifier(Modifier::BOLD)));
        let width = crate::text::line_width(&name) as u16;
        crate::text::Layout::default().write_line(
            buffer,
            Rect::new(margin.right().saturating_sub(width), area.y, width, 1),
            &name,
        );
    }
}
