//! The models that work together for the account: whether its agents may
//! ask colleagues at all, which of its logins may (the callers), the
//! presets a caller is offered, each turned on or kept off, how many
//! colleagues one conversation has at work at once, and the rules every
//! preset is given. Each change is written at once on the settings as they
//! stand.

use std::num::NonZeroU32;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::agents::{AgentFacts, AgentModel, Fact, HomeFound, Integration, LoginStatus, MachineAgents};
use fastctx_types::collab::{AgentLogin, AtOnce, Callee, Collab, CollabView};
use fastctx_types::collab_presets::{Kind, Preset};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Who;
use super::collab_preset::PresetPage;
use super::text_page::{Read, Saved, Text, TextPage, Ways};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// How many times a change is made again on the settings as another device
/// left them meanwhile.
const WRITES: usize = 3;

/// The agents whose logins ask colleagues, and are asked as them.
const AGENTS: [&str; 3] = ["claude", "codex", "antigravity"];

/// How many colleagues at once a conversation may be set to.
pub(super) const AT_ONCE: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];

/// What a scout runs with unless told otherwise: quick, and many at once.
const SCOUT_EFFORT: &str = "low";
const SCOUT_AT_ONCE: u32 = 8;

/// A login a preset runs in, or one that asks colleagues: where it is,
/// whose, and the models its machine told.
#[derive(Clone)]
pub(super) struct Known {
    pub login: AgentLogin,
    pub who: String,
    pub models: Vec<AgentModel>,
}

impl Known {
    /// "Codex · desktop · ada@example.com".
    pub fn label(&self, ctx: &Ctx) -> String {
        format!("{} · {} · {}", ctx.words.agent(self.login.agent.as_str()), self.login.machine, self.who)
    }
}

/// A login an agent can start in and the World uses: its program is there,
/// it is not known to be logged out, and the World's tools are in it.
fn usable(facts: &AgentFacts) -> bool {
    let installed =
        !matches!(&facts.program, Fact::Known { value } if value.as_ref().is_none_or(|program| !program.exists));
    let logged_out = matches!(&facts.login, Fact::Known { value: LoginStatus::LoggedOut });
    let listed = matches!(&facts.integration, Fact::Known { value: Integration::In });
    installed && !logged_out && listed
}

/// The logins of every agent the account may use, from what their machines
/// say.
pub(super) async fn known(world: &World) -> Vec<Known> {
    let mut known = Vec::new();
    let machines = world.agents(None).await.map(|agents| agents.machines).unwrap_or_default();
    for machine in machines {
        let MachineAgents::Answered { reply, .. } = machine else { continue };
        for facts in reply.agents.iter().filter(|facts| AGENTS.contains(&facts.agent.as_str()) && usable(facts)) {
            let usual = facts.home.as_ref().is_none_or(|home| home.found == HomeFound::Default);
            let home = facts.home.as_ref().filter(|_| !usual).map(|home| home.dir.clone());
            let email = match &facts.account {
                Fact::Known { value } => value.email.clone(),
                _ => None,
            };
            // Its folder's name where no account is told.
            let folder = facts
                .home
                .as_ref()
                .and_then(|home| home.dir.file_name())
                .map(|name| name.to_string_lossy().into_owned());
            known.push(Known {
                login: AgentLogin { machine: reply.machine.clone(), agent: facts.agent.clone(), home },
                who: email.or(folder).unwrap_or_default(),
                models: match &facts.models {
                    Fact::Known { value } => value.clone(),
                    _ => Vec::new(),
                },
            });
        }
    }
    // Codex's first, then Claude Code's, then Antigravity's.
    let order = |agent: &str| AGENTS.iter().position(|one| *one == agent).map_or(3, |at| [1, 0, 2][at]);
    known.sort_by_key(|one| order(one.login.agent.as_str()));
    known
}

pub(super) async fn read(world: &World, who: &Who) -> Result<CollabView, String> {
    world.collab_read(Some(who.hub.clone()), Some(who.account.clone())).await.map_err(|error| error.to_string())
}

