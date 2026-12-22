//! The model and the preferences a host starts a conversation with for the
//! account: its default model and how hard it reasons, how long its context
//! grows and where it is compacted, and the quieter choices of each host.
//! A line that is not set follows the login's own settings; each change is
//! written at once.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::agents::{AgentModel, Fact, MachineAgents};
use fastctx_types::mcp::ProfileView;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line as TextLine, Span};
use serde_json::{Map, Value, json};

use super::{Who, profile};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{List, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// What a model's window is taken to be where its machine does not say: a
/// Claude model of this generation's, and what Codex's service listed.
const CLAUDE_WINDOW: u64 = 1_000_000;
const CODEX_WINDOW: u64 = 272_000;
const CODEX_MOST: u64 = 872_000;
/// The rounder sizes offered below a model's most.
const SIZES: [u64; 4] = [200_000, 400_000, 600_000, 800_000];
/// Claude Code takes no window below this.
const CLAUDE_LEAST: u64 = 100_000;
/// What Claude Code keeps of a window for the answer, and below that for
/// the summary, where it compacts when nothing says.
const CLAUDE_ANSWER: u64 = 20_000;
const CLAUDE_SUMMARY: u64 = 13_000;
const CLAUDE_PCT: &str = "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE";
/// The shares of a window a compaction point is set at.
const SHARES: [u8; 5] = [50, 60, 70, 80, 90];
/// How hard a model reasons, where its machine told no steps of its own.
const EFFORTS: [&str; 4] = ["low", "medium", "high", "xhigh"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Host {
    Claude,
    Codex,
    Antigravity,
}

impl Host {
    fn agent(self) -> &'static str {
        match self {
            Host::Claude => "claude",
            Host::Codex => "codex",
            Host::Antigravity => "antigravity",
        }
    }

    fn table(self, view: &ProfileView) -> &Map<String, Value> {
        match self {
            Host::Claude => &view.profile.claude,
            Host::Codex => &view.profile.codex,
            Host::Antigravity => {
                static EMPTY: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
                view.profile.antigravity.as_ref().unwrap_or(&EMPTY)
            }
        }
    }

    fn model_key(self) -> &'static str {
        "model"
    }

    fn effort_key(self) -> &'static str {
        match self {
            Host::Claude => "effortLevel",
            Host::Codex => "model_reasoning_effort",
            Host::Antigravity => "thought_level",
        }
    }

    fn window_key(self) -> &'static str {
        match self {
            Host::Claude => "autoCompactWindow",
            Host::Codex => "model_context_window",
            Host::Antigravity => unreachable!("ACP has no context size control"),
        }
    }
}

/// One thing set for a host, a line each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Model,
    Effort,
    Window,
    Compact,
    Language,
    OutputStyle,
    Summaries,
    Git,
    Attribution,
    ReasoningSummary,
    Verbosity,
    HideReasoning,
    RawReasoning,
    Mode,
}

impl Line {
    fn of(host: Host) -> &'static [Line] {
        match host {
            Host::Claude => &[
                Line::Model,
                Line::Effort,
                Line::Window,
                Line::Compact,
                Line::Language,
                Line::OutputStyle,
                Line::Summaries,
                Line::Git,
                Line::Attribution,
            ],
            Host::Antigravity => &[Line::Model, Line::Effort, Line::Mode],
            Host::Codex => &[
                Line::Model,
                Line::Effort,
                Line::Window,
                Line::Compact,
                Line::ReasoningSummary,
                Line::Verbosity,
                Line::HideReasoning,
                Line::RawReasoning,
            ],
        }
    }

    /// The key of a line that is one key of the host's table, set or not.
    fn key(self) -> Option<&'static str> {
        Some(match self {
            Line::Mode => "mode",
            Line::Language => "language",
            Line::OutputStyle => "outputStyle",
            Line::Summaries => "showThinkingSummaries",
            Line::Git => "includeGitInstructions",
            Line::Attribution => "attribution",
            Line::ReasoningSummary => "model_reasoning_summary",
            Line::Verbosity => "model_verbosity",
            Line::HideReasoning => "hide_agent_reasoning",
            Line::RawReasoning => "show_raw_agent_reasoning",
            _ => return None,
        })
    }
}

