//! The agents' logins on every machine: each folder a host keeps a login
//! in, with whose it is, its limits, and whether the World's tools are in
//! it and its workbench on; then the folders that look like logins and are
//! not listed yet. A machine is looked through for logins, a folder is
//! named to be looked in, and a login is opened to be read and changed.

pub mod assist;
pub mod calls;
pub mod change;
mod check;
pub mod login;
mod model_menu;
pub mod risk;
pub mod sign_in;
pub mod usage;
mod words;
mod words_assist;
mod words_risk;

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::Written;
use fastctx_types::agents::{AgentLimits, Fact, Integration};
use fastctx_types::logins::{FolderChange, Login, MachineLogins, MachineLoginsHeard, Stage, WorldLogins};
use fastctx_types::{AgentName, MachineName};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Place;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::bar::bar;
use crate::kit::find;
use crate::kit::folders::{FolderPick, Picked};
use crate::kit::narrow::Narrow;
use crate::pages::{List, Page, Sheet, quiet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, Sub, View};

/// A login as the pages of this place know it: where it is, and which.
#[derive(Clone)]
pub struct Key {
    pub machine: MachineName,
    pub agent: AgentName,
    pub dir: PathBuf,
}

impl Key {
    pub fn written(&self) -> Written {
        Written::from(&self.machine)
    }
}

/// Every machine's logins, as last told.
pub(super) enum Came {
    Logins(Result<Box<WorldLogins>, String>),
    /// A machine's logins after something was asked of it, or why not.
    Machine(Result<Box<MachineLogins>, String>),
}

/// One line of the list.
struct Listed<'a> {
    machine: &'a MachineName,
    agent: AgentName,
    login: &'a Login,
    /// It is a candidate: found, and not among the logins yet.
    candidate: bool,
}

#[derive(Default)]
pub struct AgentsPage {
    logins: Option<Box<WorldLogins>>,
    failed: Option<String>,
    narrow: Narrow,
    list: List,
    /// The folder to look in, being chosen on a machine.
    over: Option<(Written, Box<FolderPick>)>,
    said: Option<(String, bool)>,
}

/// The login `key` names among a machine's, and whether it is among the
/// logins or only found.
pub(super) fn find<'a>(logins: &'a MachineLogins, key: &Key) -> Option<(&'a Login, bool)> {
    let of = logins.of(key.agent.as_str())?;
    let by_dir = |login: &&Login| login.dir == key.dir;
    of.listed.iter().find(by_dir).map(|login| (login, true)).or(of
        .candidates
        .iter()
        .find(by_dir)
        .map(|login| (login, false)))
}

/// The agents a machine tells logins of, in the order they are listed.
pub(super) fn agents(logins: &MachineLogins) -> Vec<AgentName> {
    let mut agents: Vec<AgentName> = ["claude", "codex"].iter().filter_map(|agent| agent.parse().ok()).collect();
    agents.extend(logins.others.keys().cloned());
    agents
}

/// A login's limits in a line: a short bar and a share for each window.
pub(super) fn limits_line(ctx: &Ctx, agent: &str, limits: &Fact<AgentLimits>) -> Vec<Span<'static>> {
    let look = &ctx.look;
    let Fact::Known { value: limits } = limits else { return Vec::new() };
    let mut windows: Vec<_> = limits.windows.iter().collect();
    windows.sort_by_key(|window| window.minutes.filter(|minutes| *minutes > 0).unwrap_or(u32::MAX));
    let mut spans = Vec::new();
    for window in windows {
        if !spans.is_empty() {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(
            format!("{} ", ctx.words.model_window(agent, &window.name, window.minutes)),
            look.text(Role::Faint),
        ));
        // Past its reset, what was read of the window no longer holds.
        if window.resets_at.is_some_and(|at| at <= ctx.now) {
            spans.push(Span::styled(ctx.words.limit_reset(), look.text(Role::Faint)));
            continue;
        }
        spans.extend(bar(ctx, f64::from(window.used_tenths) / 1000.0, 6));
        spans.push(Span::styled(format!(" {}%", (window.used_tenths + 5) / 10), look.text(Role::Muted)));
    }
    spans
}