/// Reads the settings, makes of them what `make` says and writes that;
/// where they were written elsewhere meanwhile, again on what stands now.
pub(super) async fn change(
    world: &World,
    who: &Who,
    make: impl Fn(&CollabView) -> Result<Collab, String>,
) -> Result<CollabView, String> {
    let mut why = String::new();
    for _ in 0..WRITES {
        let mut view = read(world, who).await?;
        let collab = make(&view)?;
        collab.validate()?;
        let written = world.collab_write(Some(who.hub.clone()), Some(who.account.clone()), collab.clone()).await;
        match written {
            Ok(version) => {
                view.collab = Collab { version, ..collab };
                return Ok(view);
            }
            Err(error) => {
                why = error.to_string();
                if !why.contains("model collaboration changed") {
                    break;
                }
            }
        }
    }
    Err(why)
}

/// The settings as a client that knows presets writes them: every callee
/// says its preset, one written before them taking the account's text for
/// callers as its own; machines from before presets go on giving callers
/// the first reviewer's.
fn said(mut collab: Collab) -> Collab {
    let own = collab.prompt.clone();
    let preset = |callee: &mut Callee| {
        if callee.preset.is_none() {
            callee.preset = Some(Preset { kind: Kind::Review, prompt: own.clone(), rules: String::new() });
        }
    };
    collab.callees.iter_mut().for_each(preset);
    let mut shelved = collab.shelved.take().unwrap_or_default();
    shelved.iter_mut().for_each(preset);
    collab.shelved = Some(shelved);
    let first = collab.callees.iter().find(|callee| callee.kind() == Kind::Review);
    collab.prompt = first.and_then(|callee| callee.preset.as_ref()).and_then(|preset| preset.prompt.clone());
    collab
}

/// `collab` with the preset called `previous` rewritten as `callee`, or
/// `callee` added; turned on, or kept off. Where presets are not kept
/// (`legacy`), it is a callee as before them.
pub(super) fn with_saved(collab: &Collab, previous: Option<&str>, callee: Callee, on: bool, legacy: bool) -> Collab {
    let mut collab = collab.clone();
    if legacy {
        match collab.callees.iter_mut().find(|one| Some(one.name.as_str()) == previous) {
            Some(one) => *one = callee,
            None => collab.callees.push(callee),
        }
        return collab;
    }
    let mut now = said(collab);
    // Rewritten where it stood; turned on or off, last among the others.
    let place = |list: &mut Vec<Callee>, here: bool, callee: &Callee| {
        let at = list.iter().position(|one| Some(one.name.as_str()) == previous);
        match (at, here) {
            (Some(at), true) => list[at] = callee.clone(),
            (Some(at), false) => {
                list.remove(at);
            }
            (None, true) => list.push(callee.clone()),
            (None, false) => {}
        }
    };
    place(&mut now.callees, on, &callee);
    let mut shelved = now.shelved.take().unwrap_or_default();
    place(&mut shelved, !on, &callee);
    now.shelved = Some(shelved);
    said(now)
}

/// `collab` without the preset called `name`.
fn with_removed(collab: &Collab, name: &str, legacy: bool) -> Collab {
    let mut collab = collab.clone();
    if legacy {
        collab.callees.retain(|one| one.name != name);
        return collab;
    }
    let mut now = said(collab);
    now.callees.retain(|one| one.name != name);
    if let Some(shelved) = &mut now.shelved {
        shelved.retain(|one| one.name != name);
    }
    said(now)
}

/// The first name of `kind` no preset of the account has.
fn free_name(collab: &Collab, kind: Kind) -> String {
    let base = match kind {
        Kind::Review => "gpt",
        Kind::Scout => "scout",
        Kind::Own => "helper",
    };
    (1..)
        .map(|n| if n == 1 { base.to_string() } else { format!("{base}-{n}") })
        .find(|name| collab.kept().all(|callee| callee.name != *name))
        .expect("a name not taken")
}

/// A new preset of `kind` in `login`: a scout quick and many at once,
/// without the screen.
fn fresh(collab: &Collab, kind: Kind, login: &Known) -> Callee {
    let scout = kind == Kind::Scout;
    let model = login.models.iter().find(|model| model.is_default).or(login.models.first());
    let quick =
        scout && model.is_some_and(|model| model.reasoning_efforts.iter().any(|one| one.effort == SCOUT_EFFORT));
    Callee {
        name: free_name(collab, kind),
        use_when: String::new(),
        login: login.login.clone(),
        model: None,
        effort: quick.then(|| SCOUT_EFFORT.to_string()),
        screen: !scout,
        at_once: scout.then(|| AtOnce::Most(NonZeroU32::new(SCOUT_AT_ONCE).expect("eight"))),
        preset: Some(Preset { kind, prompt: None, rules: String::new() }),
    }
}