/// Where a context is compacted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Compact {
    /// As the host does by itself.
    Standard,
    /// At a share of the window, in percent.
    Share(u8),
    /// Never by itself: Claude Code alone.
    Never,
}

/// A change to a host's table.
#[derive(Clone, PartialEq)]
enum Edit {
    /// A key set, or taken out.
    Key(&'static str, Option<Value>),
    /// The window, in tokens; Codex's compaction point keeps its share.
    Window(Option<u64>),
    Compact(Compact),
}

/// The model the table names among those known, else the one a login
/// starts on.
fn chosen<'a>(table: &Map<String, Value>, models: &'a [AgentModel]) -> Option<&'a AgentModel> {
    let named = table.get("model").and_then(Value::as_str);
    models.iter().find(|model| Some(model.model.as_str()) == named).or(models.iter().find(|model| model.is_default))
}

/// A model's own window, and the most it may be set to.
fn own(host: Host, model: Option<&AgentModel>) -> (u64, u64) {
    let fallback = if host == Host::Claude { CLAUDE_WINDOW } else { CODEX_WINDOW };
    let window = model.and_then(|model| model.context_window).unwrap_or(fallback);
    let most = model.and_then(|model| model.max_context_window).unwrap_or(if host == Host::Claude {
        window
    } else {
        CODEX_MOST
    });
    (window, most.max(window))
}

/// The sizes a window is set to: the rounder ones below the most, the
/// model's own and the most itself.
fn sizes(host: Host, model: Option<&AgentModel>) -> Vec<u64> {
    let (window, most) = own(host, model);
    let mut sizes: Vec<u64> = SIZES.iter().copied().filter(|size| *size < most).collect();
    if host == Host::Claude && most <= SIZES[0] {
        sizes.push(CLAUDE_LEAST);
    }
    sizes.extend([window, most]);
    if host == Host::Claude {
        sizes.retain(|size| *size >= CLAUDE_LEAST);
    }
    sizes.sort_unstable();
    sizes.dedup();
    sizes
}

/// The window the table sets, held to the model's most; the model's own
/// where it sets none.
fn window_of(host: Host, table: &Map<String, Value>, model: Option<&AgentModel>) -> u64 {
    let (window, most) = own(host, model);
    table.get(host.window_key()).and_then(Value::as_u64).map_or(window, |set| set.min(most))
}

/// Where Claude Code compacts in a window, with a share set or none.
fn claude_compacts(window: u64, percent: Option<u8>) -> u64 {
    let room = window.saturating_sub(CLAUDE_ANSWER);
    let standard = room.saturating_sub(CLAUDE_SUMMARY);
    percent.map_or(standard, |percent| (room * u64::from(percent) / 100).min(standard))
}

/// The share of its window Codex's compaction limit stands at, as the
/// nearest one offered.
fn codex_share(table: &Map<String, Value>, model: Option<&AgentModel>) -> Option<u8> {
    let limit = table.get("model_auto_compact_token_limit").and_then(Value::as_u64)?;
    let percent = limit as f64 / window_of(Host::Codex, table, model).max(1) as f64 * 100.0;
    SHARES.iter().copied().min_by(|a, b| (f64::from(*a) - percent).abs().total_cmp(&(f64::from(*b) - percent).abs()))
}

/// Where the table has the context compacted.
fn compact_of(host: Host, table: &Map<String, Value>, model: Option<&AgentModel>) -> Compact {
    match host {
        Host::Claude => {
            if table.get("autoCompactEnabled") == Some(&Value::Bool(false)) {
                return Compact::Never;
            }
            let percent = table.get("env").and_then(|env| env.get(CLAUDE_PCT)).and_then(Value::as_str);
            match percent.and_then(|percent| percent.parse::<u8>().ok()) {
                Some(percent) if SHARES.contains(&percent) => Compact::Share(percent),
                _ => Compact::Standard,
            }
        }
        Host::Antigravity => Compact::Standard,
        Host::Codex => codex_share(table, model).map_or(Compact::Standard, Compact::Share),
    }
}

fn put(table: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    match value {
        Some(value) => {
            table.insert(key.to_string(), value);
        }
        None => {
            table.remove(key);
        }
    }
}

