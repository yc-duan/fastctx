//! A conversation begun: the first words are typed at the foot, and above
//! them stands what it begins with, each a line that Tab leads to and Enter
//! changes: the agent's login it runs on and that login's limits, the
//! project, the machines and folders it is pointed at, its model and how
//! hard it reasons, the account's MCP servers it runs with, the files that
//! go with the words. Claude is given leave to work unattended first where
//! its login has none yet.

mod attachments;
mod layout;
mod picker;
use super::stored;
use std::collections::BTreeSet;
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::Said;
use fastctx_types::access::{HubAccount, Written};
use fastctx_types::agents::{
    AgentFacts, AgentModel, Choices, Fact, Integration, LoginStatus, MachineAgents, SessionOptions, WorldAgents,
};
use fastctx_types::focus::{Focus, FocusedMachine};
use fastctx_types::mcp::{Listed, McpCall, McpReply, ProfileView};
use fastctx_types::{AccountName, AgentName, HubName, TownName};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::kit::clipboard::{self, Clipped};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::folders::{FolderPick, Picked};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::talk::file_named;
use crate::pages::{Page, talk};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, Sub, View};

/// The agents a conversation can be opened with.
const AGENTS: [&str; 3] = ["codex", "claude", "antigravity"];

/// The most characters the first words hold when files go with them: longer
/// ones go as a file themselves, which is done only where they go alone.
const WORDS: usize = 30_000;

/// A login a conversation can run on, or why it cannot.
#[derive(Clone)]
struct Login {
    machine: Written,
    facts: AgentFacts,
    /// Why no conversation is opened on it, where none is.
    off: Option<&'static str>,
    /// Another's login lent to one of this computer's accounts: the account
    /// it works for, and whose machine it is where that is known.
    assists: Option<(HubAccount, Option<String>)>,
}

impl Login {
    /// Its folder, where it is not the agent's usual one. A login lent is
    /// named by the folder it was lent with.
    fn home(&self) -> Option<PathBuf> {
        use fastctx_types::agents::HomeFound;
        let lent = self.assists.is_some();
        self.facts.home.as_ref().filter(|home| lent || home.found != HomeFound::Default).map(|home| home.dir.clone())
    }

    fn models(&self) -> &[AgentModel] {
        match &self.facts.models {
            Fact::Known { value } => value,
            _ => &[],
        }
    }

    /// The same login as `other`.
    fn is(&self, other: &Login) -> bool {
        self.machine == other.machine
            && self.facts.agent == other.facts.agent
            && self.facts.home == other.facts.home
            && self.assists == other.assists
    }
}

/// A login of which nothing is told but whose it is: one lent from a
/// machine that tells this account no more.
fn untold(agent: AgentName, home: Option<PathBuf>) -> AgentFacts {
    use fastctx_types::agents::{AgentHome, HomeFound};
    let unknown = || "not told to this account";
    AgentFacts {
        agent,
        home: home.map(|dir| AgentHome { dir, found: HomeFound::Added }),
        account: Fact::unavailable(unknown()),
        limits: Fact::unavailable(unknown()),
        program: Fact::unavailable(unknown()),
        version: Fact::unavailable(unknown()),
        launch: Fact::unavailable(unknown()),
        login: Fact::unavailable(unknown()),
        models: Fact::unavailable(unknown()),
        integration: Fact::unavailable(unknown()),
        unattended: Fact::unavailable(unknown()),
        timings: Vec::new(),
        drift: None,
        workbench: false,
    }
}

/// What the conversation begins with, a line each.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Setting {
    Agent,
    Account,
    Project,
    Places,
    Model,
    Effort,
    Mcp,
    Privacy,
    Files,
}

enum OpeningFailure {
    Unknown,
    Failed(String),
}

impl From<fastctx_client::Error> for OpeningFailure {
    fn from(error: fastctx_client::Error) -> Self {
        if error.is_unconfirmed() { Self::Unknown } else { Self::Failed(error.to_string()) }
    }
}

enum Came {
    Agents(Result<Box<WorldAgents>, String>),
    Servers(Vec<Listed>),
    /// Leave was given; the conversation is opened next.
    Consented(Result<(), String>),
    /// The profile of the account it works for: its own choice of model
    /// and effort for each agent.
    Profile(Result<Box<ProfileView>, String>),
    /// What the clipboard of this computer gave.
    Clipped(Clipped),
    Library(Box<Result<Menu<stored::Original>, String>>),
    Opened(Result<(Said, String), OpeningFailure>),
}

/// A choice in the files that go with the words.
#[derive(Clone)]
enum FileChoice {
    Stored,
    Unlink(usize),
    /// A file by its path.
    Path,
    /// The picture on the clipboard.
    Clipboard,
    /// The one at this place taken off.
    Remove(usize),
}

enum Over {
    Agent(Box<picker::Picker>),
    Account(Menu<usize>),
    Project(Menu<Option<TownName>>),
    /// What it is pointed at: one to take away, or another to add.
    Places(Menu<Option<(usize, Option<usize>)>>),
    Machine(Menu<Written>),
    Folder(Written, Box<FolderPick>),
    Model(Menu<String>),
    Effort(Menu<String>),
    Mcp(Form),
    /// The files that go with the words: one to take away, or another.
    Files(Menu<FileChoice>),
    Stored(Menu<stored::Original>),
    File(Form),
    /// Leave for Claude to work unattended.
    Consent(Confirm),
}

