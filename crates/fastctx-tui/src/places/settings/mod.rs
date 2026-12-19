//! What is set for the account an agent works for: its skills, its MCP
//! servers, the model and the preferences each host starts with, the
//! prompts every agent of a family reads, Claude's subagents, the models
//! that work together, and how memory is managed. Each has a page of its own; the account is chosen where
//! this computer is logged in to several. Under them, this computer's own
//! settings (`here.rs`).

pub mod collab;
mod collab_preset;
mod here;
mod mcp;
mod mcp_auth;
mod mcp_form;
mod mcp_import;
mod mcp_machines;
mod memories;
pub mod prefs;
mod profile;
pub mod prompt;
mod retained;
mod skill;
mod skill_md;
pub mod skills;
pub(crate) mod storage;
mod subagent;
pub mod subagents;
mod sync;
mod tasks;
pub mod text_page;
mod uninstall;
mod update;
mod words;
mod words_collab;
mod words_here;
mod words_mcp;
mod words_skills;
mod words_sync;
mod words_uninstall;
mod words_update;

use std::sync::Mutex;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::HubId;
use fastctx_types::mcp::ProfileView;
use fastctx_types::profile::Subagents;
use fastctx_types::{AccountName, HubName};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Place;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Page, Sheet, quiet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// The account whose settings are shown, and its hub as the World is asked
/// of it: by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Who {
    pub hub: HubName,
    pub id: HubId,
    pub account: AccountName,
}

/// The account last chosen, for as long as the program runs.
static CHOSEN: Mutex<Option<(HubId, AccountName)>> = Mutex::new(None);

/// Every account this computer is logged in to, hub by hub.
pub fn accounts(ctx: &Ctx) -> Vec<Who> {
    let Some(world) = &ctx.world else { return Vec::new() };
    world
        .accounts
        .hubs
        .iter()
        .flat_map(|hub| {
            hub.logins.iter().map(|account| Who {
                hub: hub.name.clone(),
                id: hub.hub.clone(),
                account: account.clone(),
            })
        })
        .collect()
}

/// The account the pages show: the one chosen while it is still logged in,
/// else the first.
pub fn who(ctx: &Ctx) -> Option<Who> {
    let accounts = accounts(ctx);
    let chosen = CHOSEN.lock().expect("the account chosen").clone();
    accounts
        .iter()
        .find(|who| chosen.as_ref().is_some_and(|(hub, account)| who.id == *hub && who.account == *account))
        .or(accounts.first())
        .cloned()
}

pub(super) fn memory_available(ctx: &Ctx) -> bool {
    who(ctx).is_some_and(|selected| {
        ctx.world
            .as_ref()
            .is_some_and(|world| world.accounts.hubs.iter().any(|hub| hub.hub == selected.id && hub.automatic_memory))
    })
}

pub(super) fn memory(ctx: &Ctx) -> Page {
    match who(ctx) {
        Some(who) if memory_available(ctx) => Page::View(Box::new(memories::Memories::new(Vec::new(), who, ctx))),
        _ => Page::View(Box::new(SettingsPage::new())),
    }
}

fn choose(who: &Who) {
    *CHOSEN.lock().expect("the account chosen") = Some((who.id.clone(), who.account.clone()));
}

/// One of the things set, a line each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Claude,
    Codex,
    Antigravity,
    PromptClaude,
    PromptCodex,
    /// Claude's subagents.
    Subagents,
    /// The models that work together.
    Collab,
    /// The account's skills, and those found on its computers.
    Skills,
    /// The account's MCP servers.
    Mcp,
    Tasks,
    Notes,
}

enum Came {
    Profile(Result<Box<ProfileView>, String>),
    /// Whether the account keeps notes.
    Notes(Result<bool, String>),
    /// Whether its models work together, and how many presets are on.
    Collab(Result<(bool, usize), String>),
    /// How many skills of its own it has in use.
    Skills(Result<usize, String>),
    /// How many MCP servers it has.
    Mcp(Result<usize, String>),
    /// Notes were switched, or why not.
    Switched(Result<bool, String>),
}

pub struct SettingsPage {
    /// The account what was read is of.
    read_for: Option<Who>,
    profile: Option<Result<Box<ProfileView>, String>>,
    notes: Option<Result<bool, String>>,
    collab: Option<Result<(bool, usize), String>>,
    skills: Option<Result<usize, String>>,
    mcp: Option<Result<usize, String>>,
    list: List,
    whose: Option<Menu<usize>>,
    sure: Option<Confirm>,
    said: Option<(String, bool)>,
    /// This computer's own settings, under the account's.
    here: here::Here,
}

impl SettingsPage {
    pub fn new() -> Self {
        Self {
            read_for: None,
            profile: None,
            notes: None,
            collab: None,
            skills: None,
            mcp: None,
            list: List::default(),
            whose: None,
            sure: None,
            said: None,
            here: here::Here::default(),
        }
    }