/// Makes `edit` to a host's table.
fn apply(host: Host, table: &mut Map<String, Value>, edit: &Edit, models: &[AgentModel]) {
    match edit {
        Edit::Key(key, value) => {
            if host == Host::Antigravity && *key == "model" && table.get(*key) != value.as_ref() {
                table.remove("thought_level");
            }
            put(table, key, value.clone());
        }
        Edit::Window(size) => {
            // Codex's compaction point keeps its share of the new window.
            let kept = (host == Host::Codex).then(|| codex_share(table, chosen(table, models))).flatten();
            put(table, host.window_key(), size.map(Value::from));
            if let Some(share) = kept {
                let window = window_of(host, table, chosen(table, models));
                let limit = (window as f64 * f64::from(share) / 100.0).round() as u64;
                put(table, "model_auto_compact_token_limit", Some(Value::from(limit)));
            }
        }
        Edit::Compact(compact) if host == Host::Claude => {
            let mut env = table.get("env").and_then(Value::as_object).cloned().unwrap_or_default();
            env.remove(CLAUDE_PCT);
            if let Compact::Share(share) = compact {
                env.insert(CLAUDE_PCT.to_string(), Value::String(share.to_string()));
            }
            put(table, "env", (!env.is_empty()).then_some(Value::Object(env)));
            put(table, "autoCompactEnabled", (*compact == Compact::Never).then_some(Value::Bool(false)));
        }
        Edit::Compact(compact) => {
            let limit = match compact {
                Compact::Share(share) => {
                    let window = window_of(host, table, chosen(table, models));
                    Some(Value::from((window as f64 * f64::from(*share) / 100.0).round() as u64))
                }
                _ => None,
            };
            put(table, "model_auto_compact_token_limit", limit);
        }
    }
}

/// What every machine that answers tells of a host's models, each model
/// once.
pub(super) async fn models_of(world: &fastctx_client::World, agent: &str) -> Vec<AgentModel> {
    let mut models: Vec<AgentModel> = Vec::new();
    let mut order = std::collections::HashMap::new();
    let machines = world.agents(None).await.map(|agents| agents.machines).unwrap_or_default();
    for machine in machines {
        let MachineAgents::Answered { reply, .. } = machine else { continue };
        for facts in reply.agents.into_iter().filter(|facts| facts.agent.as_str() == agent) {
            let Fact::Known { value } = facts.models else { continue };
            for model in value {
                if agent == "claude" && model.discovered {
                    let rank = order.len();
                    order.entry(model.model.clone()).or_insert(rank);
                }
                let Some(known) = models.iter_mut().find(|known| known.model == model.model) else {
                    models.push(model);
                    continue;
                };
                // An older node may know only a manually entered ID.
                if agent == "claude"
                    && known.context_window.is_none()
                    && known.reasoning_efforts.is_empty()
                    && (model.context_window.is_some() || !model.reasoning_efforts.is_empty())
                {
                    *known = AgentModel { is_default: known.is_default, ..model };
                }
            }
        }
    }
    if !order.is_empty() {
        let mut already = false;
        for model in &mut models {
            model.discovered = order.contains_key(&model.model);
            model.is_default &= !already;
            already |= model.is_default;
        }
        models.sort_by_key(|model| order.get(&model.model).copied().unwrap_or(usize::MAX));
    }
    models
}

enum Came {
    Profile(Result<Box<ProfileView>, String>),
    /// The models the machines told for the host, each once.
    Models(Vec<AgentModel>),
    Written(Result<Box<ProfileView>, String>),
}

enum Over {
    Choice(Menu<Edit>),
    Language(Form),
}

pub struct PrefsPage {
    crumbs: Vec<String>,
    who: Who,
    host: Host,
    view: Option<Box<ProfileView>>,
    failed: Option<String>,
    models: Vec<AgentModel>,
    list: List,
    over: Option<Over>,
    working: bool,
    said: Option<(String, bool)>,
}

impl PrefsPage {
    pub fn new(crumbs: Vec<String>, who: Who, host: Host) -> Self {
        Self {
            crumbs,
            who,
            host,
            view: None,
            failed: None,
            models: Vec::new(),
            list: List::default(),
            over: None,
            working: false,
            said: None,
        }
    }