pub struct NewTalkPage {
    town: Option<TownName>,
    agents: Option<Box<WorldAgents>>,
    agents_failed: Option<String>,
    login: Option<Login>,
    /// The account it works for, where this computer is logged in to more
    /// than one: its place among them.
    account: usize,
    focus: Focus,
    model: Option<String>,
    effort: Option<String>,
    /// The profile of the account it works for, once read.
    profile: Option<Box<ProfileView>>,
    servers: Vec<Listed>,
    private_chat: bool,
    mcp_off: BTreeSet<String>,
    files: Vec<PathBuf>,
    stored: Vec<stored::Original>,
    editor: Editor,
    /// The line the keys are on, while they are on what it begins with.
    at: Option<usize>,
    over: Option<Over>,
    starting: bool,
    said: Option<(String, bool)>,
}

impl NewTalkPage {
    /// A conversation to be opened in the project `town`, or in none.
    pub fn new(town: Option<TownName>) -> Self {
        Self {
            town,
            agents: None,
            agents_failed: None,
            login: None,
            account: 0,
            focus: Focus::default(),
            model: None,
            effort: None,
            profile: None,
            servers: Vec::new(),
            private_chat: false,
            mcp_off: BTreeSet::new(),
            files: Vec::new(),
            stored: Vec::new(),
            editor: Editor::multi(),
            at: None,
            over: None,
            starting: false,
            said: None,
        }
    }

    pub(crate) fn with_originals(ctx: &Ctx, files: Vec<stored::Original>) -> Self {
        let mut page = Self::new(None);
        if let Some(first) = files.first()
            && let Some(at) = Self::accounts(ctx).iter().position(|(id, ..)| first.belongs(id))
        {
            page.account = at;
        }
        page.stored = files;
        page
    }

    /// Every login the World told of, those a conversation opens on first.
    fn logins(&self, ctx: &Ctx) -> Vec<Login> {
        let words = &ctx.words;
        let Some(agents) = &self.agents else { return Vec::new() };
        let mut logins = Vec::new();
        for machine in &agents.machines {
            let MachineAgents::Answered { reply, observation } = machine else { continue };
            let retained =
                observation.as_ref().is_some_and(|told| told.retained_at.is_some() || !told.unanswered.is_empty());
            for facts in &reply.agents {
                if !AGENTS.contains(&facts.agent.as_str()) {
                    continue;
                }
                let gone = matches!(&facts.program, Fact::Known { value: None })
                    || matches!(&facts.program, Fact::Known { value: Some(program) } if !program.exists);
                let off = if retained {
                    Some(words.inventory_previous())
                } else if gone {
                    Some(words.agent_not_installed())
                } else if !matches!(&facts.integration, Fact::Known { value: Integration::In }) {
                    Some(words.new_not_applied())
                } else if reply.by_login && !facts.workbench {
                    Some(words.new_workbench_off())
                } else if matches!(&facts.login, Fact::Known { value: LoginStatus::LoggedOut }) {
                    Some(words.agent_logged_out())
                } else {
                    None
                };
                let machine = fastctx_types::observation::written(
                    &reply.machine,
                    observation.as_ref().map(|known| &known.source),
                );
                logins.push(Login { machine, facts: facts.clone(), off, assists: None });
            }
        }
        // The logins others lent to this computer's accounts, where the
        // account cannot work on that machine already.
        for hub in ctx.world.iter().flat_map(|world| world.accounts.hubs.iter()) {
            for assist in hub.assists.iter().filter(|assist| hub.logins.contains(&assist.account)) {
                if !AGENTS.contains(&assist.agent.as_str()) {
                    continue;
                }
                let machine = Written::from(&assist.machine);
                let listed = logins.iter().any(|login| {
                    login.machine.name == machine.name
                        && login.facts.agent == assist.agent
                        && login.home() == assist.home
                });
                if listed {
                    continue;
                }
                let owner = hub
                    .members
                    .iter()
                    .find(|member| member.name == assist.machine)
                    .and_then(|member| member.home.clone());
                let to = HubAccount { hub: hub.hub.clone(), account: assist.account.clone() };
                logins.push(Login {
                    machine,
                    facts: untold(assist.agent.clone(), assist.home.clone()),
                    off: None,
                    assists: Some((to, owner.map(|owner| owner.to_string()))),
                });
            }
        }
        logins.sort_by_key(|login| login.off.is_some());
        logins
    }

    /// The accounts this computer is logged in to.
    fn accounts(ctx: &Ctx) -> Vec<(HubAccount, HubName, AccountName)> {
        ctx.world
            .iter()
            .flat_map(|world| world.accounts.hubs.iter())
            .flat_map(|hub| {
                hub.logins.iter().map(|account| {
                    (HubAccount { hub: hub.hub.clone(), account: account.clone() }, hub.name.clone(), account.clone())
                })
            })
            .collect()
    }

    /// The account a conversation opened now works for: the one a login
    /// lent was lent to, else the one chosen among those this computer is
    /// logged in to; with its hub's name.
    fn works_for(&self, ctx: &Ctx) -> Option<(HubName, AccountName)> {
        let account = match self.login.as_ref().and_then(|login| login.assists.as_ref()) {
            Some((to, _)) => to.clone(),
            None => Self::accounts(ctx).into_iter().nth(self.account).map(|(account, ..)| account)?,
        };
        let hub = ctx.world.as_ref()?.accounts.hubs.iter().find(|hub| hub.hub == account.hub)?.name.clone();
        Some((hub, account.account))
    }

    /// Reads the profile of the account it works for, as that is first known
    /// or changes; what was read of another is let go at once.
    fn ask_profile(&mut self, ctx: &Ctx) -> Option<Ask> {
        self.profile = None;
        let (hub, account) = self.works_for(ctx)?;
        Some(Ask::new(move |world| async move {
            Came::Profile(
                world.profile_read(Some(hub), Some(account)).await.map(Box::new).map_err(|error| error.to_string()),
            )
        }))
    }