/// One of the account's presets as the page lists it.
struct Shown {
    callee: Callee,
    on: bool,
    /// One of the World's the account keeps none of yet: turned on, it is
    /// made.
    offered: bool,
}

/// The account's presets, the World's first, each kind by name: those it
/// keeps, and where presets are kept, the World's it has none of.
fn shown(view: &CollabView, logins: &[Known]) -> Vec<Shown> {
    let collab = &view.collab;
    let mut shown: Vec<Shown> =
        collab.callees.iter().map(|callee| Shown { callee: callee.clone(), on: true, offered: false }).collect();
    shown.extend(collab.shelved.iter().flatten().map(|callee| Shown {
        callee: callee.clone(),
        on: false,
        offered: false,
    }));
    if view.keeps_presets
        && let Some(login) = logins.first()
    {
        for kind in Kind::WORLDS {
            if !shown.iter().any(|one| one.callee.kind() == kind) {
                shown.push(Shown { callee: fresh(collab, kind, login), on: false, offered: true });
            }
        }
    }
    let order = |kind: Kind| match kind {
        Kind::Review => 0,
        Kind::Scout => 1,
        Kind::Own => 2,
    };
    shown.sort_by(|a, b| order(a.callee.kind()).cmp(&order(b.callee.kind())).then(a.callee.name.cmp(&b.callee.name)));
    shown
}

/// How many colleagues at once, as a menu says it.
pub(super) fn at_once_said(ctx: &Ctx, at_once: Option<u32>) -> String {
    at_once.map_or(ctx.words.assist_none().to_string(), |most| most.to_string())
}

/// The choices of how many colleagues at once: the usual steps, the one
/// kept where it is none of them, and no limit.
pub(super) fn at_once_items(ctx: &Ctx, kept: Option<u32>) -> Vec<Item<AtOnce>> {
    let mut steps: Vec<u32> = AT_ONCE.to_vec();
    if let Some(kept) = kept.filter(|kept| !steps.contains(kept)) {
        steps.push(kept);
        steps.sort_unstable();
    }
    let mut items: Vec<Item<AtOnce>> = steps
        .into_iter()
        .filter_map(NonZeroU32::new)
        .map(|most| Item::new(most.to_string(), AtOnce::Most(most)))
        .collect();
    items.push(Item::new(ctx.words.assist_none(), AtOnce::Any));
    items
}

pub(super) enum Came {
    View(Result<Box<CollabView>, String>),
    Known(Vec<Known>),
    /// The settings as they were written, or why they were not; the preset
    /// to open where one was made.
    Done(Option<String>, Result<Box<CollabView>, String>),
}

/// The lines over the presets.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    On,
    Callers,
    InAll,
    Rules,
}

const SETTINGS: [Setting; 4] = [Setting::On, Setting::Callers, Setting::InAll, Setting::Rules];

enum Over {
    Off(Confirm),
    InAll(Menu<AtOnce>),
    /// The kind of a preset to add.
    Kind(Menu<Kind>),
    Remove(String, Confirm),
}

pub struct CollabPage {
    crumbs: Vec<String>,
    who: Who,
    view: Option<Box<CollabView>>,
    failed: Option<String>,
    logins: Vec<Known>,
    list: List,
    over: Option<Over>,
    working: bool,
    said: Option<(String, bool)>,
}

impl CollabPage {
    pub fn new(mut crumbs: Vec<String>, who: Who, name: &str) -> Self {
        crumbs.push(name.to_string());
        Self {
            crumbs,
            who,
            view: None,
            failed: None,
            logins: Vec::new(),
            list: List::default(),
            over: None,
            working: false,
            said: None,
        }
    }

    fn read(&self) -> Ask {
        let who = self.who.clone();
        Ask::new(move |world| async move { Came::View(read(&world, &who).await.map(Box::new)) })
    }

    /// Whether presets are not kept where the settings are: its callees
    /// stay as they were before presets.
    fn legacy(&self) -> bool {
        !self.view.as_ref().is_some_and(|view| view.keeps_presets)
    }

    /// The logins a preset may run in: Codex's alone where presets are not
    /// kept.
    fn preset_logins(&self) -> Vec<Known> {
        let legacy = self.legacy();
        self.logins.iter().filter(|one| !legacy || one.login.agent.as_str() == "codex").cloned().collect()
    }