    fn supported(&self, view: &ProfileView) -> bool {
        view.kept && (self.host != Host::Antigravity || view.antigravity_preferences)
    }

    fn table(&self) -> Option<&Map<String, Value>> {
        self.view.as_deref().map(|view| self.host.table(view))
    }

    fn model(&self) -> Option<&AgentModel> {
        chosen(self.table()?, &self.models)
    }

    /// The steps the model reasons at: those its machine told, Claude's
    /// held to the ones its settings take.
    fn efforts(&self) -> Vec<String> {
        let told: Vec<String> = self
            .model()
            .map(|model| model.reasoning_efforts.iter().map(|effort| effort.effort.clone()).collect())
            .unwrap_or_default();
        let told: Vec<String> = match self.host {
            Host::Claude => told.into_iter().filter(|effort| EFFORTS.contains(&effort.as_str())).collect(),
            Host::Antigravity => return told,
            Host::Codex => told,
        };
        if told.is_empty() { EFFORTS.iter().map(|effort| (*effort).to_string()).collect() } else { told }
    }

    /// What may be chosen on a line: how each choice is said, and the
    /// change it makes; the first follows the login's own settings.
    fn choices(&self, ctx: &Ctx, line: Line) -> Vec<(String, Edit)> {
        let words = &ctx.words;
        let standard = words.prefs_standard().to_string();
        let key = |key: &'static str, said: &str, value: Value| (said.to_string(), Edit::Key(key, Some(value)));
        let toggle = |name: &'static str| {
            vec![
                (standard.clone(), Edit::Key(name, None)),
                key(name, words.kit_on(), Value::Bool(true)),
                key(name, words.kit_off(), Value::Bool(false)),
            ]
        };
        match line {
            Line::Model => {
                let mut choices = vec![(standard, Edit::Key(self.host.model_key(), None))];
                for model in &self.models {
                    choices.push(key(self.host.model_key(), &model.display_name, Value::String(model.model.clone())));
                }
                choices
            }
            Line::Effort => {
                let mut choices = vec![(standard, Edit::Key(self.host.effort_key(), None))];
                for effort in self.efforts() {
                    choices.push(key(self.host.effort_key(), &words.effort(&effort), Value::String(effort.clone())));
                }
                choices
            }
            Line::Window => {
                let mut choices = vec![(standard, Edit::Window(None))];
                for size in sizes(self.host, self.model()) {
                    choices.push((words.prefs_size(size), Edit::Window(Some(size))));
                }
                choices
            }
            Line::Compact => {
                let mut choices = vec![(standard, Edit::Compact(Compact::Standard))];
                choices.extend(SHARES.iter().map(|share| (format!("{share}%"), Edit::Compact(Compact::Share(*share)))));
                if self.host == Host::Claude {
                    choices.push((words.prefs_never().to_string(), Edit::Compact(Compact::Never)));
                }
                choices
            }
            Line::Mode => vec![
                (words.pick("跟随登录", "Use login setting").to_string(), Edit::Key("mode", None)),
                key("mode", words.pick("常规", "Default"), "default".into()),
                key("mode", words.pick("计划", "Plan"), "plan".into()),
            ],
            Line::Language => Vec::new(),
            Line::OutputStyle => vec![
                (standard, Edit::Key("outputStyle", None)),
                key("outputStyle", words.prefs_style_explanatory(), json!("Explanatory")),
                key("outputStyle", words.prefs_style_learning(), json!("Learning")),
            ],
            Line::Attribution => vec![
                (standard, Edit::Key("attribution", None)),
                key("attribution", words.prefs_unsigned(), json!({ "commit": "", "pr": "" })),
            ],
            Line::ReasoningSummary => {
                let mut choices = vec![(standard, Edit::Key("model_reasoning_summary", None))];
                for kind in ["auto", "concise", "detailed", "none"] {
                    choices.push(key("model_reasoning_summary", words.prefs_summary_kind(kind), json!(kind)));
                }
                choices
            }
            Line::Verbosity => {
                let mut choices = vec![(standard, Edit::Key("model_verbosity", None))];
                for kind in ["low", "medium", "high"] {
                    choices.push(key("model_verbosity", words.prefs_verbosity_kind(kind), json!(kind)));
                }
                choices
            }
            Line::Summaries | Line::Git | Line::HideReasoning | Line::RawReasoning => {
                toggle(line.key().expect("a line of one key"))
            }
        }
    }

    /// The change that stands on a line now, as one of its choices is.
    fn standing(&self, line: Line) -> Option<Edit> {
        let table = self.table()?;
        let model = self.model();
        Some(match line {
            Line::Model => Edit::Key(self.host.model_key(), table.get(self.host.model_key()).cloned()),
            Line::Effort => Edit::Key(self.host.effort_key(), table.get(self.host.effort_key()).cloned()),
            Line::Window => Edit::Window(table.get(self.host.window_key()).and_then(Value::as_u64)),
            Line::Compact => Edit::Compact(compact_of(self.host, table, model)),
            other => {
                let key = other.key()?;
                Edit::Key(key, table.get(key).cloned())
            }
        })
    }

    /// What a line says: what is set, and beside it what that comes to.
    fn value(&self, ctx: &Ctx, line: Line) -> (String, String) {
        let words = &ctx.words;
        let Some(table) = self.table() else { return Default::default() };
        let model = self.model();
        let standard = words.prefs_standard().to_string();
        // Said as its choice is, where what stands is one of them; else as
        // it is written.
        let said = |written: Option<&Value>| match written {
            None => standard.clone(),
            Some(value) => self
                .choices(ctx, line)
                .into_iter()
                .find(|(_, edit)| matches!(edit, Edit::Key(_, Some(of)) if of == value))
                .map(|(said, _)| said)
                .unwrap_or_else(|| value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string())),
        };
        match line {
            Line::Model => {
                let about = match (table.get("model"), model) {
                    (None, Some(model)) => model.display_name.clone(),
                    _ => String::new(),
                };
                (said(table.get("model")), about)
            }
            Line::Effort => (said(table.get(self.host.effort_key())), String::new()),
            Line::Window => {
                let window = window_of(self.host, table, model);
                let set = table.get(self.host.window_key()).and_then(Value::as_u64);
                (set.map_or(standard, |size| words.prefs_size(size)), words.prefs_window_tip(&words.prefs_size(window)))
            }
            Line::Compact => {
                let window = window_of(self.host, table, model);
                let compact = compact_of(self.host, table, model);
                let said = match compact {
                    Compact::Standard => standard,
                    Compact::Share(share) => format!("{share}%"),
                    Compact::Never => words.prefs_never().to_string(),
                };
                let at = match (self.host, compact) {
                    (_, Compact::Never) => return (said, words.prefs_never_tip().to_string()),
                    (Host::Claude, Compact::Share(share)) => claude_compacts(window, Some(share)),
                    (Host::Claude, _) => claude_compacts(window, None),
                    (Host::Antigravity, _) => return Default::default(),
                    (Host::Codex, _) => table
                        .get("model_auto_compact_token_limit")
                        .and_then(Value::as_u64)
                        .unwrap_or((window as f64 * 0.9).round() as u64),
                };
                (said, words.prefs_compact_tip(&words.prefs_size(at)))
            }
            other => (said(other.key().and_then(|key| table.get(key))), String::new()),
        }
    }

    fn write(&mut self, ctx: &Ctx, edit: Edit) -> Act {
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let (who, host, models) = (self.who.clone(), self.host, self.models.clone());
        Act::Ask(Ask::new(move |world| async move {
            let written = profile::change(&world, &who, |profile| {
                let table = match host {
                    Host::Claude => &mut profile.claude,
                    Host::Codex => &mut profile.codex,
                    Host::Antigravity => profile.antigravity.get_or_insert_default(),
                };
                apply(host, table, &edit, &models);
            })
            .await;
            Came::Written(written.map(Box::new))
        }))
    }
}

