//! Every project of the World: its name, what it is for, the machines it is
//! on, and how many conversations are in it and at work. `/` narrows them
//! by their names and what they are for. One is opened, and a new one made.
//! On a wide screen the list is one line a project, and the one the keys
//! are on is told of on a sheet beside it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::TownName;
use fastctx_types::project::TownSummary;
use fastctx_types::town::{MachineWho, ResidentNow};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Place;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::find;
use crate::kit::narrow::Narrow;
use crate::pages::{List, Page, Sheet, field, form, project, quiet, title};
use crate::paint::{self, Row};
use crate::view::View;
use crate::{text, who};

/// How many lines of a project's instructions the sheet shows.
const RULES_SHOWN: usize = 12;

/// The conversations in `town`, those at work first.
fn residents<'a>(ctx: &'a Ctx, town: &TownName) -> Vec<&'a ResidentNow> {
    let Some(world) = &ctx.world else { return Vec::new() };
    let mut found: Vec<&ResidentNow> = world
        .who
        .machines
        .iter()
        .filter_map(|machine| match machine {
            MachineWho::Answered { reply, .. } => Some(reply.residents.iter()),
            _ => None,
        })
        .flatten()
        .filter(|resident| resident.town.as_ref() == Some(town) && resident.removed.is_none() && !resident.benched)
        .collect();
    found.sort_by_key(|resident| !fastctx_client::town::busy(resident));
    found
}

/// What the sheet beside the list says of a project: who wrote it last,
/// its machines and locations, the conversations at work in it, and the
/// start of its instructions.
fn side(ctx: &Ctx, town: &TownSummary, width: usize) -> Vec<Row> {
    let look = &ctx.look;
    let words = &ctx.words;
    let record = &town.record;
    let mut rows: Vec<Row> =
        text::wrap_plain(&record.name, look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD), width)
            .into_iter()
            .map(Row::new)
            .collect();
    let written =
        words.opened(&project::writer_name(ctx, &record.by), &crate::words::clock(record.at, ctx.now), record.version);
    let named = if record.name == town.town.as_str() { written } else { format!("{}  ·  {written}", town.town) };
    rows.push(Row::new(quiet(ctx, named)));
    rows.push(Row::blank());
    let machines: Vec<&str> = record.machines.iter().map(|machine| machine.as_str()).collect();
    rows.push(field(ctx, words.machines(), vec![Span::styled(machines.join(" · "), look.text(Role::Text))]));
    for (at, place) in record.places.iter().enumerate() {
        let name = if at == 0 { words.places() } else { "" };
        rows.push(field(
            ctx,
            name,
            vec![
                Span::styled(format!("{}  ", place.what), look.text(Role::Text)),
                Span::styled(format!("{}  ", place.location.machine), look.text(Role::Muted)),
                Span::styled(place.location.path.clone(), look.text(Role::Link)),
            ],
        ));
    }
    let residents = residents(ctx, &town.town);
    let busy = residents.iter().filter(|resident| fastctx_client::town::busy(resident)).count();
    let count = if residents.is_empty() { words.nobody_here() } else { words.here_busy(residents.len(), busy) };
    rows.push(field(ctx, words.projects_side_talks(), vec![Span::styled(count, look.text(Role::Text))]));
    for resident in residents.iter().take_while(|resident| fastctx_client::town::busy(resident)) {
        rows.push(field(
            ctx,
            "",
            vec![
                who::mark(ctx, resident),
                Span::raw("  "),
                Span::styled(who::talk_name(resident), look.text(Role::Text)),
            ],
        ));
    }
    if !record.what.trim().is_empty() {
        rows.push(Row::blank());
        rows.push(Row::new(quiet(ctx, words.projects_side_rules())));
        let lines = text::wrap_plain(record.what.trim(), look.text(Role::Text), width);
        let more = lines.len() > RULES_SHOWN;
        rows.extend(lines.into_iter().take(RULES_SHOWN).map(Row::new));
        if more {
            rows.push(Row::new(quiet(ctx, "…")));
        }
    }
    rows
}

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
            let here = residents(ctx, town);
            let busy = here.iter().filter(|resident| fastctx_client::town::busy(resident)).count();
            (here.len(), busy)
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
        let room = crate::pages::sheet_width(area);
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
            if room.is_some() {
                continue;
            }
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
        let beside = match (projects.get(self.list.selected), room) {
            (Some((town, ..)), Some(room)) => side(ctx, town, room),
            _ => Vec::new(),
        };
        let page = Sheet { place: Some(Place::Projects), crumbs: Vec::new(), right: count, rows, keys, note: None };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        self.narrow.caret(ctx, frame, area);
    }
}