    /// The lines there are: notes are kept by a computer in no network too.
    fn sections(&self, ctx: &Ctx) -> Vec<Section> {
        let mut sections = Vec::new();
        if who(ctx).is_some() {
            sections.extend([
                Section::Claude,
                Section::Codex,
                Section::Antigravity,
                Section::PromptClaude,
                Section::PromptCodex,
                Section::Subagents,
                Section::Collab,
                Section::Skills,
                Section::Mcp,
            ]);
            if who(ctx).is_some_and(|who| {
                ctx.world.as_ref().is_some_and(|world| {
                    world.accounts.hubs.iter().any(|hub| hub.hub == who.id && hub.background_codex)
                })
            }) {
                sections.push(Section::Tasks);
            }
        }
        if !memory_available(ctx) {
            sections.push(Section::Notes);
        }
        sections
    }

    /// Reads what the lines say for the account shown.
    fn read(&mut self, ctx: &Ctx) -> Vec<Ask> {
        let who = who(ctx);
        self.read_for = who.clone();
        let mut asks = Vec::new();
        if let Some(who) = who.clone() {
            asks.push(Ask::new(
                move |world| async move { Came::Profile(profile::read(&world, &who).await.map(Box::new)) },
            ));
        }
        if let Some(who) = who.clone() {
            asks.push(Ask::new(move |world| async move {
                let read = collab::read(&world, &who).await;
                Came::Collab(read.map(|view| (view.collab.on, view.collab.callees.len())))
            }));
        }
        if let Some(who) = who.clone() {
            asks.push(Ask::new(move |world| async move { Came::Skills(skills::count(&world, &who).await) }));
        }
        if let Some(who) = who.clone() {
            asks.push(Ask::new(move |world| async move { Came::Mcp(mcp::count(&world, &who).await) }));
        }
        if !memory_available(ctx) {
            let (hub, account) = who.map(|who| (Some(who.hub), Some(who.account))).unwrap_or_default();
            asks.push(Ask::new(move |world| async move {
                let read = world.history_switch_read(hub, account).await;
                Came::Notes(read.map(|switch| switch.on).map_err(|error| error.to_string()))
            }));
        }
        asks.extend(self.here.read());
        asks
    }

    fn switch_notes(&self, ctx: &Ctx, on: bool) -> Act {
        let (hub, account) = who(ctx).map(|who| (Some(who.hub), Some(who.account))).unwrap_or_default();
        Act::Ask(Ask::new(move |world| async move {
            let written = world.history_switch_write(hub, account, on).await;
            Came::Switched(written.map(|()| on).map_err(|error| error.to_string()))
        }))
    }

    fn open(&mut self, ctx: &Ctx, section: Section) -> Act {
        let words = &ctx.words;
        let crumbs = vec![words.settings().to_string()];
        let page: Box<dyn View> = match (section, who(ctx)) {
            (Section::Claude, Some(who)) => Box::new(prefs::PrefsPage::new(crumbs, who, prefs::Host::Claude)),
            (Section::Antigravity, Some(who)) => Box::new(prefs::PrefsPage::new(crumbs, who, prefs::Host::Antigravity)),
            (Section::Codex, Some(who)) => Box::new(prefs::PrefsPage::new(crumbs, who, prefs::Host::Codex)),
            (Section::PromptClaude, Some(who)) => Box::new(prompt::page(ctx, crumbs, who, prompt::Family::Claude)),
            (Section::PromptCodex, Some(who)) => Box::new(prompt::page(ctx, crumbs, who, prompt::Family::Codex)),
            (Section::Subagents, Some(who)) => Box::new(subagents::SubagentsPage::new(crumbs, who, words.subagents())),
            (Section::Collab, Some(who)) => Box::new(collab::CollabPage::new(crumbs, who, words.collab())),
            (Section::Skills, Some(who)) => {
                Box::new(skills::SkillsPage::new(crumbs, who, &words.settings_section(Section::Skills)))
            }
            (Section::Mcp, Some(who)) => {
                Box::new(mcp::McpPage::new(crumbs, who, &words.settings_section(Section::Mcp)))
            }
            (Section::Tasks, Some(who)) => Box::new(tasks::Tasks::new(crumbs, who, ctx)),
            (Section::Notes, _) => {
                // Turned on at once; turned off after being asked.
                return match &self.notes {
                    Some(Ok(true)) => {
                        let confirm =
                            Confirm::new(words.notes_off_title(), words.notes_off_what(), words.risk_turn_off());
                        self.sure = Some(confirm);
                        Act::Stay
                    }
                    Some(Ok(false)) => self.switch_notes(ctx, true),
                    _ => Act::Stay,
                };
            }
            _ => return Act::Stay,
        };
        Act::Push(Page::View(page))
    }
}