impl View for PrefsPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        let who = self.who.clone();
        let agent = self.host.agent();
        vec![
            Ask::new(move |world| async move { Came::Profile(profile::read(&world, &who).await.map(Box::new)) }),
            Ask::new(move |world| async move { Came::Models(models_of(&world, agent).await) }),
        ]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(Over::Language(form)) = &mut self.over {
            form.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Profile(Ok(view)) => {
                self.view = Some(view);
                self.failed = None;
            }
            Came::Profile(Err(why)) => self.failed = Some(why),
            Came::Models(models) => self.models = models,
            Came::Written(Ok(view)) => {
                self.working = false;
                self.over = None;
                self.view = Some(view);
                self.said = Some((words.prefs_saved().to_string(), false));
            }
            Came::Written(Err(why)) => {
                self.working = false;
                let why =
                    format!("{}{}{}", words.prefs_save_failed(), words.colon(), crate::problem::said(&ctx.words, &why));
                match &mut self.over {
                    Some(Over::Language(form)) => form.failed(why),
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
        match &mut self.over {
            Some(Over::Choice(menu)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(edit) => {
                        self.over = None;
                        return self.write(ctx, edit);
                    }
                }
                return Act::Stay;
            }
            Some(Over::Language(form)) => {
                match form.key(ctx, &key) {
                    Formed::Nothing => {}
                    Formed::Left => self.over = None,
                    Formed::Send => {
                        // Nothing written follows the login's own setting.
                        let language = form.text("language");
                        form.working(ctx);
                        let value = (!language.is_empty()).then_some(Value::String(language));
                        return self.write(ctx, Edit::Key("language", value));
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        let lines = Line::of(self.host);
        if self.list.key(&key, lines.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter => {
                let Some(line) = lines.get(self.list.selected).copied() else { return Act::Stay };
                // An older hub keeps no profile, and takes no change to one.
                if !self.view.as_ref().is_some_and(|view| self.supported(view)) {
                    return Act::Stay;
                }
                if line == Line::Language {
                    let written = self.table().and_then(|table| table.get("language")).and_then(Value::as_str);
                    let field = Field::text("language", words.prefs_line(line), written.unwrap_or_default())
                        .hint(words.prefs_language_hint());
                    self.over = Some(Over::Language(Form::new(words.prefs_line(line), words.kit_save(), vec![field])));
                    return Act::Stay;
                }
                if line == Line::Model && self.models.is_empty() {
                    self.said = Some((words.prefs_no_models().to_string(), false));
                }
                let standing = self.standing(line);
                let items = self.choices(ctx, line).into_iter().map(|(said, edit)| Item::new(said, edit)).collect();
                let menu = Menu::new(words.prefs_line(line), items).on(move |edit| Some(edit) == standing.as_ref());
                self.over = Some(Over::Choice(menu));
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let lines = Line::of(self.host);
        let mut rows = Vec::new();
        match (&self.view, &self.failed) {
            (Some(view), _) if !self.supported(view) => rows.push(Row::new(quiet(ctx, words.settings_older_hub()))),
            (Some(_), _) => {
                let label = lines.iter().map(|line| text::width(words.prefs_line(*line))).max().unwrap_or(0) + 3;
                for (item, line) in lines.iter().enumerate() {
                    // The model and its context first, the quieter choices
                    // under a rule of their own.
                    match line {
                        Line::Window => paint::open_section(&mut rows, paint::section(words.prefs_context(), look)),
                        Line::Language | Line::ReasoningSummary => {
                            paint::open_section(&mut rows, paint::section(words.prefs_other(), look));
                        }
                        _ => {}
                    }
                    let name = words.prefs_line(*line);
                    let (value, about) = self.value(ctx, *line);
                    let left = TextLine::from(vec![
                        Span::styled(format!("{name}{}", " ".repeat(label - text::width(name))), muted),
                        Span::styled(value, look.text(Role::Text)),
                    ]);
                    rows.push(Row::new(left).right(TextLine::from(Span::styled(about, faint))).item(item));
                }
                rows.push(Row::blank());
                rows.push(Row::new(quiet(ctx, words.prefs_standard_tip())));
            }
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
        }
        self.list.clamp(lines.len());
        let editable = self.view.as_ref().is_some_and(|view| self.supported(view));
        let mut keys = Vec::new();
        if editable {
            keys.push(("Enter", words.kit_change()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let mut crumbs = self.crumbs.clone();
        crumbs.push(ctx.words.agent(self.host.agent()).to_string());
        let right = TextLine::from(Span::styled(format!("{}  ·  {}", self.who.account, self.who.hub), muted));
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Choice(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Language(form)) => form.draw_panel(ctx, frame, area, None),
            None => {}
        }
    }
}