    /// The account's own choice of `key` for the login's agent.
    fn preferred(&self, login: &Login, key: &str) -> Option<String> {
        let profile = &self.profile.as_ref()?.profile;
        let table = match login.facts.agent.as_str() {
            "claude" => &profile.claude,
            "codex" => &profile.codex,
            "antigravity" => profile.antigravity.as_ref()?,
            _ => return None,
        };
        table.get(key)?.as_str().map(str::to_string)
    }

    /// The model chosen here, else the account's own, else the one last
    /// chosen for the agent on this computer, else the login's usual one.
    fn model_of<'a>(&self, login: &'a Login) -> Option<&'a AgentModel> {
        let models = login.models();
        let named = |name: String| models.iter().find(|model| model.model == name);
        self.model
            .clone()
            .and_then(named)
            .or_else(|| self.preferred(login, "model").and_then(named))
            .or_else(|| crate::chosen::last(login.facts.agent.as_str(), "model").and_then(named))
            .or_else(|| models.iter().find(|model| model.is_default))
            .or(models.first())
    }

    /// The effort chosen here, else the account's own, else the one last
    /// chosen for the agent on this computer, where `model` takes it; else
    /// the model's usual one.
    fn effort_of(&self, login: &Login, model: &AgentModel) -> String {
        let agent = login.facts.agent.as_str();
        let key = match agent {
            "claude" => "effortLevel",
            "antigravity" => "thought_level",
            _ => "model_reasoning_effort",
        };
        let takes = |effort: &String| model.reasoning_efforts.iter().any(|one| one.effort == *effort);
        self.effort
            .clone()
            .filter(takes)
            .or_else(|| self.preferred(login, key).filter(takes))
            .or_else(|| crate::chosen::last(agent, "effort").filter(takes))
            .unwrap_or_else(|| model.default_reasoning_effort.clone())
    }

    /// The lines shown: an account only where there are several, a model
    /// and an effort where the login tells any, servers where there are.
    fn settings(&self, ctx: &Ctx) -> Vec<Setting> {
        let mut settings = vec![Setting::Agent];
        if Self::accounts(ctx).len() > 1 {
            settings.push(Setting::Account);
        }
        settings.extend([Setting::Project, Setting::Places]);
        if let Some(login) = &self.login {
            if !login.models().is_empty() {
                settings.push(Setting::Model);
            }
            if self.model_of(login).is_some_and(|model| !model.reasoning_efforts.is_empty()) {
                settings.push(Setting::Effort);
            }
        }
        if !self.servers.is_empty() {
            settings.push(Setting::Mcp);
        }
        settings.push(Setting::Privacy);
        settings.push(Setting::Files);
        settings
    }

    fn ask_servers(&self, ctx: &Ctx) -> Ask {
        let account = Self::accounts(ctx).into_iter().nth(self.account);
        let (hub, account) = match account {
            Some((_, hub, account)) => (Some(hub), Some(account)),
            None => (None, None),
        };
        Ask::new(move |world| async move {
            Came::Servers(match world.mcp(hub, account, McpCall::List).await {
                Ok(McpReply::Listed { servers }) => servers,
                _ => Vec::new(),
            })
        })
    }

    /// A login's limits in a few words: `5h 31% · 7d 12%`.
    fn limits(ctx: &Ctx, facts: &AgentFacts) -> String {
        let Fact::Known { value: limits } = &facts.limits else { return String::new() };
        let mut windows: Vec<_> = limits.windows.iter().collect();
        windows.sort_by_key(|window| window.minutes.unwrap_or(u32::MAX));
        windows
            .iter()
            .map(|window| {
                // A length of nothing is a length not told.
                let minutes = window.minutes.filter(|minutes| *minutes > 0);
                let label = ctx.words.model_window(facts.agent.as_str(), &window.name, minutes);
                if window.resets_at.is_some_and(|at| at <= ctx.now) {
                    format!("{label} {}", ctx.words.limit_reset())
                } else {
                    format!("{label} {}%", (window.used_tenths + 5) / 10)
                }
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// A login named: its agent and machine, and its folder where it is not
    /// the agent's usual one.
    fn named(ctx: &Ctx, login: &Login) -> String {
        if let Some((_, owner)) = &login.assists {
            let machine = login.machine.to_string();
            return ctx.words.assisting_choice(&machine, owner.as_deref(), login.facts.agent.as_str());
        }
        let mut name = format!("{} · {}", ctx.words.agent(login.facts.agent.as_str()), login.machine);
        if let Some(home) = login.home() {
            name = format!("{name} · {}", home.display());
        }
        name
    }

    /// Whose login it is, as far as it tells.
    fn whose(facts: &AgentFacts) -> String {
        let Fact::Known { value: account } = &facts.account else { return String::new() };
        [account.email.clone(), account.plan.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    /// Opens the editor of the line `setting`.
    fn open(&mut self, ctx: &Ctx, setting: Setting) {
        let words = &ctx.words;
        self.said = None;
        self.over = match setting {
            Setting::Agent => Some(Over::Agent(Box::new(picker::Picker::new(self.logins(ctx), self.login.as_ref())))),
            Setting::Account => {
                let chosen = self.account;
                let items = Self::accounts(ctx)
                    .into_iter()
                    .enumerate()
                    .map(|(index, (_, hub, account))| Item::new(account.to_string(), index).about(hub.to_string()))
                    .collect();
                Some(Over::Account(Menu::new(words.new_account(), items).on(move |index| *index == chosen)))
            }
            Setting::Project => {
                let mut items = vec![Item::new(words.no_project(), None)];
                for town in ctx.world.iter().flat_map(|world| world.towns.iter()) {
                    items.push(Item::new(town.record.name.clone(), Some(town.town.clone())).about(town.town.as_str()));
                }
                let chosen = self.town.clone();
                Some(Over::Project(Menu::new(words.new_project(), items).finding().on(move |town| *town == chosen)))
            }
            Setting::Places => {
                let mut items = vec![Item::new(words.new_place_add(), None)];
                for (at, machine) in self.focus.machines.iter().enumerate() {
                    if machine.folders.is_empty() {
                        let name = words.new_place_remove(&machine.machine.to_string());
                        items.push(Item::new(name, Some((at, None))));
                    }
                    for (folder, path) in machine.folders.iter().enumerate() {
                        let name = words.new_place_remove(&format!("{}  {path}", machine.machine));
                        items.push(Item::new(name, Some((at, Some(folder)))));
                    }
                }
                Some(Over::Places(Menu::new(words.new_places(), items)))
            }
            Setting::Model => {
                let Some(login) = &self.login else { return };
                let chosen = self.model_of(login).map(|model| model.model.clone());
                let items = login
                    .models()
                    .iter()
                    .map(|model| {
                        let about = if model.is_default { words.new_usual() } else { "" };
                        Item::new(model.display_name.clone(), model.model.clone()).about(about)
                    })
                    .collect();
                Some(Over::Model(Menu::new(words.model_title(), items).on(move |model| Some(model) == chosen.as_ref())))
            }
            Setting::Effort => {
                let Some(login) = self.login.as_ref() else { return };
                let Some(model) = self.model_of(login) else { return };
                let chosen = self.effort_of(login, model);
                let items = model
                    .reasoning_efforts
                    .iter()
                    .map(|effort| Item::new(words.effort(&effort.effort), effort.effort.clone()))
                    .collect();
                Some(Over::Effort(Menu::new(words.model_effort(), items).on(move |effort| *effort == chosen)))
            }
            Setting::Mcp => {
                let options = self
                    .servers
                    .iter()
                    .map(|server| (server.name.clone(), server.name.clone(), !self.mcp_off.contains(&server.name)))
                    .collect();
                let fields = vec![Field::ticks("servers", "MCP", options)];
                Some(Over::Mcp(Form::new(words.new_mcp(), words.kit_confirm(), fields)))
            }
            Setting::Privacy => {
                self.private_chat = !self.private_chat;
                None
            }
            Setting::Files => {
                let mut items = vec![
                    Item::new(words.attach_add(), FileChoice::Path),
                    Item::new(words.clip_picture(), FileChoice::Clipboard).about("Ctrl+V  Alt+V"),
                ];
                if self.works_for(ctx).is_some() {
                    items.push(Item::new(stored::label(words), FileChoice::Stored));
                }
                for (i, file) in self.stored.iter().enumerate() {
                    items.push(
                        Item::new(words.new_place_remove(file.name()), FileChoice::Unlink(i))
                            .about(file.entry.file.name.to_string()),
                    );
                }
                // A file by its name, where it is beside it: a picture kept
                // from the clipboard lies deep in a temporary folder.
                for (at, path) in self.files.iter().enumerate() {
                    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    let folder = path.parent().map(|folder| folder.display().to_string()).unwrap_or_default();
                    let folder = text::fit_tail(&folder, 32);
                    items.push(Item::new(words.new_place_remove(&name), FileChoice::Remove(at)).about(folder));
                }
                Some(Over::Files(Menu::new(words.new_files(), items)))
            }
        };
    }

    /// Reads the clipboard of this computer for a picture to go with the
    /// words.
    fn ask_clipboard() -> Act {
        Act::Ask(Ask::new(|_world| async {
            let clipped = tokio::task::spawn_blocking(clipboard::picture).await;
            Came::Clipped(clipped.unwrap_or_else(|error| Clipped::Not(error.to_string())))
        }))
    }

    /// Opens the conversation, first giving Claude leave where it has none.
    fn begin(&mut self, ctx: &Ctx) -> Act {
        let words = &ctx.words;
        let Some(login) = self.login.clone() else {
            self.said = Some((words.new_no_agent().to_string(), true));
            return Act::Stay;
        };
        if let Some(reason) = login.off {
            self.said = Some((reason.to_string(), true));
            return Act::Stay;
        }
        if self.editor.text().trim().is_empty() {
            self.said = Some((words.say_something_first().to_string(), true));
            return Act::Stay;
        }
        if (!self.files.is_empty() || !self.stored.is_empty()) && self.editor.text().chars().count() > WORDS {
            self.said = Some((words.new_words_long().to_string(), true));
            return Act::Stay;
        }
        // A login known to have no leave yet is asked for it; one that does
        // not say is left to its host.
        let unattended = matches!(login.facts.unattended, Fact::Known { value: false });
        if login.facts.agent.as_str() == "claude" && unattended {
            self.over = Some(Over::Consent(Confirm::new(
                words.new_consent_title(),
                words.new_consent_what(),
                words.new_consent(),
            )));
            return Act::Stay;
        }
        self.start(ctx, login)
    }

    fn start(&mut self, ctx: &Ctx, login: Login) -> Act {
        self.starting = true;
        self.said = Some((ctx.words.new_starting().to_string(), false));
        let text = self.editor.text().to_string();
        let model = self.model_of(&login);
        let options = SessionOptions {
            model: model.map(|model| model.model.clone()),
            reasoning_effort: model.and_then(|model| {
                let chosen = self.effort_of(&login, model);
                model.reasoning_efforts.iter().any(|effort| effort.effort == chosen).then_some(chosen)
            }),
            ..Default::default()
        };
        // A login lent works for the account it was lent to; else the
        // account is named only where there are several to tell apart.
        let accounts = Self::accounts(ctx);
        let account = match &login.assists {
            Some((to, _)) => Some(to.clone()),
            None if accounts.len() > 1 || !self.stored.is_empty() => {
                accounts.get(self.account).map(|(account, ..)| account.clone())
            }
            None => None,
        };
        if self.stored.iter().any(|file| account.as_ref().is_none_or(|a| !file.belongs(a))) {
            self.starting = false;
            self.said = Some((
                ctx.words
                    .pick(
                        "请选择原件所属的账号，或移除后重新选择文件",
                        "Choose the originals’ account or remove them and select again",
                    )
                    .into(),
                true,
            ));
            return Act::Stay;
        }
        let choices = Choices {
            account,
            focus: self.focus.clone(),
            home: login.home(),
            files_on: None,
            private_chat: self.private_chat,
            mcp_off: self.mcp_off.clone(),
        };
        let stored = self.stored.clone();
        let (agent, town, machine, files) =
            (login.facts.agent.clone(), self.town.clone(), login.machine.clone(), self.files.clone());
        Act::Ask(Ask::new(move |world| async move {
            let opened = async {
                if files.is_empty() && stored.is_empty() {
                    return world
                        .open_long(agent, town, Some(machine), text, options, choices)
                        .await
                        .map_err(OpeningFailure::from);
                }
                let attachments = attachments::prepare(&world, &agent, &town, &machine, &choices, &files, &stored)
                    .await
                    .map_err(OpeningFailure::Failed)?;
                let opened = world
                    .open_with_attachments(agent, town, Some(machine), text.clone(), options, attachments, choices)
                    .await
                    .map(|said| (said, text))
                    .map_err(OpeningFailure::from);
                if opened.is_ok() {
                    files.iter().for_each(|path| clipboard::forget(path));
                }
                opened
            }
            .await;
            Came::Opened(opened)
        }))
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Agent(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(selected) => {
                    self.over = None;
                    if let Some(login) = self.logins(ctx).into_iter().find(|one| one.is(&selected) && one.off.is_none())
                    {
                        // Another login has other models.
                        if self.login.as_ref().is_none_or(|held| !held.is(&login)) {
                            self.model = None;
                            self.effort = None;
                        }
                        self.login = Some(login);
                        // A login lent works for the account it was lent to.
                        return self.ask_profile(ctx).map_or(Act::Stay, Act::Ask);
                    }
                }
            },
            Over::Account(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(index) => {
                    self.over = None;
                    self.account = index;
                    self.mcp_off.clear();
                    let mut acts = vec![Act::Ask(self.ask_servers(ctx))];
                    acts.extend(self.ask_profile(ctx).map(Act::Ask));
                    return Act::All(acts);
                }
            },
            Over::Project(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(town) => {
                    self.over = None;
                    self.town = town;
                }
            },
            Over::Places(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(None) => {
                    let machines: Vec<Item<Written>> = self
                        .logins(ctx)
                        .iter()
                        .map(|login| login.machine.clone())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .map(|machine| Item::new(machine.to_string(), machine))
                        .collect();
                    self.over = Some(Over::Machine(Menu::new(words.where_pick_machine(), machines).finding()));
                }
                Chose::Took(Some((at, folder))) => {
                    self.over = None;
                    let machine = &mut self.focus.machines[at];
                    if let Some(folder) = folder {
                        machine.folders.remove(folder);
                    }
                    if machine.folders.is_empty() {
                        self.focus.machines.remove(at);
                    }
                }
            },
            Over::Machine(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(machine) => {
                    let (pick, ask) = FolderPick::new(words.where_pick_folder(), machine.clone(), None, true);
                    self.over = Some(Over::Folder(machine, Box::new(pick)));
                    return Act::Ask(ask);
                }
            },
            Over::Folder(machine, pick) => match pick.key(ctx, key) {
                Picked::Nothing => {}
                Picked::Left => self.over = None,
                Picked::Ask(ask) => return Act::Ask(ask),
                Picked::Took(folder) => {
                    let machine = machine.clone();
                    self.over = None;
                    let at = match self.focus.machines.iter().position(|one| one.machine == machine) {
                        Some(at) => at,
                        None => {
                            self.focus.machines.push(FocusedMachine { machine, folders: Vec::new() });
                            self.focus.machines.len() - 1
                        }
                    };
                    if let Some(folder) = folder
                        && !self.focus.machines[at].folders.contains(&folder)
                    {
                        self.focus.machines[at].folders.push(folder);
                    }
                }
            },
            Over::Model(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(model) => {
                    self.over = None;
                    if self.model.as_ref() != Some(&model) {
                        self.effort = None;
                    }
                    if let Some(login) = &self.login {
                        crate::chosen::set_last(login.facts.agent.as_str(), "model", &model);
                    }
                    self.model = Some(model);
                }
            },
            Over::Effort(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(effort) => {
                    self.over = None;
                    if let Some(login) = &self.login {
                        crate::chosen::set_last(login.facts.agent.as_str(), "effort", &effort);
                    }
                    self.effort = Some(effort);
                }
            },
            Over::Mcp(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let on: BTreeSet<String> = form.ticked("servers").into_iter().collect();
                    self.mcp_off = self
                        .servers
                        .iter()
                        .map(|server| server.name.clone())
                        .filter(|name| !on.contains(name))
                        .collect();
                    self.over = None;
                }
            },
            Over::Files(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(FileChoice::Stored) => {
                    self.over = None;
                    if let Some(account) = self.works_for(ctx) {
                        let w = *words;
                        self.said = Some((w.lines_reading().to_owned(), false));
                        return Act::Ask(Ask::new(move |world| async move {
                            Came::Library(Box::new(stored::picker(&world, account, w).await))
                        }));
                    }
                }
                Chose::Took(FileChoice::Unlink(at)) => {
                    self.stored.remove(at);
                    self.over = None;
                }
                Chose::Took(FileChoice::Path) => {
                    let fields =
                        vec![Field::text("path", words.attach_path(), "").hint(words.attach_path_hint()).needed()];
                    self.over = Some(Over::File(Form::new(words.attach_add(), words.attach_add(), fields)));
                }
                Chose::Took(FileChoice::Clipboard) => {
                    self.over = None;
                    return Self::ask_clipboard();
                }
                Chose::Took(FileChoice::Remove(at)) => {
                    self.over = None;
                    self.files.remove(at);
                }
            },
            Over::Stored(menu) => match menu.key(key) {
                Chose::Left => self.over = None,
                Chose::Nothing => {}
                Chose::Took(file) => {
                    if !self.stored.iter().any(|f| f.entry.file.original == file.entry.file.original) {
                        self.stored.push(file);
                    }
                    self.over = None
                }
            },
            Over::File(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => match file_named(&form.text("path")) {
                    Some(path) => {
                        self.over = None;
                        if !self.files.contains(&path) {
                            self.files.push(path);
                        }
                    }
                    None => form.wrong("path", words.attach_no_file()),
                },
            },
            Over::Consent(confirm) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let Some(login) = &self.login else { return Act::Stay };
                    let (machine, home) = (login.machine.clone(), login.home());
                    return Act::Ask(Ask::new(move |world| async move {
                        Came::Consented(
                            world
                                .claude_consent(machine, true, home)
                                .await
                                .map(|_| ())
                                .map_err(|error| error.to_string()),
                        )
                    }));
                }
            },
        }
        Act::Stay
    }
}