    fn presets(&self) -> Vec<Shown> {
        self.view.as_ref().map(|view| shown(view, &self.preset_logins())).unwrap_or_default()
    }

    fn whose(&self) -> String {
        format!("{}  ·  {}", self.who.account, self.who.hub)
    }

    /// Writes the settings as `make` says of them.
    fn write(
        &mut self,
        ctx: &Ctx,
        open: Option<String>,
        make: impl Fn(&CollabView) -> Result<Collab, String> + Send + 'static,
    ) -> Act {
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move { Came::Done(open, change(&world, &who, make).await.map(Box::new)) }))
    }

    /// The page the rules every preset is given are read and written on.
    fn rules(&self, ctx: &Ctx) -> TextPage {
        let words = &ctx.words;
        let mut crumbs = self.crumbs.clone();
        crumbs.push(words.collab_rules_all().to_string());
        let (reader, writer) = (self.who.clone(), self.who.clone());
        let ways = Ways {
            read: Box::new(move || {
                let who = reader.clone();
                Ask::new(move |world| async move {
                    Read(read(&world, &who).await.map(|view| Text { text: view.collab.rules, held: None }))
                })
            }),
            save: Box::new(move |text: String| {
                let who = writer.clone();
                Ask::new(move |world| async move {
                    let written =
                        change(&world, &who, |view| Ok(Collab { rules: text.clone(), ..view.collab.clone() })).await;
                    Saved(text, written.map(|_| ()))
                })
            }),
        };
        TextPage::new(crumbs, self.whose(), "rules.md", Some(Preset::TEXT_MOST), ways).saying(
            words.collab_rules_hint(),
            words.collab_rules_hint(),
            words.collab_saved(),
        )
    }

    /// Turns the preset under the keys on, or keeps it off: one of the
    /// World's the account keeps none of yet is made as it is turned on.
    fn toggle(&mut self, ctx: &Ctx, at: usize) -> Act {
        let legacy = self.legacy();
        let Some(preset) = self.presets().into_iter().nth(at) else { return Act::Stay };
        if legacy {
            self.said = Some((ctx.words.collab_hub_old().to_string(), false));
            return Act::Stay;
        }
        let (name, on) = (preset.callee.name.clone(), !preset.on);
        let offered = preset.offered.then(|| preset.callee.clone());
        self.write(ctx, None, move |view| {
            let callee = match (&offered, view.collab.kept().find(|callee| callee.name == name)) {
                (_, Some(kept)) => kept.clone(),
                (Some(offered), None) => offered.clone(),
                (None, None) => return Err("the preset is no longer there".into()),
            };
            Ok(with_saved(&view.collab, Some(&name), callee, on, false))
        })
    }
}

