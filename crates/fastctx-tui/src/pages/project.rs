//! One project, its overview: what it is for, the agents in it and what
//! each is doing, and where things are.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_client::TownView;
use fastctx_types::TownName;
use fastctx_types::project::{MapView, Writer};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::{List, Page, Sheet, quiet, sheet_beside, wrong};
use crate::app::{Act, Ctx, Data, Feed};
use crate::design::Role;
use crate::pages::{form, talk};
use crate::paint::{self, Row};
use crate::{text, who};

pub struct ProjectPage {
    pub(super) town: TownName,
    view: Option<TownView>,
    map: Option<MapView>,
    failed: Option<String>,
    had_at: Option<Timestamp>,
    all: bool,
    list: List,
    summary: Option<Box<crate::plan_brief::Update>>,
    /// What lies over the page: what its owner does to the project.
    pub(super) over: Option<super::project_acts::Over>,
    /// Said at the foot: what was done, or what went wrong.
    pub(super) said: Option<(String, bool)>,
}

enum Item {
    Resident(usize),
}

impl ProjectPage {
    pub fn new(town: TownName) -> Self {
        Self {
            town,
            view: None,
            map: None,
            failed: None,
            had_at: None,
            all: true,
            list: List::default(),
            summary: None,
            over: None,
            said: None,
        }
    }

    /// The page as it would look with these answers, for previews.
    pub fn with(town: TownName, view: TownView, map: MapView) -> Self {
        Self { view: Some(view), map: Some(map), had_at: Some(Timestamp::now()), ..Self::new(town) }
    }

    pub fn feed(&self) -> Feed {
        Feed::Town { town: self.town.clone(), all: self.all }
    }

    pub fn animating(&self) -> bool {
        self.view.as_ref().is_some_and(|view| view.residents.iter().any(fastctx_client::town::busy))
    }

    fn selected(&self) -> Option<&fastctx_types::town::ResidentNow> {
        self.view.as_ref()?.residents.get(self.list.selected)
    }

    pub fn subs(&self, ctx: &Ctx, top: bool) -> Vec<crate::view::Sub> {
        if !top {
            return Vec::new();
        }
        self.selected()
            .and_then(|row| crate::plan_brief::subscribe(ctx, &fastctx_client::town::address(row)))
            .into_iter()
            .collect()
    }

    fn items(&self) -> Vec<Item> {
        let residents = self.view.as_ref().map_or(0, |view| view.residents.len());
        (0..residents).map(Item::Resident).collect()
    }

    /// The project's name, as its record gives it.
    pub(super) fn name(&self) -> String {
        self.map.as_ref().map(|map| map.record.name.clone()).unwrap_or_else(|| self.town.to_string())
    }

    /// Whether the project's agents have told it in a description yet.
    fn described(&self) -> bool {
        self.map.as_ref().is_some_and(|map| !map.record.description.trim().is_empty())
    }

    pub fn data(&mut self, ctx: &Ctx, data: Data) -> Act {
        let data = match data {
            Data::Got(got) => {
                let got = match got.downcast::<crate::plan_brief::Update>() {
                    Ok(brief) => {
                        self.summary = Some(brief);
                        return Act::Stay;
                    }
                    Err(got) => got,
                };
                return match got.downcast::<super::project_acts::Came>() {
                    Ok(came) => self.acts_came(ctx, *came),
                    Err(_) => Act::Stay,
                };
            }
            data => data,
        };
        if let Data::Town { view, map } = data {
            let mut failures = Vec::new();
            match view {
                Ok(view) => {
                    let selected = self.selected().map(fastctx_client::town::address);
                    if let Some(address) = selected
                        && let Some(index) = view
                            .residents
                            .iter()
                            .position(|resident| fastctx_client::town::address(resident) == address)
                    {
                        self.list.selected = index;
                    }
                    self.view = Some(view);
                }
                Err(error) => failures.push(error),
            }
            match map {
                Ok(map) => self.map = Some(*map),
                Err(error) => failures.push(error),
            }
            if failures.is_empty() {
                self.had_at = Some(Timestamp::now());
                self.failed = None;
            } else {
                self.failed = Some(failures.join("; "));
            }
            let count = self.items().len();
            self.list.clamp(count);
        }
        Act::Stay
    }