/// A login's fullest window in a line: its name, a short bar, its share.
fn fullest(ctx: &Ctx, agent: &str, limits: &Fact<AgentLimits>) -> Vec<Span<'static>> {
    let look = &ctx.look;
    let Fact::Known { value: limits } = limits else { return Vec::new() };
    // Past its reset, what was read of a window no longer holds.
    let live = limits.windows.iter().filter(|window| window.resets_at.is_none_or(|at| at > ctx.now));
    let Some(window) = live.max_by_key(|window| window.used_tenths) else { return Vec::new() };
    let mut spans = vec![Span::styled(
        format!("{} ", ctx.words.model_window(agent, &window.name, window.minutes)),
        look.text(Role::Faint),
    )];
    spans.extend(bar(ctx, f64::from(window.used_tenths) / 1000.0, 6));
    spans.push(Span::styled(format!(" {:>3}%", (window.used_tenths + 5) / 10), look.text(Role::Muted)));
    spans
}

/// Where a login is, short: the folder's own name, under `~` where it is
/// the dot folder its agent uses by default.
fn home_said(login: &Login) -> String {
    let name = login.dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    if login.default && name.starts_with('.') { format!("~/{name}") } else { name }
}

/// What is said of the login the keys are on, on the sheet beside the
/// list: who it is and where, how it stands, and each of its windows.
fn about(ctx: &Ctx, line: &Listed<'_>) -> Vec<Row> {
    let look = &ctx.look;
    let words = &ctx.words;
    let login = line.login;
    let title = Span::styled(
        words.agent(line.agent.as_str()),
        look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD),
    );
    let mut rows = vec![
        Row::new(Line::from(title)).right(Line::from(Span::styled(whose(login), look.text(Role::Muted)))),
        Row::new(Line::from(Span::styled(login.dir.display().to_string(), look.text(Role::Faint)))),
        Row::blank(),
    ];
    let tools = if login.drift.is_some() {
        Span::styled(words.agents_drift(), look.text(Role::Accent))
    } else {
        let role = if login.integration == Integration::In { Role::Text } else { Role::Muted };
        Span::styled(words.login_tools(login.integration), look.text(role))
    };
    rows.push(crate::pages::field(ctx, words.login_tools_title(), vec![tools]));
    if login.integration == Integration::In {
        let bench = if login.workbench { words.kit_on() } else { words.kit_off() };
        rows.push(crate::pages::field(ctx, words.agents_workbench(), vec![Span::styled(bench, look.text(Role::Text))]));
    }
    if let Some(week) = codex_week(ctx, line) {
        rows.push(crate::pages::field(ctx, words.usage_week(), week));
    }
    if let Fact::Known { value: limits } = &login.limits {
        if line.agent.as_str() == "antigravity" {
            rows.push(Row::new(Line::from(Span::styled(
                format!(
                    "{} · {}",
                    words.read_ago(&words.ago(limits.observed_at, ctx.now)),
                    words.pick("官方未提供账号标识", "Account identity unavailable")
                ),
                look.text(Role::Faint),
            ))));
        }
        let mut windows: Vec<_> = limits.windows.iter().collect();
        windows.sort_by_key(|window| window.minutes.filter(|minutes| *minutes > 0).unwrap_or(u32::MAX));
        if !windows.is_empty() {
            rows.push(Row::blank());
        }
        for window in windows {
            let name = words.model_window(line.agent.as_str(), &window.name, window.minutes);
            let mut value = Vec::new();
            let mut right = Line::default();
            if window.resets_at.is_some_and(|at| at <= ctx.now) {
                value.push(Span::styled(words.limit_reset(), look.text(Role::Faint)));
            } else {
                value.extend(bar(ctx, f64::from(window.used_tenths) / 1000.0, 16));
                value.push(Span::styled(format!("  {}%", (window.used_tenths + 5) / 10), look.text(Role::Text)));
                if let Some(at) = window.resets_at {
                    right = Line::from(Span::styled(crate::words::clock(at, ctx.now), look.text(Role::Faint)));
                }
            }
            rows.push(crate::pages::field(ctx, &name, value).right(right));
        }
    }
    rows
}

