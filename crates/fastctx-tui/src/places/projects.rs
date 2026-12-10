//! Every project of the World: its name, what it is for, the machines it is
//! on, and how many conversations are in it and at work. `/` narrows them
//! by their names and what they are for. One is opened, and a new one made.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::TownName;
use fastctx_types::project::TownSummary;
use fastctx_types::town::MachineWho;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Place;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::find;
use crate::kit::narrow::Narrow;
use crate::pages::{List, Page, Sheet, form, project, quiet, sheet, title};
use crate::paint::{self, Row};
use crate::text;
use crate::view::View;

#[derive(Default)]
pub struct ProjectsPage {
    narrow: Narrow,
    list: List,
}

impl ProjectsPage {
    pub fn new() -> Self {
        Self::default()
    }

    /// The projects that answer what narrows them, those with someone at
    /// work first, then by name.
    fn projects<'a>(&self, ctx: &'a Ctx) -> Vec<(&'a TownSummary, usize, usize)> {
        let Some(world) = &ctx.world else { return Vec::new() };
        let query = self.narrow.query();
        // How many conversations are in a project, and how many at work.
        let counted = |town: &TownName| {
            let mut here = 0;
            let mut busy = 0;
            for machine in &world.who.machines {
                let MachineWho::Answered { reply, .. } = machine else { continue };
                for resident in &reply.residents {
                    if resident.town.as_ref() == Some(town) && resident.removed.is_none() && !resident.benched {
                        here += 1;
                        busy += usize::from(fastctx_client::town::busy(resident));
                    }
                }
            }
            (here, busy)
        };
        let mut projects: Vec<(&TownSummary, usize, usize)> = world
            .towns
            .iter()
            .filter(|town| {
                let said = format!("{} {} {}", town.record.name, town.town, town.record.what);
                find::score(query, &said).is_some()
            })
            .map(|town| {
                let (here, busy) = counted(&town.town);
                (town, here, busy)
            })
            .collect();
        projects.sort_by(|a, b| (b.2 > 0, &a.0.record.name).cmp(&(a.2 > 0, &b.0.record.name)));
        projects
    }
}

impl View for ProjectsPage {
    fn of_conversations(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        self.narrow.typing()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if self.narrow.paste(&pasted) {
            self.list.selected = 0;
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.narrow.key(&key) {
            self.list.selected = 0;
            return Act::Stay;
        }
        let projects = self.projects(ctx);
        if self.list.key(&key, projects.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Enter => match projects.get(self.list.selected) {
                Some((town, ..)) => Act::Push(Page::Project(Box::new(project::ProjectPage::new(town.town.clone())))),
                None => Act::Stay,
            },
            KeyCode::Char('p') => Act::Push(Page::Form(Box::new(form::FormPage::new_project()))),
            KeyCode::Char('q') | KeyCode::Esc => Act::Quit,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = paint::column(area).width as usize;
        let projects = self.projects(ctx);
        let mut rows = self.narrow.rows(ctx);
        if ctx.world.is_none() {
            rows.push(Row::new(quiet(ctx, words.lines_reading())));
        } else if projects.is_empty() {
            let said = if self.narrow.is_on() { words.kit_none_found() } else { words.no_projects() };
            rows.push(Row::new(quiet(ctx, said)));
        }
        for (item, (town, here, busy)) in projects.iter().enumerate() {
            let mut left = vec![title(ctx, town.record.name.clone())];
            if town.record.name != town.town.as_str() {
                left.push(Span::styled(format!("   {}", town.town), look.text(Role::Faint)));
            }
            let count = if *here == 0 {
                Span::styled(words.nobody_here(), look.text(Role::Faint))
            } else if *busy > 0 {
                Span::styled(words.here_busy(*here, *busy), look.text(Role::Alive))
            } else {
                Span::styled(words.here_busy(*here, 0), look.text(Role::Muted))
            };
            rows.push(Row::new(Line::from(left)).right(count).item(item));
            let what = text::wrap_plain(&town.record.what, look.text(Role::Muted), width.saturating_sub(4));
            rows.extend(paint::indented(what.into_iter().take(2).collect(), 2, Some(item)));
            let machines: Vec<&str> = town.record.machines.iter().map(|machine| machine.as_str()).collect();
            rows.extend(paint::indented(vec![quiet(ctx, machines.join(" · "))], 2, Some(item)));
            rows.push(Row::blank());
        }
        self.list.clamp(projects.len());
        let count = Line::from(Span::styled(words.projects_count(projects.len()), look.text(Role::Muted)));
        let mut keys = Vec::new();
        if self.narrow.typing() {
            keys.push(("Enter", words.kit_confirm()));
            keys.push(("Esc", words.kit_cancel()));
        } else {
            keys.push(("Enter", words.key_open()));
            keys.push(("p", words.key_new_project()));
            keys.push(("/", words.key_narrow()));
            keys.push(("Tab", words.key_places()));
            keys.push(("q", words.key_quit()));
        }
        let page = Sheet { place: Some(Place::Projects), crumbs: Vec::new(), right: count, rows, keys, note: None };
        sheet(ctx, frame, area, &page, &mut self.list);
        self.narrow.caret(ctx, frame, area);
    }
}