    pub fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.acts_key(ctx, &key);
        }
        let items = self.items();
        let prior = self.list.selected;
        if self.list.key(&key, items.len()) {
            if self.list.selected != prior {
                self.summary = None;
            }
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Char('.') => {
                self.open_acts(ctx);
                Act::Stay
            }
            KeyCode::Enter => match items.get(self.list.selected) {
                Some(Item::Resident(index)) => {
                    let view = self.view.as_ref().expect("items come from the view");
                    let page = talk::TalkPage::new(
                        view.residents[*index].clone(),
                        Some(self.name()),
                        Some(view.machine.clone()),
                    );
                    Act::Push(Page::Talk(Box::new(page)))
                }
                None => Act::Stay,
            },
            KeyCode::Char('p') => {
                let Some(row) = self.selected() else {
                    return Act::Stay;
                };
                let address = fastctx_client::town::address(row);
                let crumbs = vec![self.name(), who::address_name(ctx, &address)];
                let of = crate::places::side::Of { address, crumbs };
                Act::Push(Page::View(Box::new(crate::places::side::plan::PlanPage::new(of))))
            }
            KeyCode::Char('n') => {
                Act::Push(Page::View(Box::new(crate::places::new_talk::NewTalkPage::new(Some(self.town.clone())))))
            }
            KeyCode::Char('e') => match &self.map {
                Some(map) => {
                    Act::Push(Page::Form(Box::new(form::FormPage::edit_project(self.town.clone(), &map.record))))
                }
                None => Act::Stay,
            },
            KeyCode::Char('a') => {
                self.all = !self.all;
                Act::Stay
            }
            // The project as its agents keep it told, read whole.
            KeyCode::Char('d') => match self.map.as_ref().filter(|map| !map.record.description.trim().is_empty()) {
                Some(map) => {
                    let crumbs =
                        vec![ctx.words.world().to_string(), self.name(), ctx.words.project_description().to_string()];
                    let page = crate::places::reading::ReadPage::new(crumbs, "description.md", &map.record.description);
                    Act::Push(Page::View(Box::new(page)))
                }
                None => Act::Stay,
            },
            KeyCode::Char('z') if self.map.is_some() => {
                let source = fastctx_client::archive::Source::Project { project: self.town.clone() };
                crate::places::archive::open(ctx, vec![self.name()], source)
            }
            // The project's notes, where this release keeps them.
            KeyCode::Char('b') if crate::places::notes::offered(ctx) => {
                let shelf = crate::places::notes::Shelf {
                    crumbs: vec![ctx.words.world().to_string(), self.name()],
                    histories: vec![crate::places::notes::History {
                        scope: fastctx_types::history::Scope::Project { project: self.town.clone() },
                        title: String::new(),
                    }],
                };
                Act::Push(Page::View(Box::new(crate::places::notes::list::NotesPage::new(shelf))))
            }
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            _ => Act::Stay,
        }
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let words = &ctx.words;
        let look = &ctx.look;
        let width = crate::pages::width_beside(area);
        let mut side = Vec::new();
        let mut rows = Vec::new();
        let mut item = 0;

        if let Some(map) = &self.map {
            let record = &map.record;
            for line in text::wrap_plain(&record.what, look.text(Role::Text), width) {
                rows.push(Row::new(line));
            }
            let machines: Vec<&str> = record.machines.iter().map(|machine| machine.as_str()).collect();
            let opened = words.opened(
                &writer_name(ctx, &map.opened.by),
                &crate::words::clock(map.opened.at, ctx.now),
                record.version,
            );
            let mut facts = format!("{}  ·  {}  ·  {opened}", self.town, machines.join(" · "));
            if let Some(owner) = self.shared_by(ctx) {
                facts = format!("{facts}  ·  {}", words.project_shared_by(owner.as_str()));
            }
            rows.push(Row::new(quiet(ctx, facts)));
            rows.push(Row::blank());
        }

        if let Some(view) = &self.view {
            let (_, busy) = view.counts();
            let here = view.residents.len();
            let count = if busy > 0 {
                Span::styled(words.here_busy(here, busy), look.text(Role::Alive))
            } else {
                Span::styled(words.here_busy(here, 0), look.text(Role::Muted))
            };
            paint::open_section(&mut rows, paint::section(words.agents(), look).right(count));
            if view.residents.is_empty() {
                rows.push(Row::new(quiet(ctx, words.no_agents_here())));
                rows.push(Row::blank());
            }
            for resident in &view.residents {
                if item == self.list.selected
                    && let Some(room) = crate::pages::sheet_width(area)
                {
                    let address = fastctx_client::town::address(resident);
                    side.push(Row::new(crate::pages::title(ctx, who::address_name(ctx, &address))));
                    side.push(Row::new(quiet(ctx, address.to_string())));
                    side.push(Row::blank());
                    side.push(Row::new(who::second_line(ctx, resident, view.jobs_of(resident).last().copied())));
                    side.push(Row::blank());
                    if let Some(card) = self.summary.as_ref().and_then(|v| v.visible(ctx, &address)) {
                        side.extend(crate::plan_brief::lines(ctx, card, room).into_iter().map(Row::new));
                        side.push(Row::blank());
                    }
                    side.push(Row::new(quiet(ctx, words.pick("p  查看或修改计划", "p  Read or edit plan"))));
                }
                let (mut agent, right) = who::first_line(ctx, resident);
                let title = Line::from(vec![
                    who::mark(ctx, resident),
                    Span::raw("  "),
                    super::title(ctx, who::talk_name(resident)),
                ]);
                rows.push(Row::new(title).right(right).item(item));
                if let Some(mark) = agent.spans.first_mut() {
                    *mark = Span::raw(" ");
                }
                rows.push(Row::new(agent).item(item));
                let jobs = view.jobs_of(resident);
                rows.push(Row::new(who::second_line(ctx, resident, jobs.last().copied())).item(item));
                rows.push(Row::blank());
                item += 1;
            }
            if let fastctx_client::town::Scope::Town { record: None, .. } = &view.scope {
                rows.push(Row::new(quiet(ctx, words.no_record_here(view.machine.as_str()))));
            }
        }

        if let Some(map) = &self.map
            && !map.record.places.is_empty()
        {
            paint::open_section(&mut rows, paint::section(words.places(), look));
            let what_width = map.record.places.iter().map(|place| text::width(&place.what)).max().unwrap_or(0);
            let machine_width =
                map.record.places.iter().map(|place| text::width(place.location.machine.as_str())).max().unwrap_or(0);
            for place in &map.record.places {
                let pad = what_width - text::width(&place.what);
                rows.push(Row::new(Line::from(vec![
                    Span::styled(format!("{}{}   ", place.what, " ".repeat(pad)), look.text(Role::Text)),
                    Span::styled(
                        format!(
                            "{}{}   ",
                            place.location.machine,
                            " ".repeat(machine_width - text::width(place.location.machine.as_str()))
                        ),
                        look.text(Role::Muted),
                    ),
                    Span::styled(place.location.path.clone(), look.text(Role::Link)),
                ])));
            }
            rows.push(Row::blank());
        }

        if let Some(view) = &self.view {
            let unattended = view.unattended();
            if !unattended.is_empty() {
                paint::open_section(&mut rows, paint::section(words.unattended(), look));
                for job in unattended {
                    rows.push(
                        Row::new(Line::from(vec![
                            Span::styled(format!("{}   ", job.job), look.text(Role::Faint)),
                            Span::styled(text::first_line(&job.command), look.text(Role::Text)),
                        ]))
                        .right(quiet(
                            ctx,
                            format!(
                                "{} · {} · {}",
                                job.machine,
                                words.since(job.started_at, ctx.now),
                                words.started_by(
                                    &job.owner
                                        .resident()
                                        .map(|owner| who::address_name(ctx, owner))
                                        .unwrap_or_else(|| job.owner.to_string())
                                )
                            ),
                        )),
                    );
                }
                rows.push(Row::blank());
            }
            paint::open_section(&mut rows, paint::section(words.machines(), look));
            rows.push(Row::new(who::machines_line(ctx, &view.machines)));
        }

        let note = match (&self.failed, self.had_at) {
            _ if self.said.is_some() => self
                .said
                .as_ref()
                .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) }),
            (Some(error), Some(at)) => Some(wrong(
                ctx,
                format!("{}  ·  {}", text::first_line(error), words.as_of(&crate::words::clock(at, ctx.now))),
            )),
            (Some(error), None) => Some(wrong(ctx, text::first_line(error))),
            (None, None) => Some(quiet(ctx, words.asking())),
            (None, Some(_)) => None,
        };
        let page = Sheet {
            place: None,
            crumbs: vec![words.world().to_string(), self.name()],
            right: Line::default(),
            rows,
            keys: vec![
                ("Enter", words.key_talk()),
                ("p", if self.selected().is_some() { words.plan_title() } else { "" }),
                ("n", words.key_new_agent_here()),
                ("e", words.key_edit_project()),
                ("d", if self.described() { words.project_description() } else { "" }),
                ("b", if crate::places::notes::offered(ctx) { words.notes() } else { "" }),
                ("z", if self.map.is_some() { words.pick("导出项目", "Export ZIP") } else { "" }),
                ("a", if self.all { words.key_present_only() } else { words.key_all() }),
                (".", if self.acts(ctx).is_empty() { "" } else { words.key_menu() }),
                ("Esc", words.key_back()),
            ]
            .into_iter()
            .filter(|(_, does)| !does.is_empty())
            .collect(),
            note,
        };
        if side.is_empty() {
            super::sheet(ctx, frame, area, &page, &mut self.list);
        } else {
            sheet_beside(ctx, frame, area, &page, &mut self.list, &side);
        }
        self.acts_draw(ctx, frame, area);
    }
}

/// Who wrote something into the ledger, as the user reads it.
pub fn writer_name(ctx: &Ctx, writer: &Writer) -> String {
    match writer {
        Writer::Page { page } => page.to_string(),
        Writer::User => ctx.words.you().to_string(),
        Writer::Resident { address } => who::address_name(ctx, address),
        Writer::Session { agent } => ctx.words.agent(agent.as_str()),
        Writer::Elsewhere { page } => ctx.words.elsewhere(*page).to_string(),
    }
}
