//! The account's MCP servers: those a command starts, by the computer that
//! keeps each, then those reached at an address. One is tried, authorized,
//! changed or removed; more are added by kind, by pasting an `mcpServers`
//! object, or brought in from where other programs on a computer keep
//! theirs.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::MachineName;
use fastctx_types::mcp::{CommandState, Listed, ListedServer, McpCall, McpReply, Tested};
use fastctx_types::mcp_bridge::{AuthState, Transport};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Who;
use super::mcp_auth::AuthPage;
use super::mcp_form::{Editing, Filling, Kept, Kind, Naming, Unpasted, pasted};
use super::mcp_import::ImportPage;
use super::mcp_machines::{Spot, spots};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Page, Sheet, field, quiet, title, wrong};
use crate::paint::{self, Row};
use crate::places::reading::ReadPage;
use crate::text;
use crate::view::{Ask, Got, View};

/// The most tools named on the sheet; the rest are counted.
const TOOLS_SHOWN: usize = 40;
/// How many of a log's last lines the sheet shows.
const LOG_SHOWN: usize = 8;
/// How wide the names of what the sheet says are set.
const NAMES: usize = 11;

pub(super) async fn ask(world: &World, who: &Who, call: McpCall) -> Result<McpReply, String> {
    world.mcp(Some(who.hub.clone()), Some(who.account.clone()), call).await.map_err(|error| error.to_string())
}

/// How many servers the account has.
pub(super) async fn count(world: &World, who: &Who) -> Result<usize, String> {
    match ask(world, who, McpCall::List).await? {
        McpReply::Listed { servers } => Ok(servers.len()),
        other => Err(format!("{other:?}")),
    }
}

enum State {
    Reading,
    /// The hub keeps no profiles.
    Older,
    Failed(String),
    Ready(Vec<Listed>),
}

/// How trying a server went.
enum Trial {
    Running,
    Done(Tested),
    Failed(String),
}

/// What is done with the server the keys are on.
#[derive(Clone, Copy)]
enum Do {
    Test,
    Authorize,
    Edit,
    Remove,
}

/// How servers are added.
#[derive(Clone, Copy)]
enum Adding {
    Filled(Kind),
    Pasted,
}

enum Over {
    Acts(Menu<Do>),
    Adding(Menu<Adding>),
    Filling(Box<Filling>),
    Pasting(Form),
    Naming(Box<Naming>),
    Remove(Confirm, String),
}

enum Came {
    Read(Result<(bool, Vec<Listed>), String>),
    Tested(String, Result<Tested, String>),
    /// Servers were kept, in order: their names, the first of them to be
    /// authorized, and why the one after them was not, where one was not.
    Kept {
        kept: Vec<String>,
        authorize: Option<String>,
        failed: Option<String>,
    },
    Removed(String, Result<(), String>),
}

/// Where a server is listed.
#[derive(Clone, PartialEq, Eq)]
enum Group {
    Machine(MachineName),
    Address,
}

/// How a server is changed, where it can be: one at an address as it is
/// kept, one a machine keeps entered anew or as the machine says it.
fn editing(listed: &Listed) -> Option<Editing> {
    match &listed.server {
        ListedServer::Remote(remote) => Some(Editing::Remote(remote.clone())),
        ListedServer::Command { machine, state: CommandState::Kept, bridge } => Some(match bridge {
            Some(said) => Editing::Bridge(machine.clone(), said.clone()),
            None => Editing::Command(machine.clone()),
        }),
        ListedServer::Command { .. } | ListedServer::Unknown => None,
    }
}

/// Whether a server is authorized with OAuth, where it is one that is.
fn authorizes(listed: &Listed) -> Option<AuthState> {
    match &listed.server {
        ListedServer::Command { bridge: Some(said), .. } if said.auth != AuthState::None => Some(said.auth),
        _ => None,
    }
}

/// The address a server is reached at, where it is one.
fn url_of(listed: &Listed) -> Option<&str> {
    match &listed.server {
        ListedServer::Remote(remote) => Some(&remote.url),
        ListedServer::Command { bridge: Some(said), .. } => Some(&said.url),
        _ => None,
    }
}