impl View for CollabPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read(), Ask::new(|world| async move { Came::Known(known(&world).await) })]
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::View(Ok(view)) => {
                self.view = Some(view);
                self.failed = None;
            }
            Came::View(Err(why)) => self.failed = Some(why),
            Came::Known(logins) => self.logins = logins,
            Came::Done(open, Ok(view)) => {
                self.working = false;
                self.over = None;
                self.view = Some(view);
                self.said = Some((words.collab_saved().to_string(), false));
                if let Some(name) = open {
                    let page = PresetPage::new(self.crumbs.clone(), self.who.clone(), name);
                    return Act::Push(Page::View(Box::new(page)));
                }
            }
            Came::Done(_, Err(why)) => {
                self.working = false;
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(Over::Off(confirm) | Over::Remove(_, confirm)) => confirm.failed(why),
                    _ => {
                        self.over = None;
                        self.said = Some((why, true));
                    }
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        let legacy = self.legacy();
        match &mut self.over {
            Some(Over::Off(confirm)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        return self.write(ctx, None, |view| Ok(Collab { on: false, ..view.collab.clone() }));
                    }
                }
                return Act::Stay;
            }
            Some(Over::InAll(menu)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(at_once) => {
                        self.over = None;
                        return self.write(ctx, None, move |view| {
                            Ok(Collab { at_once: Some(at_once), ..view.collab.clone() })
                        });
                    }
                }
                return Act::Stay;
            }
            Some(Over::Kind(menu)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(kind) => {
                        self.over = None;
                        let Some(login) = self.preset_logins().into_iter().next() else {
                            self.said = Some((words.collab_no_logins().to_string(), true));
                            return Act::Stay;
                        };
                        // Made kept off: it is turned on once it says what
                        // it is for.
                        let Some(view) = &self.view else { return Act::Stay };
                        let name = free_name(&view.collab, kind);
                        let opened = name.clone();
                        return self.write(ctx, Some(opened), move |view| {
                            let mut callee = fresh(&view.collab, kind, &login);
                            callee.name = free_name(&view.collab, kind);
                            if callee.name != name {
                                return Err("a preset of that name was made meanwhile".into());
                            }
                            Ok(with_saved(&view.collab, None, callee, false, false))
                        });
                    }
                }
                return Act::Stay;
            }
            Some(Over::Remove(name, confirm)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        let name = name.clone();
                        return self.write(ctx, None, move |view| Ok(with_removed(&view.collab, &name, legacy)));
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        let presets = self.presets();
        if self.list.key(&key, SETTINGS.len() + presets.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        let Some(view) = &self.view else {
            return if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) { Act::Back } else { Act::Stay };
        };
        let setting = SETTINGS.get(self.list.selected).copied();
        let preset = self.list.selected.checked_sub(SETTINGS.len());
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Enter => match (setting, preset.and_then(|at| presets.get(at))) {
                // Turned on at once, off after being asked.
                (Some(Setting::On), _) if view.collab.on => {
                    self.over = Some(Over::Off(Confirm::new(
                        words.collab_off_title(),
                        words.collab_off_what(),
                        words.risk_turn_off(),
                    )));
                }
                (Some(Setting::On), _) => {
                    // An account with no preset kept yet begins with the
                    // reviewer, where it has a Codex login for it.
                    let codex = self.preset_logins().into_iter().find(|one| one.login.agent.as_str() == "codex");
                    return self.write(ctx, None, move |view| {
                        let mut collab = Collab { on: true, ..view.collab.clone() };
                        if view.keeps_presets
                            && collab.kept().next().is_none()
                            && let Some(codex) = &codex
                        {
                            let reviewer = fresh(&collab, Kind::Review, codex);
                            collab = with_saved(&collab, None, reviewer, true, false);
                        }
                        Ok(collab)
                    });
                }
                (Some(Setting::Callers), _) => {
                    let page = CallersPage::new(self.crumbs.clone(), self.who.clone(), words.collab_callers());
                    return Act::Push(Page::View(Box::new(page)));
                }
                (Some(Setting::InAll), _) => {
                    let kept = AtOnce::most_in_all(view.collab.at_once);
                    let standing = view.collab.at_once.unwrap_or(AtOnce::IN_ALL_DEFAULT);
                    let menu =
                        Menu::new(words.collab_in_all(), at_once_items(ctx, kept)).on(move |one| *one == standing);
                    self.over = Some(Over::InAll(menu));
                }
                (Some(Setting::Rules), _) => return Act::Push(Page::View(Box::new(self.rules(ctx)))),
                // One of the World's the account keeps none of is made by
                // being turned on.
                (None, Some(preset)) if preset.offered => return self.toggle(ctx, self.list.selected - SETTINGS.len()),
                (None, Some(preset)) => {
                    let page = PresetPage::new(self.crumbs.clone(), self.who.clone(), preset.callee.name.clone());
                    return Act::Push(Page::View(Box::new(page)));
                }
                (None, None) => {}
            },
            KeyCode::Char(' ') if preset.is_some() => return self.toggle(ctx, self.list.selected - SETTINGS.len()),
            KeyCode::Char('a') if !legacy => {
                let items = vec![
                    Item::new(words.collab_kind(Kind::Review), Kind::Review)
                        .about(words.collab_kind_line(Kind::Review)),
                    Item::new(words.collab_kind(Kind::Scout), Kind::Scout).about(words.collab_kind_line(Kind::Scout)),
                    Item::new(words.collab_kind(Kind::Own), Kind::Own).about(words.collab_kind_line(Kind::Own)),
                ];
                self.over = Some(Over::Kind(Menu::new(words.collab_new(), items)));
            }
            KeyCode::Char('x') => {
                if let Some(preset) = preset.and_then(|at| presets.get(at)).filter(|preset| !preset.offered) {
                    let name = preset.callee.name.clone();
                    let confirm = Confirm::new(
                        words.collab_remove_title(&name),
                        words.collab_remove_what(),
                        words.subagent_remove(),
                    )
                    .grave();
                    self.over = Some(Over::Remove(name, confirm));
                }
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let mut rows = Vec::new();
        let mut items = 0;
        let presets = self.presets();
        match (&self.view, &self.failed) {
            (Some(view), _) => {
                let collab = &view.collab;
                let label =
                    SETTINGS.iter().map(|setting| text::width(words.collab_setting(*setting))).max().unwrap_or(0) + 3;
                for setting in SETTINGS {
                    let name = words.collab_setting(setting);
                    let (said, about) = match setting {
                        Setting::On => (
                            (if collab.on { words.kit_on() } else { words.kit_off() }).to_string(),
                            words.collab_line().to_string(),
                        ),
                        Setting::Callers => {
                            (words.collab_callers_count(collab.callers.len()), words.collab_callers_said().to_string())
                        }
                        Setting::InAll => (
                            at_once_said(ctx, AtOnce::most_in_all(collab.at_once)),
                            words.collab_in_all_said().to_string(),
                        ),
                        Setting::Rules => {
                            (words.settings_prompt_size(collab.rules.len()), words.collab_rules_hint().to_string())
                        }
                    };
                    let left = Line::from(vec![
                        Span::styled(format!("{name}{}", " ".repeat(label - text::width(name))), muted),
                        Span::styled(said, look.text(Role::Text)),
                    ]);
                    rows.push(Row::new(left).right(Line::from(Span::styled(about, faint))).item(items));
                    items += 1;
                }
                paint::open_section(&mut rows, paint::section(words.collab_presets(), look));
                if !view.keeps_presets {
                    rows.push(Row::new(quiet(ctx, words.collab_hub_old())));
                }
                if presets.is_empty() {
                    rows.push(Row::new(quiet(ctx, words.collab_no_presets())));
                }
                let widest = presets.iter().map(|one| text::width(&one.callee.name)).max().unwrap_or(0) + 3;
                let kinds =
                    presets.iter().map(|one| text::width(words.collab_kind(one.callee.kind()))).max().unwrap_or(0) + 3;
                for preset in &presets {
                    let callee = &preset.callee;
                    let kind = words.collab_kind(callee.kind());
                    let mark = if preset.on {
                        Span::styled("•  ", look.text(Role::Alive))
                    } else {
                        Span::styled("◦  ", faint)
                    };
                    let login = match self.logins.iter().find(|one| one.login == callee.login) {
                        Some(known) => known.label(ctx),
                        None if preset.offered => String::new(),
                        None => format!("{} · {}", words.agent(callee.login.agent.as_str()), callee.login.machine),
                    };
                    let left = Line::from(vec![
                        mark,
                        Span::styled(
                            format!("{}{}", callee.name, " ".repeat(widest - text::width(&callee.name))),
                            look.text(Role::Text),
                        ),
                        Span::styled(format!("{kind}{}", " ".repeat(kinds - text::width(kind))), muted),
                        Span::styled(login, faint),
                    ]);
                    let state = if preset.on { words.kit_on() } else { words.kit_off() };
                    rows.push(Row::new(left).right(Line::from(Span::styled(state, muted))).item(items));
                    items += 1;
                }
            }
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
        }
        self.list.clamp(items);
        let on_preset = self.list.selected >= SETTINGS.len() && items > SETTINGS.len();
        let mut keys = Vec::new();
        if items > 0 {
            keys.push(("Enter", if on_preset { words.key_open() } else { words.kit_change() }));
        }
        if on_preset {
            keys.push(("Space", words.collab_key_toggle()));
            keys.push(("x", words.collab_key_remove()));
        }
        if self.view.is_some() && !self.legacy() {
            keys.push(("a", words.collab_new()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = Line::from(Span::styled(self.whose(), muted));
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Off(confirm) | Over::Remove(_, confirm)) => confirm.draw(ctx, frame, area),
            Some(Over::InAll(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Kind(menu)) => menu.draw(ctx, frame, area),
            None => {}
        }
    }
}

/// The logins whose conversations may ask colleagues: each ticked or not,
/// a change written at once.
pub struct CallersPage {
    crumbs: Vec<String>,
    who: Who,
    view: Option<Box<CollabView>>,
    failed: Option<String>,
    logins: Vec<Known>,
    list: List,
    working: bool,
    said: Option<(String, bool)>,
}

impl CallersPage {
    fn new(mut crumbs: Vec<String>, who: Who, name: &str) -> Self {
        crumbs.push(name.to_string());
        Self {
            crumbs,
            who,
            view: None,
            failed: None,
            logins: Vec::new(),
            list: List::default(),
            working: false,
            said: None,
        }
    }

    /// Every login to tick: those the machines told, then those chosen that
    /// none of them tells now, which are still to be let go.
    fn lines(&self) -> Vec<(AgentLogin, Option<Known>)> {
        let mut lines: Vec<(AgentLogin, Option<Known>)> =
            self.logins.iter().map(|known| (known.login.clone(), Some(known.clone()))).collect();
        for chosen in self.view.iter().flat_map(|view| view.collab.callers.iter()) {
            if !lines.iter().any(|(login, _)| login == chosen) {
                lines.push((chosen.clone(), None));
            }
        }
        lines
    }

    fn set(&mut self, ctx: &Ctx, make: impl Fn(&[AgentLogin]) -> Vec<AgentLogin> + Send + Sync + 'static) -> Act {
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move {
            let written =
                change(&world, &who, |view| Ok(Collab { callers: make(&view.collab.callers), ..view.collab.clone() }))
                    .await;
            Came::Done(None, written.map(Box::new))
        }))
    }
}

