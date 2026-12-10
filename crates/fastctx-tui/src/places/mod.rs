//! The places at the top of the interface: each is the first page of the
//! stack while it is the one shown, named with the others along the top of
//! it. Tab and Shift+Tab lead to the next and the one before, a digit to
//! the one in its place; the palette finds them by name.

pub mod activity;
pub mod agents;
pub mod events;
pub mod lines;
pub mod new_talk;
pub mod notes;
pub mod now;
pub mod projects;
pub mod reading;
pub mod settings;
pub mod side;
pub mod talks;
mod words;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::pages::{Page, machines};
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
}

impl Place {
    /// The places there are, in their order along the top.
    pub fn all(ctx: &Ctx) -> Vec<Place> {
        let mut places = vec![Place::World];
        if ctx.conversations {
            places.extend([Place::Projects, Place::Talks]);
        }
        places.extend([Place::Agents, Place::Activity, Place::Machines, Place::Settings]);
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
            Place::Machines => Page::Machines(Box::new(machines::MachinesPage::new())),
            Place::Settings => Page::View(Box::new(settings::SettingsPage::new())),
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

/// The places along the top of the page of one of them: the one shown
/// heavier than the rest; on the right, what is true of the page now.
pub fn header(ctx: &Ctx, buffer: &mut Buffer, area: Rect, here: Place, right: &Line<'_>) {
    let look = &ctx.look;
    let mut spans = Vec::new();
    for (at, place) in Place::all(ctx).into_iter().enumerate() {
        if at > 0 {
            spans.push(Span::styled("   ", look.text(Role::Faint)));
        }
        let style =
            if place == here { look.text(Role::Text).add_modifier(Modifier::BOLD) } else { look.text(Role::Faint) };
        spans.push(Span::styled(place.name(&ctx.words), style));
    }
    paint::line(buffer, area.x, area.y, area.width, &Line::from(spans), right, false, look);
}