/// Use the existing reader projection without fetching a report for every login.
fn codex_week(ctx: &Ctx, line: &Listed<'_>) -> Option<Vec<Span<'static>>> {
    let login = line.login;
    let (spent, amount) = if let Some(personal) = &login.mine {
        let figure = personal.figure?.0 as f64;
        let home = (!login.default).then_some(login.dir.as_path());
        let (_, grant) = crate::reach::lent(ctx.world.as_ref()?, line.machine, &line.agent, home)?;
        if personal.ends.is_some_and(|at| at <= ctx.now) {
            return None;
        }
        (figure * f64::from(personal.week) / 1000.0, figure * f64::from(grant.share.unwrap_or(100)) / 100.0)
    } else {
        let ledger = login.ledger.as_ref()?;
        ledger.codex_base?;
        if ledger.ends.is_some_and(|at| at <= ctx.now) {
            return None;
        }
        let total = ledger.total?;
        (total.spent.0 as f64, total.figure.0 as f64)
    };
    let part = spent / amount.max(1.0);
    let mut values = bar(ctx, part.clamp(0.0, 1.0), 6);
    values.push(Span::styled(
        format!(" ≈{:.0}%  ${:.2} / ${:.2}", part * 100.0, spent / 1e6, amount / 1e6),
        ctx.look.text(Role::Muted),
    ));
    Some(values)
}

/// Whose a login is, as far as it tells: the address, then the plan.
pub(super) fn whose(login: &Login) -> String {
    let Some(Fact::Known { value: who }) = login.identity.as_ref().map(|identity| &identity.who) else {
        return String::new();
    };
    [who.email.clone(), who.plan.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

impl AgentsPage {
    pub fn new() -> Self {
        Self::default()
    }

    fn retained(&self, machine: &MachineName) -> bool {
        self.logins.iter().flat_map(|logins| &logins.machines).any(|answer| {
            matches!(answer, MachineLoginsHeard::Answered { logins, observation: Some(told) }
                if logins.machine == *machine && (told.retained_at.is_some() || !told.unanswered.is_empty()))
        })
    }

    /// The machines that answered, with their logins.
    fn machines(&self) -> Vec<&MachineLogins> {
        self.logins
            .iter()
            .flat_map(|logins| logins.machines.iter())
            .filter_map(|machine| match machine {
                MachineLoginsHeard::Answered { logins, .. } => Some(logins.as_ref()),
                _ => None,
            })
            .collect()
    }

    /// The lines listed: each machine's logins by agent, then what it found
    /// that is not a login yet; those that answer what narrows them.
    fn listed(&self, ctx: &Ctx) -> Vec<Listed<'_>> {
        let query = self.narrow.query();
        let mut listed = Vec::new();
        for machine in self.machines() {
            for agent in agents(machine) {
                let Some(of) = machine.of(agent.as_str()) else { continue };
                let lines =
                    of.listed.iter().map(|login| (login, false)).chain(of.candidates.iter().map(|login| (login, true)));
                for (login, candidate) in lines {
                    let said = format!(
                        "{} {} {} {}",
                        ctx.words.agent(agent.as_str()),
                        machine.machine,
                        login.dir.display(),
                        whose(login)
                    );
                    if find::score(query, &said).is_some() {
                        listed.push(Listed { machine: &machine.machine, agent: agent.clone(), login, candidate });
                    }
                }
            }
        }
        listed
    }

    /// The machine the keys are on: that of the login chosen, else the
    /// first that answered.
    fn machine_under(&self, ctx: &Ctx) -> Option<MachineName> {
        self.listed(ctx)
            .get(self.list.selected)
            .map(|listed| listed.machine.clone())
            .or_else(|| self.machines().first().map(|machine| machine.machine.clone()))
    }

    /// Takes a machine's logins as they stand after something was done.
    fn take(&mut self, told: MachineLogins) {
        let Some(logins) = &mut self.logins else { return };
        for machine in &mut logins.machines {
            if let MachineLoginsHeard::Answered { logins, .. } = machine
                && logins.machine == told.machine
            {
                **logins = told;
                return;
            }
        }
    }
}

impl View for AgentsPage {
    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top {
            return Vec::new();
        }
        vec![super::inventory::follow(|world| async move { world.agent_logins_at_once(None).await }, Came::Logins)]
    }

    fn typing(&self) -> bool {
        self.narrow.typing() || self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some((_, pick)) = &mut self.over {
            return pick.paste(&pasted).map_or(Act::Stay, Act::Ask);
        }
        if self.narrow.paste(&pasted) {
            self.list.selected = 0;
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let got = match &mut self.over {
            Some((_, pick)) => match pick.got(got) {
                Ok(()) => return Act::Stay,
                Err(got) => got,
            },
            None => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Logins(Ok(logins)) => {
                let current = self
                    .listed(ctx)
                    .get(self.list.selected)
                    .map(|row| (row.machine.clone(), row.agent.clone(), row.login.dir.clone()));
                self.logins = Some(logins);
                if let Some((machine, agent, dir)) = current {
                    let position = self
                        .listed(ctx)
                        .iter()
                        .position(|row| *row.machine == machine && row.agent == agent && row.login.dir == dir);
                    if let Some(position) = position {
                        self.list.selected = position;
                    }
                }
                self.failed = None;
            }
            Came::Logins(Err(why)) => self.failed = Some(why),
            Came::Machine(Ok(logins)) => {
                self.said = None;
                self.take(*logins);
            }
            Came::Machine(Err(why)) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some((machine, pick)) = &mut self.over {
            match pick.key(ctx, &key) {
                Picked::Nothing => {}
                Picked::Left => self.over = None,
                Picked::Ask(ask) => return Act::Ask(ask),
                Picked::Took(folder) => {
                    let machine = machine.clone();
                    self.over = None;
                    let Some(folder) = folder else { return Act::Stay };
                    self.said = Some((words.kit_working().to_string(), false));
                    return Act::Ask(Ask::new(move |world| async move {
                        Came::Machine(
                            world
                                .agent_folder(machine, PathBuf::from(folder), FolderChange::Choose)
                                .await
                                .map(Box::new)
                                .map_err(|error| error.to_string()),
                        )
                    }));
                }
            }
            return Act::Stay;
        }
        if self.narrow.key(&key) {
            self.list.selected = 0;
            return Act::Stay;
        }
        let count = self.listed(ctx).len();
        if self.list.key(&key, count) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        if matches!(key.code, KeyCode::Char('s' | 'a'))
            && self.machine_under(ctx).is_some_and(|target| self.retained(&target))
        {
            self.said = Some((words.inventory_previous().to_string(), false));
            return Act::Stay;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => Act::Quit,
            KeyCode::Enter => match self.listed(ctx).get(self.list.selected) {
                Some(listed) => {
                    let key = Key {
                        machine: listed.machine.clone(),
                        agent: listed.agent.clone(),
                        dir: listed.login.dir.clone(),
                    };
                    Act::Push(Page::View(Box::new(login::LoginPage::new(key))))
                }
                None => Act::Stay,
            },
            // Looks through the machine for logins, or stops looking.
            KeyCode::Char('s') => {
                let Some(machine) = self.machine_under(ctx) else { return Act::Stay };
                let scanning =
                    self.machines().iter().find(|logins| logins.machine == machine).is_some_and(|logins| {
                        matches!(logins.scan.as_ref().map(|scan| &scan.usual), Some(Stage::Running))
                    });
                self.said = Some((words.kit_working().to_string(), false));
                Act::Ask(Ask::new(move |world| async move {
                    Came::Machine(
                        world
                            .scan_agents(Written::from(&machine), scanning)
                            .await
                            .map(Box::new)
                            .map_err(|error| error.to_string()),
                    )
                }))
            }
            // A folder to look in for logins, chosen on the machine.
            KeyCode::Char('a') => {
                let Some(machine) = self.machine_under(ctx) else { return Act::Stay };
                let machine = Written::from(&machine);
                let (pick, ask) = FolderPick::new(words.agents_pick_folder(), machine.clone(), None, false);
                self.over = Some((machine, Box::new(pick)));
                Act::Ask(ask)
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let listed = self.listed(ctx);
        let mut rows = self.narrow.rows(ctx);
        match (&self.logins, &self.failed) {
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.new_agents_reading()))),
            (Some(_), _) if listed.is_empty() && self.narrow.is_on() => {
                rows.push(Row::new(quiet(ctx, words.kit_none_found())));
            }
            _ => {}
        }
        let mut machine_shown: Option<&MachineName> = None;
        let names = listed.iter().map(|line| text::width(&words.agent(line.agent.as_str()))).max().unwrap_or(0);
        for (item, line) in listed.iter().enumerate() {
            // Each machine's logins under its name, with how its scan goes.
            if machine_shown != Some(line.machine) {
                machine_shown = Some(line.machine);
                let scan = self
                    .machines()
                    .into_iter()
                    .find(|logins| logins.machine == *line.machine)
                    .and_then(|logins| logins.scan.as_ref());
                let scanning = match scan.map(|scan| &scan.usual) {
                    _ if self.retained(line.machine) => words.inventory_previous().to_string(),
                    Some(Stage::Running) => words.agents_scanning().to_string(),
                    Some(Stage::Failed { reason, .. }) => text::first_line(reason),
                    _ => String::new(),
                };
                let title = paint::section(line.machine.as_str(), look);
                paint::open_section(&mut rows, title.right(Line::from(Span::styled(scanning, look.text(Role::Muted)))));
            }
            let login = line.login;
            // One the World's tools are not in steps back; one that needs a
            // look says so, and the rest say how full their fullest window
            // is.
            let (name, home) = if line.candidate {
                (look.text(Role::Faint), look.text(Role::Faint))
            } else {
                (look.text(Role::Text).add_modifier(ratatui::style::Modifier::BOLD), look.text(Role::Muted))
            };
            let agent = words.agent(line.agent.as_str());
            let left = vec![
                Span::styled(format!("{agent}{}", " ".repeat(names.saturating_sub(text::width(&agent)) + 2)), name),
                Span::styled(home_said(login), home),
            ];
            let right = if login.refresh_pending.is_some() {
                vec![Span::styled(words.inventory_previous(), look.text(Role::Muted))]
            } else if line.candidate && login.integration != Integration::Old {
                vec![Span::styled(words.login_tools(Integration::Out), look.text(Role::Faint))]
            } else if login.integration != Integration::In {
                vec![Span::styled(words.login_tools(login.integration), look.text(Role::Caution))]
            } else if login.drift.is_some() {
                vec![Span::styled(words.agents_drift(), look.text(Role::Accent))]
            } else {
                let reported = fullest(ctx, line.agent.as_str(), &login.limits);
                if reported.is_empty() { codex_week(ctx, line).unwrap_or_default() } else { reported }
            };
            rows.push(Row::new(Line::from(left)).right(Line::from(right)).item(item));
        }
        // The machines that did not answer.
        let silent: Vec<String> = self
            .logins
            .iter()
            .flat_map(|logins| logins.machines.iter())
            .filter_map(|machine| match machine {
                MachineLoginsHeard::Asking { machine, .. } => Some(format!("{machine}（{}）", words.kit_working())),
                MachineLoginsHeard::Offline { machine, .. } => Some(format!("{machine}（{}）", words.offline())),
                MachineLoginsHeard::NoAnswer { machine, .. } => Some(format!("{machine}（{}）", words.no_answer())),
                _ => None,
            })
            .collect();
        if !silent.is_empty() {
            rows.push(Row::blank());
            rows.push(Row::new(quiet(ctx, words.now_untold(&silent.join("、")))));
        }
        // What is said of the login the keys are on, beside the list.
        let count = listed.len();
        let beside = listed
            .get(self.list.selected.min(count.saturating_sub(1)))
            .map(|line| about(ctx, line))
            .unwrap_or_default();
        self.list.clamp(count);
        let mut keys = Vec::new();
        if self.narrow.typing() {
            keys.push(("Enter", words.kit_confirm()));
            keys.push(("Esc", words.kit_cancel()));
        } else {
            keys.push(("Enter", words.key_open()));
            keys.push(("s", words.agents_key_scan()));
            keys.push(("a", words.agents_key_folder()));
            keys.push(("/", words.key_narrow()));
            keys.push(("Tab", words.key_places()));
            keys.push(("q", words.key_quit()));
        }
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: Some(Place::Agents), crumbs: Vec::new(), right: Line::default(), rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        self.narrow.caret(ctx, frame, area);
        if let Some((_, pick)) = &mut self.over {
            pick.draw(ctx, frame, area);
        }
    }
}