impl Default for SettingsPage {
    fn default() -> Self {
        Self::new()
    }
}

impl View for SettingsPage {
    fn start(&mut self, ctx: &Ctx) -> Vec<Ask> {
        self.read(ctx)
    }

    fn shown(&mut self, ctx: &Ctx) -> Vec<Ask> {
        self.read(ctx)
    }

    fn typing(&self) -> bool {
        self.whose.is_some() || self.sure.is_some() || self.here.open()
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        if self.here.typing() {
            self.here.paste(&text);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let came = match got.downcast::<Came>() {
            Ok(came) => came,
            Err(got) => {
                return match got.downcast::<here::HereCame>() {
                    Ok(came) => self.here.got(ctx, *came),
                    Err(_) => Act::Stay,
                };
            }
        };
        match *came {
            Came::Profile(profile) => self.profile = Some(profile),
            Came::Notes(notes) => self.notes = Some(notes),
            Came::Collab(collab) => self.collab = Some(collab),
            Came::Skills(skills) => self.skills = Some(skills),
            Came::Mcp(mcp) => self.mcp = Some(mcp),
            Came::Switched(Ok(on)) => {
                self.sure = None;
                self.notes = Some(Ok(on));
                let said = if on { words.notes_on_said() } else { words.notes_off_said() };
                self.said = Some((said.to_string(), false));
            }
            Came::Switched(Err(why)) => match &mut self.sure {
                Some(confirm) => confirm.failed(crate::problem::said(&ctx.words, &why)),
                None => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some(menu) = &mut self.whose {
            match menu.key(&key) {
                Chose::Nothing => {}
                Chose::Left => self.whose = None,
                Chose::Took(at) => {
                    self.whose = None;
                    if let Some(who) = accounts(ctx).get(at) {
                        choose(who);
                        self.profile = None;
                        self.notes = None;
                        self.collab = None;
                        self.skills = None;
                        self.mcp = None;
                        return Act::All(self.read(ctx).into_iter().map(Act::Ask).collect());
                    }
                }
            }
            return Act::Stay;
        }
        if let Some(confirm) = &mut self.sure {
            match confirm.key(&key) {
                Answer::Nothing => {}
                Answer::Left => self.sure = None,
                Answer::Go => {
                    confirm.working();
                    return self.switch_notes(ctx, false);
                }
            }
            return Act::Stay;
        }
        if self.here.open() {
            return self.here.key(ctx, &key);
        }
        let sections = self.sections(ctx);
        let lines = self.here.lines(ctx);
        if self.list.key(&key, sections.len() + lines.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        self.here.said = None;
        match key.code {
            KeyCode::Enter => match sections.get(self.list.selected) {
                Some(section) => self.open(ctx, *section),
                None => match lines.get(self.list.selected - sections.len()) {
                    Some(line) => self.here.begin(ctx, *line, vec![words.settings().to_string()]),
                    None => Act::Stay,
                },
            },
            KeyCode::Char('u') if accounts(ctx).len() > 1 => {
                let items = accounts(ctx)
                    .iter()
                    .enumerate()
                    .map(|(at, who)| Item::new(format!("{}  ·  {}", who.account, who.hub), at))
                    .collect();
                self.whose = Some(Menu::new(words.settings_account(), items));
                Act::Stay
            }
            KeyCode::Char('q') => Act::Quit,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        // The account shown changed under the page: what was read is of
        // another.
        let who = who(ctx);
        let stale = self.read_for != who;
        let profile = self.profile.as_ref().filter(|_| !stale);
        let mut rows = Vec::new();
        let sections = self.sections(ctx);
        if who.is_none() {
            rows.push(Row::new(quiet(ctx, words.settings_alone())));
            rows.push(Row::blank());
        }
        paint::open_section(&mut rows, paint::section(words.settings_talks(), look));
        let width = crate::pages::width_beside(area);
        let room = crate::pages::sheet_width(area).unwrap_or(width);
        let mut beside = Vec::new();
        for (item, section) in sections.iter().enumerate() {
            let name = words.settings_section(*section);
            let said: (String, Role) = match section {
                Section::Tasks => (words.pick("两项可选", "Optional").into(), Role::Muted),
                Section::Notes => match self.notes.as_ref().filter(|_| !stale) {
                    Some(Ok(true)) => (words.kit_on().to_string(), Role::Text),
                    Some(Ok(false)) => (words.kit_off().to_string(), Role::Text),
                    Some(Err(why)) => (text::first_line(why), Role::Wrong),
                    None => (words.lines_reading().to_string(), Role::Faint),
                },
                Section::Skills => match self.skills.as_ref().filter(|_| !stale) {
                    Some(Ok(count)) => (words.skills_summary(*count), Role::Text),
                    Some(Err(why)) => (text::first_line(why), Role::Wrong),
                    None => (words.lines_reading().to_string(), Role::Faint),
                },
                Section::Mcp => match self.mcp.as_ref().filter(|_| !stale) {
                    Some(Ok(count)) => (words.mcp_summary(*count), Role::Text),
                    Some(Err(why)) => (text::first_line(why), Role::Wrong),
                    None => (words.lines_reading().to_string(), Role::Faint),
                },
                Section::Collab => match self.collab.as_ref().filter(|_| !stale) {
                    Some(Ok((on, presets))) => (words.collab_summary(*on, *presets), Role::Text),
                    Some(Err(why)) => (text::first_line(why), Role::Wrong),
                    None => (words.lines_reading().to_string(), Role::Faint),
                },
                _ => match profile {
                    Some(Ok(view)) if !view.kept => (words.settings_older_hub().to_string(), Role::Caution),
                    Some(Ok(view)) => (
                        match section {
                            Section::Antigravity if !view.antigravity_preferences => {
                                words.settings_older_hub().to_string()
                            }
                            Section::Antigravity => words
                                .settings_set_count(view.profile.antigravity.as_ref().map_or(0, |table| table.len())),
                            Section::Claude => words.settings_set_count(view.profile.claude.len()),
                            Section::Codex => words.settings_set_count(view.profile.codex.len()),
                            Section::PromptClaude => {
                                words.settings_prompt_size(prompt::written(view, prompt::Family::Claude).len())
                            }
                            // Those Fastctx carries until the account changes one.
                            Section::Subagents => match &view.profile.subagents {
                                Some(own) => words.subagents_count(own.agents.len(), true),
                                None => words.subagents_count(Subagents::default().agents.len(), false),
                            },
                            _ => words.settings_prompt_size(prompt::written(view, prompt::Family::Codex).len()),
                        },
                        Role::Text,
                    ),
                    Some(Err(why)) => (text::first_line(why), Role::Wrong),
                    None => (words.lines_reading().to_string(), Role::Faint),
                },
            };
            // What it is and how it stands, beside the list where the
            // screen has room; in the row itself where it has not.
            let about = words.settings_about(*section);
            if item == self.list.selected {
                beside = vec![Row::new(Line::from(crate::pages::title(ctx, name.clone())))];
                beside.extend(text::wrap_plain(about, faint, room).into_iter().map(Row::new));
                beside.push(Row::blank());
                beside.extend(text::wrap_plain(&said.0, look.text(said.1), room).into_iter().map(Row::new));
            }
            let value = Span::styled(said.0, look.text(if said.1 == Role::Text { Role::Muted } else { said.1 }));
            rows.push(crate::pages::led(ctx, vec![Span::styled(name, look.text(Role::Text))], value, width).item(item));
        }
        // This computer's own, under the account's.
        let lines = self.here.lines(ctx);
        paint::open_section(&mut rows, paint::section(words.here_title(), look));
        for (at, line) in lines.iter().enumerate() {
            let item = sections.len() + at;
            let name = here::Here::name(words, *line);
            let said = self.here.said(ctx, *line);
            if item == self.list.selected.min(sections.len() + lines.len() - 1) {
                beside = vec![Row::new(Line::from(crate::pages::title(ctx, name)))];
                beside.extend(text::wrap_plain(here::Here::about(words, *line), faint, room).into_iter().map(Row::new));
                beside.push(Row::blank());
                beside.extend(text::wrap_plain(&said.0, look.text(said.1), room).into_iter().map(Row::new));
            }
            let value = Span::styled(said.0, look.text(if said.1 == Role::Text { Role::Muted } else { said.1 }));
            rows.push(crate::pages::led(ctx, vec![Span::styled(name, look.text(Role::Text))], value, width).item(item));
        }
        self.list.clamp(sections.len() + lines.len());
        let mut keys = vec![("Enter", words.kit_change())];
        if accounts(ctx).len() > 1 {
            keys.push(("u", words.settings_account()));
        }
        keys.push(("Tab", words.key_places()));
        keys.push(("q", words.key_quit()));
        let right = match &who {
            Some(who) => Line::from(Span::styled(format!("{}  ·  {}", who.account, who.hub), muted)),
            None => Line::default(),
        };
        let note = self
            .said
            .as_ref()
            .or(self.here.said.as_ref())
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: Some(Place::Settings), crumbs: Vec::new(), right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        if let Some(menu) = &mut self.whose {
            menu.draw(ctx, frame, area);
        }
        if let Some(confirm) = &mut self.sure {
            confirm.draw(ctx, frame, area);
        }
        self.here.draw(ctx, frame, area);
    }
}