/// The machine of the server the keys are on, where a machine keeps it:
/// what is added goes there first.
fn near(under: Option<&Listed>, spots: &[Spot]) -> Option<String> {
    match &under?.server {
        ListedServer::Command { machine, .. } => {
            spots.iter().find(|spot| spot.name == *machine).map(|spot| spot.written.to_string())
        }
        _ => None,
    }
}

/// One thing said of a server, its value going on under itself where it is
/// longer than the line.
fn said_long(ctx: &Ctx, name: &str, value: &str, role: Role, width: usize) -> Vec<Row> {
    let lines = text::wrap_plain(value, ctx.look.text(role), width.saturating_sub(NAMES).max(8));
    let mut rows = Vec::new();
    for (at, line) in lines.into_iter().enumerate() {
        if at == 0 {
            rows.push(field(ctx, name, line.spans));
        } else {
            let mut spans = vec![Span::raw(" ".repeat(NAMES))];
            spans.extend(line.spans);
            rows.push(Row::new(Line::from(spans)));
        }
    }
    rows
}

pub struct McpPage {
    crumbs: Vec<String>,
    who: Who,
    state: State,
    trials: HashMap<String, Trial>,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

impl McpPage {
    pub(super) fn new(mut crumbs: Vec<String>, who: Who, name: &str) -> Self {
        crumbs.push(name.to_string());
        Self {
            crumbs,
            who,
            state: State::Reading,
            trials: HashMap::new(),
            list: List::default(),
            over: None,
            said: None,
        }
    }

    fn read(&self) -> Ask {
        let who = self.who.clone();
        Ask::new(move |world| async move {
            let view = world.profile_read(Some(who.hub.clone()), Some(who.account.clone())).await;
            let read = match view {
                Ok(view) if !view.kept => Ok((false, Vec::new())),
                Ok(_) => match ask(&world, &who, McpCall::List).await {
                    Ok(McpReply::Listed { servers }) => Ok((true, servers)),
                    Ok(other) => Err(format!("{other:?}")),
                    Err(why) => Err(why),
                },
                Err(error) => Err(error.to_string()),
            };
            Came::Read(read)
        })
    }

    fn servers(&self) -> &[Listed] {
        match &self.state {
            State::Ready(servers) => servers,
            _ => &[],
        }
    }

    fn taken(&self) -> Vec<String> {
        self.servers().iter().map(|listed| listed.name.clone()).collect()
    }

    /// The servers where they are listed, in the order they are drawn: each
    /// machine's, as the machines are ranked, then those at an address.
    fn groups(&self, spots: &[Spot]) -> Vec<(Group, Vec<&Listed>)> {
        let mut groups: Vec<(Group, Vec<&Listed>)> = Vec::new();
        let mut addresses = Vec::new();
        for listed in self.servers() {
            match &listed.server {
                ListedServer::Command { machine, .. } => {
                    let group = Group::Machine(machine.clone());
                    match groups.iter_mut().find(|(one, _)| *one == group) {
                        Some((_, servers)) => servers.push(listed),
                        None => groups.push((group, vec![listed])),
                    }
                }
                ListedServer::Remote(_) | ListedServer::Unknown => addresses.push(listed),
            }
        }
        let rank = |group: &Group| match group {
            Group::Machine(machine) => {
                (spots.iter().find(|spot| spot.name == *machine).map_or(9, Spot::rank), machine.to_string())
            }
            Group::Address => (10, String::new()),
        };
        groups.sort_by_key(|(group, _)| rank(group));
        for (_, servers) in &mut groups {
            servers.sort_by(|a, b| a.name.cmp(&b.name));
        }
        addresses.sort_by(|a, b| a.name.cmp(&b.name));
        if !addresses.is_empty() {
            groups.push((Group::Address, addresses));
        }
        groups
    }

    /// The server the keys are on.
    fn under(&self, spots: &[Spot]) -> Option<Listed> {
        self.groups(spots).into_iter().flat_map(|(_, servers)| servers).nth(self.list.selected).cloned()
    }