impl View for CallersPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        let who = self.who.clone();
        vec![
            Ask::new(move |world| async move { Came::View(read(&world, &who).await.map(Box::new)) }),
            Ask::new(|world| async move { Came::Known(known(&world).await) }),
        ]
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::View(Ok(view)) => {
                self.view = Some(view);
                self.failed = None;
            }
            Came::View(Err(why)) => self.failed = Some(why),
            Came::Known(logins) => self.logins = logins,
            Came::Done(_, Ok(view)) => {
                self.working = false;
                self.view = Some(view);
                self.said = Some((ctx.words.collab_saved().to_string(), false));
            }
            Came::Done(_, Err(why)) => {
                self.working = false;
                self.said = Some((crate::problem::said(&ctx.words, &why), true));
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let lines = self.lines();
        if self.list.key(&key, lines.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter | KeyCode::Char(' ') => {
                let Some((login, _)) = lines.get(self.list.selected).cloned() else { return Act::Stay };
                self.set(ctx, move |callers| {
                    let mut callers = callers.to_vec();
                    match callers.iter().position(|one| *one == login) {
                        Some(at) => {
                            callers.remove(at);
                        }
                        None => callers.push(login.clone()),
                    }
                    callers
                })
            }
            // Every login told, or none at all.
            KeyCode::Char('a') => {
                let all: Vec<AgentLogin> = lines.into_iter().map(|(login, _)| login).collect();
                self.set(ctx, move |_| all.clone())
            }
            KeyCode::Char('n') => self.set(ctx, |_| Vec::new()),
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let mut rows = Vec::new();
        let lines = self.lines();
        match (&self.view, &self.failed) {
            (Some(view), _) => {
                rows.push(Row::new(quiet(ctx, words.collab_callers_said())));
                rows.push(Row::blank());
                if lines.is_empty() {
                    rows.push(Row::new(quiet(ctx, words.collab_no_logins())));
                }
                for (item, (login, known)) in lines.iter().enumerate() {
                    let ticked = view.collab.callers.contains(login);
                    let mark = if ticked {
                        Span::styled("•  ", look.text(Role::Alive))
                    } else {
                        Span::styled("·  ", faint)
                    };
                    let name = match known {
                        Some(known) => known.label(ctx),
                        None => format!("{} · {}", words.agent(login.agent.as_str()), login.machine),
                    };
                    // One chosen that no machine tells now.
                    let away = if known.is_none() { words.collab_away() } else { "" };
                    let left = Line::from(vec![mark, Span::styled(name, look.text(Role::Text))]);
                    rows.push(Row::new(left).right(Line::from(Span::styled(away, muted))).item(item));
                }
            }
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
        }
        self.list.clamp(lines.len());
        let mut keys = Vec::new();
        if !lines.is_empty() {
            keys.push(("Space", words.kit_tick()));
            keys.push(("a", words.collab_key_all()));
            keys.push(("n", words.collab_key_none()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = Line::from(Span::styled(format!("{}  ·  {}", self.who.account, self.who.hub), muted));
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
    }
}