impl View for NewTalkPage {
    fn start(&mut self, ctx: &Ctx) -> Vec<Ask> {
        vec![self.ask_servers(ctx)]
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top {
            return Vec::new();
        }
        vec![super::inventory::follow(|world| async move { world.agents_at_once(None).await }, Came::Agents)]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        true
    }

    fn unsaved(&self) -> bool {
        (!self.editor.is_empty() || !self.stored.is_empty() || !self.files.is_empty()) && !self.starting
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Agent(menu)) => menu.paste(&pasted),
            Some(Over::Account(menu)) => menu.paste(&pasted),
            Some(Over::Project(menu)) => menu.paste(&pasted),
            Some(Over::Stored(menu)) => menu.paste(&pasted),
            Some(Over::Machine(menu)) => menu.paste(&pasted),
            Some(Over::Model(menu) | Over::Effort(menu)) => menu.paste(&pasted),
            Some(Over::Folder(_, pick)) => return pick.paste(&pasted).map_or(Act::Stay, Act::Ask),
            Some(Over::Mcp(form) | Over::File(form)) => form.paste(&pasted),
            Some(Over::Places(_) | Over::Files(_) | Over::Consent(_)) => {}
            None => {
                // A file's path pasted whole goes with the words.
                match file_named(&pasted) {
                    Some(path) => {
                        if !self.files.contains(&path) {
                            self.files.push(path);
                        }
                    }
                    None => self.editor.insert(&pasted),
                }
                self.at = None;
            }
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let got = match &mut self.over {
            Some(Over::Folder(_, pick)) => match pick.got(got) {
                Ok(()) => return Act::Stay,
                Err(got) => got,
            },
            _ => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Agents(Ok(agents)) => {
                self.agents = Some(agents);
                self.agents_failed = None;
                if matches!(self.over, Some(Over::Agent(_))) {
                    let items = self.logins(ctx);
                    if let Some(Over::Agent(menu)) = &mut self.over {
                        menu.refill(items);
                    }
                }
                if !self.starting
                    && let Some(selected) = self.login.as_ref()
                {
                    // A late answer may insert rows before the current one.
                    // Never redirect a draft to another account or machine.
                    let found = self.logins(ctx).into_iter().find(|one| one.is(selected));
                    if let Some(found) = found {
                        self.login = Some(found);
                    } else if let Some(prior) = &mut self.login {
                        prior.off = Some(words.login_gone());
                    }
                }
                // The first login a conversation opens on, this computer's
                // before another's, until one is chosen.
                if self.login.is_none() {
                    let here = ctx.world.as_ref().map(|world| Written::from(&world.here));
                    let logins = self.logins(ctx);
                    let open = |login: &&Login| login.off.is_none();
                    self.login = logins
                        .iter()
                        .filter(open)
                        .find(|login| Some(&login.machine) == here.as_ref())
                        .or_else(|| logins.iter().find(open))
                        .cloned();
                    if let Some(ask) = self.ask_profile(ctx) {
                        return Act::Ask(ask);
                    }
                }
            }
            Came::Agents(Err(why)) => self.agents_failed = Some(why),
            Came::Profile(Ok(profile)) => self.profile = Some(profile),
            // An older hub keeps no profile: the conversation starts as the
            // login and this computer would have it.
            Came::Profile(Err(_)) => {}
            Came::Servers(servers) => self.servers = servers,
            Came::Library(result) => {
                self.said = None;
                match *result {
                    Ok(menu) if self.over.is_none() && !self.starting => self.over = Some(Over::Stored(menu)),
                    Ok(_) => {}
                    Err(failure) => self.said = Some((crate::problem::said(words, &failure), true)),
                }
            }
            Came::Clipped(clipped) => {
                self.said = Some(match clipped {
                    Clipped::Picture(path) => {
                        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                        self.files.push(path);
                        (words.attach_done(&name), false)
                    }
                    Clipped::Nothing => (words.clip_no_picture().to_string(), false),
                    Clipped::Remote => (words.clip_remote().to_string(), false),
                    Clipped::Not(why) => (words.clip_not(&why), true),
                });
            }
            Came::Consented(Ok(())) => {
                self.over = None;
                if let Some(login) = self.login.clone() {
                    return self.start(ctx, login);
                }
            }
            Came::Consented(Err(why)) => {
                if let Some(Over::Consent(confirm)) = &mut self.over {
                    confirm.failed(crate::problem::said(&ctx.words, &why));
                }
            }
            Came::Opened(Ok((said, first))) => {
                let Some(login) = &self.login else { return Act::Stay };
                let here =
                    ctx.world.as_ref().map(|world| world.here.clone()).unwrap_or_else(|| said.to.machine.clone());
                let project = self
                    .town
                    .as_ref()
                    .and_then(|town| ctx.world.as_ref()?.towns.iter().find(|one| one.town == *town))
                    .map(|town| town.record.name.clone());
                let page = talk::TalkPage::opened(
                    login.facts.agent.to_string(),
                    self.town.clone(),
                    project,
                    first,
                    said,
                    here,
                );
                return Act::Replace(Page::Talk(Box::new(page)));
            }
            Came::Opened(Err(OpeningFailure::Unknown)) => {
                self.starting = false;
                self.said = Some((words.new_unconfirmed().into(), true));
            }
            Came::Opened(Err(OpeningFailure::Failed(why))) => {
                self.starting = false;
                self.said = Some((
                    format!("{}{}{}", words.new_failed(), words.colon(), crate::problem::said(&ctx.words, &why)),
                    true,
                ));
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        if self.starting {
            return Act::Stay;
        }
        let settings = self.settings(ctx);
        // The keys on what it begins with: the arrows choose a line, Enter
        // changes it, Tab and Esc lead back to the words.
        if let Some(at) = self.at {
            let at = at.min(settings.len() - 1);
            match key.code {
                KeyCode::Up => self.at = Some(at.saturating_sub(1)),
                KeyCode::Down => self.at = Some((at + 1).min(settings.len() - 1)),
                KeyCode::Home => self.at = Some(0),
                KeyCode::End => self.at = Some(settings.len() - 1),
                KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right => self.open(ctx, settings[at]),
                KeyCode::Tab | KeyCode::Esc | KeyCode::BackTab => self.at = None,
                _ => {}
            }
            return Act::Stay;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('k') {
            return Act::Stay;
        }
        if clipboard::asks_picture(&key) {
            return Self::ask_clipboard();
        }
        match key.code {
            KeyCode::Esc => return Act::Back,
            KeyCode::Tab | KeyCode::BackTab => {
                self.at = Some(if key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT) {
                    settings.len() - 1
                } else {
                    0
                });
                return Act::Stay;
            }
            _ => {}
        }
        match self.editor.message_key(&key) {
            Edit::Enter => self.begin(ctx),
            Edit::Changed => {
                self.said = None;
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        if let Some(Over::Agent(menu)) = &mut self.over {
            menu.draw(ctx, frame, area);
            return;
        }
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let column = parts.body;
        let buffer = frame.buffer_mut();
        let crumbs = vec![words.world().to_string(), words.new_title().to_string()];
        paint::header(buffer, parts.header, look, &crumbs, &Line::default());

        // The place to type, at the foot, as a conversation's is: a block
        // on a raised ground, half a row of it above and below, the words
        // behind `›`.
        let footer = parts.footer;
        let left = column.x.saturating_sub(2);
        let outer = (column.width + 3).min(buffer.area.right().saturating_sub(left));
        let typing_width = (outer as usize).saturating_sub(4);
        let (mut lines, caret) = self.editor.layout(typing_width, look.text(Role::Text));
        let empty = self.editor.text().is_empty();
        if empty {
            lines = vec![Line::from(Span::styled(words.new_first_words(), look.text(Role::Faint)))];
        }
        let most = (area.height / 3).max(1) as usize;
        let first_shown = (caret.0 + 1).saturating_sub(most);
        let shown = lines.len().min(most);
        let box_bottom = footer.y.saturating_sub(2);
        let words_top = box_bottom.saturating_sub(shown as u16);
        let box_top = words_top.saturating_sub(1);
        let block = Rect { x: left, y: words_top, width: outer, height: shown as u16 };
        self.setup_sheet(ctx, buffer, area, box_top.saturating_sub(1));
        let layout = text::Layout::default();
        if let Some(ground) = look.color(Role::Raised) {
            let half = look.text(Role::Ground).fg(ground);
            let across = outer as usize;
            layout.write_line(buffer, Rect::new(left, box_top, outer, 1), &Line::styled("▄".repeat(across), half));
            layout.write_line(buffer, Rect::new(left, box_bottom, outer, 1), &Line::styled("▀".repeat(across), half));
            paint::fill(buffer, block, look.on(Role::Text, Role::Raised));
        }
        layout.write_line(buffer, Rect::new(left, words_top, 1, 1), &Line::styled("›", look.text(Role::Accent)));
        for (row, line) in lines.iter().skip(first_shown).take(shown).enumerate() {
            let y = words_top + row as u16;
            paint::line(buffer, left + 2, y, typing_width as u16, line, &Line::default(), false, look);
        }
        paint::reground(buffer, block, look, Role::Raised);
        paint::lift_rules(buffer, block, look);
        // Above it, what is going on or went wrong.
        let status = Rect { y: box_top.saturating_sub(1), height: 1, ..column };
        let said = match (&self.said, &self.agents_failed, &self.agents) {
            (Some((said, wrong)), ..) => {
                Some(Line::from(Span::styled(said.clone(), look.text(if *wrong { Role::Wrong } else { Role::Faint }))))
            }
            (None, Some(why), _) => Some(Line::from(Span::styled(
                format!("{}{}{}", words.new_agents_unread(), words.colon(), text::first_line(why)),
                look.text(Role::Wrong),
            ))),
            (None, None, None) => Some(Line::from(Span::styled(words.new_agents_reading(), look.text(Role::Faint)))),
            _ => None,
        };
        if let Some(said) = said {
            paint::line(buffer, status.x, status.y, status.width, &said, &Line::default(), false, look);
        }
        let keys: Vec<(&str, &str)> = if self.at.is_some() {
            vec![("Enter", words.kit_change()), ("↑↓", words.key_choose()), ("Tab", words.key_back_to_typing())]
        } else {
            vec![
                (crate::chosen::message_keys().0, words.new_key_begin()),
                (crate::chosen::message_keys().1, words.key_newline()),
                ("Tab", words.new_key_settings()),
                ("Esc", words.key_back()),
            ]
        };
        paint::footer(buffer, footer, look, &keys);
        match &mut self.over {
            Some(Over::Agent(_)) => {}
            Some(Over::Account(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Project(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Places(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Machine(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Folder(_, pick)) => pick.draw(ctx, frame, area),
            Some(Over::Model(menu) | Over::Effort(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Mcp(form) | Over::File(form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Files(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Stored(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Consent(confirm)) => confirm.draw(ctx, frame, area),
            None if self.at.is_none() && !self.starting => {
                let row = caret.0.saturating_sub(first_shown) as u16;
                let x = if empty { left + 2 } else { left + 2 + caret.1 as u16 };
                frame.set_cursor_position(Position::new(x, words_top + row));
            }
            None => {}
        }
    }
}

impl NewTalkPage {
    fn label(&self, ctx: &Ctx, setting: Setting) -> &'static str {
        let words = &ctx.words;
        match setting {
            Setting::Agent => words.new_agent(),
            Setting::Account => words.new_account(),
            Setting::Project => words.new_project(),
            Setting::Places => words.new_places(),
            Setting::Model => words.model_title(),
            Setting::Effort => words.model_effort(),
            Setting::Privacy => words.pick("隐私会话", "Private chat"),
            Setting::Mcp => "MCP",
            Setting::Files => words.new_files(),
        }
    }

    /// What a line says: what is chosen, and beside it what more is true
    /// of it.
    fn value(&self, ctx: &Ctx, setting: Setting) -> (String, String) {
        let words = &ctx.words;
        match setting {
            Setting::Agent => match &self.login {
                Some(login) => {
                    let about = [Self::whose(&login.facts), Self::limits(ctx, &login.facts)]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join("   ");
                    (Self::named(ctx, login), about)
                }
                None if self.agents.is_some() => (words.new_no_agent().to_string(), String::new()),
                None => (String::new(), String::new()),
            },
            Setting::Account => match Self::accounts(ctx).into_iter().nth(self.account) {
                Some((_, hub, account)) => (account.to_string(), hub.to_string()),
                None => (String::new(), String::new()),
            },
            Setting::Project => {
                let name = self
                    .town
                    .as_ref()
                    .and_then(|town| ctx.world.as_ref()?.towns.iter().find(|one| one.town == *town))
                    .map(|town| town.record.name.clone());
                (name.unwrap_or_else(|| words.no_project().to_string()), String::new())
            }
            Setting::Places => {
                let places: Vec<String> = self
                    .focus
                    .machines
                    .iter()
                    .flat_map(|machine| {
                        if machine.folders.is_empty() {
                            vec![machine.machine.to_string()]
                        } else {
                            machine.folders.iter().map(|folder| format!("{} {folder}", machine.machine)).collect()
                        }
                    })
                    .collect();
                match places.split_first() {
                    None => (words.new_places_none().to_string(), String::new()),
                    Some((first, [])) => (first.clone(), String::new()),
                    Some((first, rest)) => (first.clone(), format!("+{}", rest.len())),
                }
            }
            Setting::Model => {
                let model = self.login.as_ref().and_then(|login| self.model_of(login));
                (model.map(|model| model.display_name.clone()).unwrap_or_default(), String::new())
            }
            Setting::Effort => {
                let effort = self
                    .login
                    .as_ref()
                    .and_then(|login| self.model_of(login).map(|model| self.effort_of(login, model)));
                (effort.map(|effort| words.effort(&effort)).unwrap_or_default(), String::new())
            }
            Setting::Mcp => {
                let on =
                    self.servers.len() - self.servers.iter().filter(|one| self.mcp_off.contains(&one.name)).count();
                (words.new_mcp_on(on, self.servers.len()), String::new())
            }
            Setting::Privacy => (
                (if self.private_chat { words.pick("开启", "On") } else { words.pick("关闭", "Off") }).to_owned(),
                String::new(),
            ),
            Setting::Files => match self.files.split_first() {
                None if !self.stored.is_empty() => {
                    let n = self.stored.len() - 1;
                    (self.stored[0].name().to_owned(), if n == 0 { String::new() } else { format!("+{n}") })
                }
                None => (words.new_files_none().to_string(), String::new()),
                Some((first, rest)) => {
                    let name = first.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
                    let n = rest.len() + self.stored.len();
                    (name, if n == 0 { String::new() } else { format!("+{n}") })
                }
            },
        }
    }
}