    fn test(&mut self, name: String) -> Act {
        self.trials.insert(name.clone(), Trial::Running);
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move {
            let tested = match ask(&world, &who, McpCall::Test { name: name.clone() }).await {
                Ok(McpReply::Tested(tested)) => Ok(tested),
                Ok(other) => Err(format!("{other:?}")),
                Err(why) => Err(why),
            };
            Came::Tested(name, tested)
        }))
    }

    /// Keeps each server in turn: one refused stops those after it.
    fn keep(&self, servers: Vec<Kept>) -> Act {
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move {
            let (mut kept, mut authorize, mut failed) = (Vec::new(), None, None);
            for one in servers {
                let call =
                    McpCall::Keep { name: one.name, server: one.server, machine: one.machine, keeping: one.keeping };
                match ask(&world, &who, call).await {
                    Ok(McpReply::Kept { name, authorize: asks, .. }) => {
                        if asks && authorize.is_none() {
                            authorize = Some(name.clone());
                        }
                        kept.push(name);
                    }
                    Ok(other) => {
                        failed = Some(format!("{other:?}"));
                        break;
                    }
                    Err(why) => {
                        failed = Some(why);
                        break;
                    }
                }
            }
            Came::Kept { kept, authorize, failed }
        }))
    }

    fn act(&mut self, ctx: &Ctx, what: Do, listed: Listed, spots: &[Spot]) -> Act {
        let words = &ctx.words;
        match what {
            Do::Test => self.test(listed.name),
            Do::Authorize => {
                let page = AuthPage::new(self.crumbs.clone(), self.who.clone(), listed.name);
                Act::Push(Page::View(Box::new(page)))
            }
            Do::Edit => {
                if let Some(editing) = editing(&listed) {
                    let filling = Filling::edit(ctx, &listed.name, editing, spots);
                    self.over = Some(Over::Filling(Box::new(filling)));
                }
                Act::Stay
            }
            Do::Remove => {
                let what = match &listed.server {
                    ListedServer::Command { machine, .. } => {
                        let spot = spots.iter().find(|spot| spot.name == *machine);
                        words.mcp_remove_command(
                            &spot.map_or_else(|| machine.to_string(), |spot| spot.written.to_string()),
                        )
                    }
                    _ => words.mcp_remove_remote().to_string(),
                };
                let confirm = Confirm::new(words.mcp_remove_title(&listed.name), what, words.mcp_remove()).grave();
                self.over = Some(Over::Remove(confirm, listed.name));
                Act::Stay
            }
        }
    }

    /// What can be done with `listed`, each by its key.
    fn acts(ctx: &Ctx, listed: &Listed) -> Menu<Do> {
        let words = &ctx.words;
        let mut items = vec![Item::new(words.mcp_test(), Do::Test).key('t')];
        if let Some(auth) = authorizes(listed) {
            items.push(Item::new(words.mcp_authorize(auth == AuthState::Authorized), Do::Authorize).key('o'));
        }
        if let Some(editing) = editing(listed) {
            let refill = matches!(editing, Editing::Command(_));
            items.push(Item::new(words.mcp_edit(refill), Do::Edit).key('e'));
        }
        items.push(Item::new(words.mcp_remove(), Do::Remove).key('d').grave());
        Menu::new(listed.name.clone(), items)
    }

    fn adding(ctx: &Ctx) -> Menu<Adding> {
        let words = &ctx.words;
        Menu::new(
            words.mcp_add_title(),
            vec![
                Item::new(words.mcp_kind_command(), Adding::Filled(Kind::Command)).about(words.mcp_add_command_about()),
                Item::new(words.mcp_kind_remote(), Adding::Filled(Kind::Remote)).about(words.mcp_add_remote_about()),
                Item::new(words.mcp_kind_bridge(), Adding::Filled(Kind::Bridge)).about(words.mcp_add_bridge_about()),
                Item::new(words.mcp_paste(), Adding::Pasted).about(words.mcp_paste_about()),
            ],
        )
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent, spots: &[Spot]) -> Act {
        let words = &ctx.words;
        let taken = self.taken();
        let under = self.under(spots);
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Acts(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(what) => {
                    self.over = None;
                    if let Some(listed) = under {
                        return self.act(ctx, what, listed, spots);
                    }
                }
            },
            Over::Adding(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(Adding::Filled(kind)) => {
                    let near = near(under.as_ref(), spots);
                    self.over = Some(Over::Filling(Box::new(Filling::new(ctx, kind, spots, near.as_deref()))));
                }
                Chose::Took(Adding::Pasted) => {
                    let field = Field::lines("json", "JSON", "").hint(words.mcp_json_hint()).needed();
                    self.over = Some(Over::Pasting(Form::new(words.mcp_paste(), words.kit_confirm(), vec![field])));
                }
            },
            Over::Filling(filling) => match filling.form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    if let Some(kept) = filling.gathered(ctx, &taken) {
                        filling.form.working(ctx);
                        return self.keep(vec![kept]);
                    }
                }
            },
            Over::Pasting(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => match pasted(&form.raw("json")) {
                    Ok(servers) => {
                        let near = near(under.as_ref(), spots);
                        let naming = Naming::new(ctx, servers, spots, &taken, near.as_deref());
                        self.over = Some(Over::Naming(Box::new(naming)));
                    }
                    Err(Unpasted::Json(detail)) => {
                        form.failed(format!("{}{}{detail}", words.mcp_not_json(), words.colon()));
                    }
                    Err(Unpasted::Shape) => form.failed(words.mcp_shape()),
                    Err(Unpasted::Empty) => form.failed(words.mcp_no_servers()),
                },
            },
            Over::Naming(naming) => match naming.form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    if let Some(kept) = naming.gathered(ctx, &taken) {
                        naming.form.working(ctx);
                        return self.keep(kept);
                    }
                }
            },
            Over::Remove(confirm, name) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let (who, name) = (self.who.clone(), name.clone());
                    return Act::Ask(Ask::new(move |world| async move {
                        let removed = match ask(&world, &who, McpCall::Remove { name: name.clone() }).await {
                            Ok(McpReply::Removed { .. }) => Ok(()),
                            Ok(other) => Err(format!("{other:?}")),
                            Err(why) => Err(why),
                        };
                        Came::Removed(name, removed)
                    }));
                }
            },
        }
        Act::Stay
    }

    /// What trying a server shows beside its name: being tried, its tools
    /// counted, or that it did not start; else what its machine says of it.
    fn tag(&self, ctx: &Ctx, listed: &Listed) -> Option<(String, Role)> {
        let words = &ctx.words;
        match self.trials.get(&listed.name) {
            Some(Trial::Running) => return Some((words.mcp_testing().into(), Role::Faint)),
            Some(Trial::Done(tested)) if tested.problem.is_none() => {
                let said = if tested.tools.is_empty() {
                    words.mcp_no_tools().into()
                } else {
                    words.mcp_tools(tested.tools.len())
                };
                return Some((said, Role::Muted));
            }
            Some(Trial::Done(_) | Trial::Failed(_)) => return Some((words.mcp_did_not_start().into(), Role::Wrong)),
            None => {}
        }
        match &listed.server {
            ListedServer::Command { state, bridge, .. } => match state {
                CommandState::Missing => Some((words.mcp_missing().into(), Role::Caution)),
                CommandState::Older => Some((words.mcp_older().into(), Role::Caution)),
                CommandState::Failed { .. } => Some((words.mcp_failed().into(), Role::Caution)),
                CommandState::Offline => None,
                CommandState::Kept => match bridge.as_ref().map(|said| said.auth) {
                    Some(AuthState::Needed) => Some((words.mcp_needs_auth().into(), Role::Caution)),
                    Some(AuthState::Authorizing) => Some((words.mcp_authorizing().into(), Role::Faint)),
                    Some(AuthState::Authorized) => Some((words.mcp_authorized().into(), Role::Faint)),
                    Some(AuthState::None) | None => None,
                },
            },
            ListedServer::Unknown => Some((words.mcp_unknown().into(), Role::Faint)),
            ListedServer::Remote(_) => None,
        }
    }

    fn row(&self, ctx: &Ctx, listed: &Listed, away: bool) -> Row {
        let look = &ctx.look;
        let quiet_name = away || matches!(listed.server, ListedServer::Unknown);
        let mut left =
            vec![Span::styled(listed.name.clone(), look.text(if quiet_name { Role::Faint } else { Role::Text }))];
        if let Some(url) = url_of(listed) {
            left.push(Span::styled(format!("   {url}"), look.text(Role::Faint)));
        }
        let right = self
            .tag(ctx, listed)
            .map_or_else(Line::default, |(said, role)| Line::from(Span::styled(said, look.text(role))));
        Row::new(Line::from(left)).right(right)
    }

    /// What trying `name` found, as rows `width` wide: its tools, or why it
    /// did not start and the end of what it wrote.
    fn tried(&self, ctx: &Ctx, name: &str, width: usize, whole: bool) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let wrapped = |said: &str, role: Role| -> Vec<Row> {
            text::wrap_plain(said, look.text(role), width).into_iter().map(Row::new).collect()
        };
        match self.trials.get(name) {
            Some(Trial::Running) => wrapped(words.mcp_testing(), Role::Faint),
            Some(Trial::Done(tested)) => match &tested.problem {
                None => {
                    let shown = tested.tools.iter().take(TOOLS_SHOWN).cloned().collect::<Vec<_>>().join("  ");
                    let mut rows = wrapped(&shown, Role::Muted);
                    if tested.tools.len() > TOOLS_SHOWN {
                        rows.extend(wrapped(&words.mcp_more_tools(tested.tools.len() - TOOLS_SHOWN), Role::Faint));
                    }
                    rows
                }
                Some(problem) => {
                    let problem = if whole { problem.clone() } else { text::first_line(problem) };
                    let mut rows = wrapped(&problem, Role::Wrong);
                    if let (true, Some(log)) = (whole, &tested.log) {
                        rows.push(Row::blank());
                        let lines: Vec<&str> = log.lines().collect();
                        for line in &lines[lines.len().saturating_sub(LOG_SHOWN)..] {
                            rows.extend(wrapped(line, Role::Faint));
                        }
                    }
                    rows
                }
            },
            Some(Trial::Failed(why)) => wrapped(&if whole { why.clone() } else { text::first_line(why) }, Role::Wrong),
            None => Vec::new(),
        }
    }

    /// What is said of `listed` on the sheet beside the list.
    fn about(&self, ctx: &Ctx, listed: &Listed, spots: &[Spot], width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let wrapped = |said: &str, role: Role| -> Vec<Row> {
            text::wrap_plain(said, look.text(role), width).into_iter().map(Row::new).collect()
        };
        let machine_said = |machine: &MachineName| {
            let spot = spots.iter().find(|spot| spot.name == *machine);
            spot.map_or_else(|| machine.to_string(), |spot| spot.shown(words.mcp_here(), words.mcp_away()))
        };
        let mut rows = vec![Row::new(Line::from(title(ctx, listed.name.clone()))), Row::blank()];
        let mut hint = None;
        match &listed.server {
            ListedServer::Remote(remote) => {
                rows.push(field(ctx, words.mcp_kind(), plain(words.mcp_kind_remote().into())));
                rows.extend(said_long(ctx, words.mcp_address(), &remote.url, Role::Text, width));
                let transport = if remote.sse { words.mcp_sse() } else { "Streamable HTTP" };
                rows.push(field(ctx, words.mcp_transport(), plain(transport.into())));
                if !remote.headers.is_empty() {
                    let names = remote.headers.keys().cloned().collect::<Vec<_>>().join(", ");
                    rows.extend(said_long(ctx, words.mcp_headers(), &names, Role::Text, width));
                }
                hint = Some(words.mcp_remote_reaches());
            }
            ListedServer::Command { machine, state, bridge } => {
                let spot = spots.iter().find(|spot| spot.name == *machine);
                let kind = if bridge.is_some() { words.mcp_kind_bridge() } else { words.mcp_kind_command() };
                rows.push(field(ctx, words.mcp_kind(), plain(kind.into())));
                rows.push(field(ctx, words.mcp_on(), plain(machine_said(machine))));
                let stands = match state {
                    CommandState::Kept => None,
                    CommandState::Offline => Some((words.mcp_away().to_string(), Role::Faint)),
                    CommandState::Missing => Some((words.mcp_missing().to_string(), Role::Caution)),
                    CommandState::Older => Some((words.mcp_older().to_string(), Role::Caution)),
                    CommandState::Failed { problem } => {
                        Some((format!("{}{}{problem}", words.mcp_failed(), words.colon()), Role::Caution))
                    }
                };
                if let Some((stands, role)) = stands {
                    rows.extend(said_long(ctx, words.mcp_stands(), &stands, role, width));
                }
                match bridge {
                    Some(said) => {
                        rows.extend(said_long(ctx, words.mcp_address(), &said.url, Role::Text, width));
                        let transport = match said.transport {
                            Transport::Http => "Streamable HTTP",
                            Transport::Sse => words.mcp_sse(),
                            Transport::WebSocket => "WebSocket",
                        };
                        rows.push(field(ctx, words.mcp_transport(), plain(transport.into())));
                        if !said.headers.is_empty() {
                            rows.extend(said_long(
                                ctx,
                                words.mcp_headers(),
                                &said.headers.join(", "),
                                Role::Text,
                                width,
                            ));
                        }
                        if said.helper {
                            rows.push(field(ctx, words.mcp_helper(), plain(words.mcp_set().into())));
                        }
                        if let Some(oauth) = &said.oauth {
                            if let Some(id) = &oauth.client_id {
                                rows.extend(said_long(ctx, words.mcp_client_id(), id, Role::Text, width));
                            }
                            if oauth.secret {
                                rows.push(field(ctx, words.mcp_client_secret(), plain(words.mcp_set().into())));
                            }
                            if let Some(scope) = &oauth.scope {
                                rows.extend(said_long(ctx, words.mcp_scope(), scope, Role::Text, width));
                            }
                            if let Some(port) = oauth.callback_port {
                                rows.push(field(ctx, words.mcp_port(), plain(port.to_string())));
                            }
                        }
                        let auth = match said.auth {
                            AuthState::None => None,
                            AuthState::Needed => Some((words.mcp_needs_auth(), Role::Caution)),
                            AuthState::Authorizing => Some((words.mcp_authorizing(), Role::Text)),
                            AuthState::Authorized => Some((words.mcp_authorized(), Role::Text)),
                        };
                        if let Some((auth, role)) = auth {
                            rows.push(field(ctx, words.mcp_auth(), vec![Span::styled(auth, look.text(role))]));
                        }
                        hint = Some(words.mcp_bridged());
                    }
                    None if spot.is_some_and(|spot| spot.windows) => hint = Some(words.mcp_session_zero()),
                    None => {}
                }
            }
            ListedServer::Unknown => rows.extend(wrapped(words.mcp_unknown(), Role::Faint)),
        }
        if let Some(hint) = hint {
            rows.push(Row::blank());
            rows.extend(wrapped(hint, Role::Faint));
        }
        let tried = self.tried(ctx, &listed.name, width, true);
        if !tried.is_empty() {
            rows.push(Row::blank());
            rows.push(Row::new(quiet(ctx, words.mcp_tried())));
            rows.extend(tried);
        }
        rows
    }
}

impl View for McpPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn unsaved(&self) -> bool {
        match &self.over {
            Some(Over::Filling(filling)) => filling.form.changed(),
            Some(Over::Pasting(form)) => form.changed(),
            Some(Over::Naming(_)) => true,
            _ => false,
        }
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Filling(filling)) => filling.form.paste(&pasted),
            Some(Over::Pasting(form)) => form.paste(&pasted),
            Some(Over::Naming(naming)) => naming.form.paste(&pasted),
            Some(Over::Remove(confirm, _)) => confirm.paste(&pasted),
            Some(Over::Acts(_) | Over::Adding(_)) | None => {}
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Read(Ok((true, servers))) => self.state = State::Ready(servers),
            Came::Read(Ok((false, _))) => self.state = State::Older,
            // A list read before stays when reading it again failed.
            Came::Read(Err(why)) => match self.state {
                State::Ready(_) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
                _ => self.state = State::Failed(why),
            },
            Came::Tested(name, tested) => {
                let trial = match tested {
                    Ok(tested) => Trial::Done(tested),
                    Err(why) => Trial::Failed(why),
                };
                self.trials.insert(name, trial);
            }
            Came::Kept { kept, authorize, failed } => {
                for name in &kept {
                    self.trials.remove(name);
                }
                match failed {
                    None => {
                        self.over = None;
                        let said = match kept.as_slice() {
                            [one] => words.mcp_kept(one),
                            many => words.mcp_kept_many(many.len()),
                        };
                        self.said = Some((said, false));
                    }
                    Some(why) => {
                        let why = format!(
                            "{}{}{}",
                            words.mcp_add_failed(),
                            words.colon(),
                            crate::problem::said(&ctx.words, &why)
                        );
                        let spots = spots(ctx, &self.who);
                        let mut taken = self.taken();
                        taken.extend(kept.iter().cloned());
                        match &mut self.over {
                            // Those kept before the refusal stay kept; the
                            // rest stay to be added.
                            Some(Over::Naming(naming)) if !kept.is_empty() => {
                                let machine = naming.machine();
                                let mut again =
                                    Naming::new(ctx, naming.left(kept.len()), &spots, &taken, machine.as_deref());
                                again.form.failed(why);
                                self.over = Some(Over::Naming(Box::new(again)));
                            }
                            Some(Over::Naming(naming)) => naming.form.failed(why),
                            Some(Over::Filling(filling)) => filling.form.failed(why),
                            _ => self.said = Some((why, true)),
                        }
                    }
                }
                let mut acts = vec![Act::Ask(self.read())];
                if let Some(name) = authorize {
                    let page = AuthPage::new(self.crumbs.clone(), self.who.clone(), name);
                    acts.push(Act::Push(Page::View(Box::new(page))));
                }
                return Act::All(acts);
            }
            Came::Removed(name, Ok(())) => {
                self.over = None;
                self.trials.remove(&name);
                self.said = Some((words.mcp_removed(&name), false));
                return Act::Ask(self.read());
            }
            Came::Removed(_, Err(why)) => {
                if let Some(Over::Remove(confirm, _)) = &mut self.over {
                    confirm.failed(crate::problem::said(&ctx.words, &why));
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        let spots = spots(ctx, &self.who);
        if self.over.is_some() {
            return self.key_over(ctx, &key, &spots);
        }
        if self.list.key(&key, self.servers().len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        let ready = matches!(self.state, State::Ready(_));
        let under = self.under(&spots);
        match (key.code, under) {
            (KeyCode::Esc | KeyCode::Backspace, _) => return Act::Back,
            (KeyCode::Enter, Some(listed)) => self.over = Some(Over::Acts(Self::acts(ctx, &listed))),
            (KeyCode::Char('t'), Some(listed)) => return self.act(ctx, Do::Test, listed, &spots),
            (KeyCode::Char('o'), Some(listed)) if authorizes(&listed).is_some() => {
                return self.act(ctx, Do::Authorize, listed, &spots);
            }
            (KeyCode::Char('e'), Some(listed)) if editing(&listed).is_some() => {
                return self.act(ctx, Do::Edit, listed, &spots);
            }
            (KeyCode::Char('d'), Some(listed)) => return self.act(ctx, Do::Remove, listed, &spots),
            (KeyCode::Char('l'), Some(listed)) => {
                if let Some(Trial::Done(Tested { log: Some(log), .. })) = self.trials.get(&listed.name) {
                    let mut crumbs = self.crumbs.clone();
                    crumbs.extend([listed.name.clone(), words.mcp_log().to_string()]);
                    return Act::Push(Page::View(Box::new(ReadPage::new(crumbs, "log.txt", log))));
                }
            }
            (KeyCode::Char('a'), _) if ready => self.over = Some(Over::Adding(Self::adding(ctx))),
            (KeyCode::Char('i'), _) if ready => {
                let page =
                    ImportPage::new(self.crumbs.clone(), self.who.clone(), spots, self.taken(), words.mcp_import());
                return Act::Push(Page::View(Box::new(page)));
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let faint = look.text(Role::Faint);
        // A form takes the page.
        match &mut self.over {
            Some(Over::Filling(filling)) => return filling.form.draw_page(ctx, frame, area, &self.crumbs, None),
            Some(Over::Pasting(form)) => return form.draw_page(ctx, frame, area, &self.crumbs, None),
            Some(Over::Naming(naming)) => return naming.form.draw_page(ctx, frame, area, &self.crumbs, None),
            _ => {}
        }
        let spots = spots(ctx, &self.who);
        let sheet = crate::pages::sheet_width(area);
        let width = crate::pages::width_beside(area);
        let mut rows = Vec::new();
        match &self.state {
            State::Reading => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            State::Older => {
                rows.push(Row::new(Line::from(Span::styled(words.settings_older_hub(), look.text(Role::Caution)))));
            }
            State::Failed(why) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            State::Ready(servers) if servers.is_empty() => rows.push(Row::new(quiet(ctx, words.mcp_none()))),
            State::Ready(_) => {}
        }
        let mut item = 0;
        for (group, servers) in self.groups(&spots) {
            let spot = match &group {
                Group::Machine(machine) => spots.iter().find(|spot| spot.name == *machine),
                Group::Address => None,
            };
            let away = matches!(group, Group::Machine(_)) && !spot.is_some_and(Spot::usable);
            let (name, beside) = match &group {
                Group::Machine(machine) => {
                    let beside = if spot.is_some_and(|spot| spot.here) {
                        words.mcp_here()
                    } else if away {
                        words.mcp_away()
                    } else {
                        ""
                    };
                    (spot.map_or_else(|| machine.to_string(), |spot| spot.written.to_string()), beside)
                }
                Group::Address => (words.mcp_remote().to_string(), ""),
            };
            paint::open_section(&mut rows, paint::section(&name, look).right(Line::from(Span::styled(beside, faint))));
            for listed in servers {
                rows.push(self.row(ctx, listed, away).item(item));
                // With no sheet beside the list, what trying it found goes
                // under its row.
                if sheet.is_none() {
                    let tried = self.tried(ctx, &listed.name, width.saturating_sub(2), false);
                    rows.extend(tried.into_iter().map(|row| {
                        let mut left = row.left;
                        left.spans.insert(0, Span::raw("  "));
                        Row::new(left)
                    }));
                }
                item += 1;
            }
        }
        self.list.clamp(item);
        let under = self.under(&spots);
        let beside = match (&under, sheet) {
            (Some(listed), Some(width)) => self.about(ctx, listed, &spots, width),
            _ => Vec::new(),
        };
        let ready = matches!(self.state, State::Ready(_));
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if under.is_some() {
            keys.push(("Enter", words.mcp_acts()));
            keys.push(("t", words.mcp_test()));
        }
        if ready {
            keys.push(("a", words.mcp_add()));
            keys.push(("i", words.mcp_import()));
        }
        let logged = under.as_ref().and_then(|listed| self.trials.get(&listed.name));
        if matches!(logged, Some(Trial::Done(Tested { log: Some(_), .. }))) {
            keys.push(("l", words.mcp_log()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right =
            Line::from(Span::styled(format!("{}  ·  {}", self.who.account, self.who.hub), look.text(Role::Muted)));
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        match &mut self.over {
            Some(Over::Acts(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Adding(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Remove(confirm, _)) => confirm.draw(ctx, frame, area),
            _ => {}
        }
    }
}
