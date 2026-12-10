//! The forms an account's MCP server is added or changed with, one for each
//! kind: a command a computer starts, an address the machines reach
//! themselves, an address one of the account's own computers reaches for
//! them; what is pasted as an `mcpServers` object, named before it is kept;
//! and the server each makes.

use std::collections::BTreeMap;

use fastctx_types::MachineName;
use fastctx_types::access::Written;
use fastctx_types::mcp_bridge::{BridgeMcp, BridgeSaid, OAuth, Transport};
use fastctx_types::profile::{CommandMcp, RESERVED, RemoteMcp, Server, free_name, name_of, parse_servers};
use serde_json::Value;

use super::mcp_machines::Spot;
use crate::app::Ctx;
use crate::kit::fields::{Field, Form};

/// The kind of server added by filling a form in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Command,
    Remote,
    Bridge,
}

/// A server being changed, as its list says it.
#[derive(Clone)]
pub(super) enum Editing {
    Remote(RemoteMcp),
    /// A command its machine keeps to itself: entered anew.
    Command(MachineName),
    /// Reached through its machine, which says all of it but its secrets.
    Bridge(MachineName, BridgeSaid),
}

/// A server to keep, as the World is asked to keep it.
pub(super) struct Kept {
    pub name: String,
    pub server: Server,
    pub machine: Option<Written>,
    /// An edit of one its machine reaches, whose secrets left empty stay.
    pub keeping: bool,
}

enum What {
    New(Kind),
    Edit(Editing),
}

/// A form for one server.
pub(super) struct Filling {
    pub form: Form,
    what: What,
    /// Whether the form chooses a machine: where none answers, it says so
    /// in that one's place.
    chooses: bool,
}

/// What a pasted text is not.
pub(super) enum Unpasted {
    Json(String),
    Shape,
    Empty,
}

/// The servers pasted, each named before they are kept.
pub(super) struct Naming {
    pub form: Form,
    servers: Vec<(String, Server)>,
    chooses: bool,
}

/// Why `name` cannot name a new server among `taken`, or none.
pub(super) fn name_problem(ctx: &Ctx, name: &str, taken: &[String]) -> Option<&'static str> {
    let words = &ctx.words;
    if name.eq_ignore_ascii_case(RESERVED) {
        return Some(words.mcp_reserved());
    }
    if name_of(name).is_err() {
        return Some(words.mcp_name_rule());
    }
    taken.iter().any(|one| one == name).then(|| words.mcp_taken())
}

/// The kind of a server, in a word.
pub(super) fn kind_word(ctx: &Ctx, server: &Server) -> &'static str {
    let words = &ctx.words;
    match server {
        Server::Command(_) => words.mcp_kind_command(),
        Server::Remote(_) => words.mcp_kind_remote(),
        Server::Bridge(_) => words.mcp_kind_bridge(),
    }
}

/// A server on one line: its command and arguments, or its address.
fn line_of(server: &Server) -> String {
    match server {
        Server::Command(command) => std::iter::once(&command.command)
            .chain(&command.args)
            .map(|word| quoted(word))
            .collect::<Vec<_>>()
            .join(" "),
        Server::Remote(remote) => remote.url.clone(),
        Server::Bridge(bridge) => bridge.url.clone(),
    }
}

/// A word as a shell reads it back: quoted where it holds a space or a
/// quote.
fn quoted(word: &str) -> String {
    if !word.is_empty() && !word.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '\\') {
        return word.to_string();
    }
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A command line split into its words as a shell splits one: on spaces,
/// keeping what is quoted together. A backslash is a character of its own
/// but before a quote or a backslash within double quotes, so a Windows
/// path needs no doubling.
pub(super) fn split_args(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut begun = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(open) if c == open => quote = None,
            Some('"') if c == '\\' && matches!(chars.peek(), Some('"' | '\\')) => {
                word.extend(chars.next());
            }
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                begun = true;
            }
            None if c.is_whitespace() => {
                if begun {
                    words.push(std::mem::take(&mut word));
                }
                begun = false;
            }
            None => {
                word.push(c);
                begun = true;
            }
        }
    }
    if begun {
        words.push(word);
    }
    words
}

/// `KEY=value` or `Name: value` lines as a table; or the first line that is
/// neither.
fn pairs(text: &str, separator: char) -> Result<BTreeMap<String, String>, String> {
    let mut table = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        match line.split_once(separator) {
            Some((key, value)) if !key.trim().is_empty() => {
                table.insert(key.trim().to_string(), value.trim().to_string());
            }
            _ => return Err(line.to_string()),
        }
    }
    Ok(table)
}

fn lines_of(table: &BTreeMap<String, String>, separator: &str) -> String {
    table.iter().map(|(key, value)| format!("{key}{separator}{value}")).collect::<Vec<_>>().join("\n")
}

/// The machines a server may be kept on, as a choice of one: those that
/// answer now where commands may run for the account; its own computers
/// alone, `own`, for one reached through a machine.
fn machines(ctx: &Ctx, spots: &[Spot], own: bool) -> Vec<(String, String)> {
    let words = &ctx.words;
    spots
        .iter()
        .filter(|spot| spot.usable() && spot.hands && (!own || spot.own))
        .map(|spot| (spot.shown(words.mcp_here(), words.mcp_away()), spot.written.to_string()))
        .collect()
}

/// Where a server is kept, chosen: `near` first where it is among them.
fn on_field(ctx: &Ctx, options: Vec<(String, String)>, near: Option<&str>, own: bool) -> Field {
    let words = &ctx.words;
    if options.is_empty() {
        let none = if own { words.mcp_no_own_machine() } else { words.mcp_no_machine() };
        return Field::said("on", words.mcp_on(), none);
    }
    let chosen = near
        .filter(|near| options.iter().any(|(_, value)| value == near))
        .map_or_else(|| options[0].1.clone(), str::to_string);
    let tip = if own { words.mcp_bridge_tip() } else { words.mcp_on_tip() };
    Field::choice("on", words.mcp_on(), options, &chosen).hint(tip)
}

/// What only a server reached through a machine has: filled in from what
/// the machine says of it when it is changed, where a secret it keeps
/// says so and stays when left empty.
fn bridge_fields(ctx: &Ctx, said: Option<&BridgeSaid>) -> Vec<Field> {
    let words = &ctx.words;
    let oauth = said.and_then(|said| said.oauth.as_ref());
    let kept = |set: bool, hint: &'static str| if set { words.mcp_kept_secret() } else { hint };
    let headers: String = said
        .map(|said| said.headers.iter().map(|name| format!("{name}: ")).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    let headers_hint = if said.is_some_and(|said| !said.headers.is_empty()) {
        words.mcp_headers_kept()
    } else {
        words.mcp_headers_hint()
    };
    let port = oauth.and_then(|oauth| oauth.callback_port).map(|port| port.to_string()).unwrap_or_default();
    vec![
        Field::text("url", words.mcp_address(), said.map_or("", |said| said.url.as_str()))
            .hint(words.mcp_url_rule(true))
            .needed(),
        Field::lines("headers", words.mcp_headers(), &headers).hint(headers_hint),
        Field::toggle("sse", words.mcp_sse(), said.is_some_and(|said| said.transport == Transport::Sse)),
        Field::text("helper", words.mcp_helper(), "")
            .hint(kept(said.is_some_and(|said| said.helper), words.mcp_helper_hint())),
        Field::text(
            "client_id",
            words.mcp_client_id(),
            oauth.and_then(|oauth| oauth.client_id.as_deref()).unwrap_or(""),
        )
        .hint(words.mcp_optional()),
        Field::secret("client_secret", words.mcp_client_secret())
            .hint(kept(oauth.is_some_and(|oauth| oauth.secret), words.mcp_optional())),
        Field::text("scope", words.mcp_scope(), oauth.and_then(|oauth| oauth.scope.as_deref()).unwrap_or(""))
            .hint(words.mcp_optional()),
        Field::text("port", words.mcp_port(), &port).hint(words.mcp_optional()),
    ]
}

fn command_fields(ctx: &Ctx) -> Vec<Field> {
    let words = &ctx.words;
    vec![
        Field::text("command", words.mcp_command(), "").hint(words.mcp_command_hint()).needed(),
        Field::lines("env", words.mcp_env(), "").hint(words.mcp_env_hint()),
        Field::text("cwd", words.mcp_cwd(), "").hint(words.mcp_cwd_hint()),
    ]
}

fn remote_fields(ctx: &Ctx, remote: Option<&RemoteMcp>) -> Vec<Field> {
    let words = &ctx.words;
    let headers = remote.map(|remote| lines_of(&remote.headers, ": ")).unwrap_or_default();
    vec![
        Field::text("url", words.mcp_address(), remote.map_or("", |remote| remote.url.as_str()))
            .hint(words.mcp_url_rule(false))
            .needed(),
        Field::lines("headers", words.mcp_headers(), &headers).hint(words.mcp_headers_hint()),
        Field::toggle("sse", words.mcp_sse(), remote.is_some_and(|remote| remote.sse)),
        Field::said("tip", "", words.mcp_remote_reaches()),
    ]
}

impl Filling {
    /// A form for a new server of `kind`, kept on `near` first where it is
    /// one a machine keeps.
    pub fn new(ctx: &Ctx, kind: Kind, spots: &[Spot], near: Option<&str>) -> Self {
        let words = &ctx.words;
        let mut fields = vec![Field::text("name", words.mcp_name(), "").hint(words.mcp_name_rule()).needed()];
        let (title, chooses) = match kind {
            Kind::Command => {
                let options = machines(ctx, spots, false);
                let chooses = !options.is_empty();
                fields.push(on_field(ctx, options, near, false));
                fields.extend(command_fields(ctx));
                (words.mcp_kind_command(), chooses)
            }
            Kind::Remote => {
                fields.extend(remote_fields(ctx, None));
                (words.mcp_kind_remote(), false)
            }
            Kind::Bridge => {
                let options = machines(ctx, spots, true);
                let chooses = !options.is_empty();
                fields.push(on_field(ctx, options, near, true));
                fields.extend(bridge_fields(ctx, None));
                (words.mcp_kind_bridge(), chooses)
            }
        };
        let title = format!("{} · {title}", words.mcp_add_title());
        Self { form: Form::new(title, words.mcp_add_go(1), fields), what: What::New(kind), chooses }
    }

    /// A form for the server `name`, as `editing` says it: its name and
    /// where it is kept stay.
    pub fn edit(ctx: &Ctx, name: &str, editing: Editing, spots: &[Spot]) -> Self {
        let words = &ctx.words;
        let mut fields = vec![Field::said("name", words.mcp_name(), name)];
        let kept_on = |machine: &MachineName| {
            let spot = spots.iter().find(|spot| spot.name == *machine);
            let shown = spot.map_or_else(|| machine.to_string(), |spot| spot.shown(words.mcp_here(), words.mcp_away()));
            Field::said("machine", words.mcp_on(), shown)
        };
        let title = match &editing {
            Editing::Remote(remote) => {
                fields.extend(remote_fields(ctx, Some(remote)));
                words.mcp_edit_title(name)
            }
            Editing::Command(machine) => {
                fields.push(kept_on(machine));
                fields.extend(command_fields(ctx));
                format!("{} · {name}", words.mcp_edit(true))
            }
            Editing::Bridge(machine, said) => {
                fields.push(kept_on(machine));
                fields.extend(bridge_fields(ctx, Some(said)));
                words.mcp_edit_title(name)
            }
        };
        Self { form: Form::new(title, words.mcp_save(), fields), what: What::Edit(editing), chooses: false }
    }

    /// The server the answers make; or none, the form saying why.
    pub fn gathered(&mut self, ctx: &Ctx, taken: &[String]) -> Option<Kept> {
        let words = &ctx.words;
        let form = &mut self.form;
        let name = form.text("name");
        let (kind, machine, keeping) = match &self.what {
            What::Edit(Editing::Remote(_)) => (Kind::Remote, None, false),
            What::Edit(Editing::Command(machine)) => (Kind::Command, Some(Written::from(machine)), false),
            What::Edit(Editing::Bridge(machine, _)) => (Kind::Bridge, Some(Written::from(machine)), true),
            What::New(kind) => {
                if let Some(why) = name_problem(ctx, &name, taken) {
                    form.wrong("name", why);
                    return None;
                }
                let machine = match kind {
                    Kind::Remote => None,
                    _ if !self.chooses => {
                        let none =
                            if *kind == Kind::Bridge { words.mcp_no_own_machine() } else { words.mcp_no_machine() };
                        form.failed(none);
                        return None;
                    }
                    _ => match Written::parse(&form.text("on")) {
                        Ok(machine) => Some(machine),
                        Err(error) => {
                            form.wrong("on", error.to_string());
                            return None;
                        }
                    },
                };
                (*kind, machine, false)
            }
        };
        let server = match kind {
            Kind::Command => {
                let words_of = split_args(&form.text("command"));
                let Some((command, args)) = words_of.split_first() else {
                    form.wrong("command", words.kit_required(words.mcp_command()));
                    return None;
                };
                let env = match pairs(&form.text("env"), '=') {
                    Ok(env) => env,
                    Err(line) => {
                        form.wrong("env", words.mcp_pair_wrong(&line, "KEY=value"));
                        return None;
                    }
                };
                let cwd = Some(form.text("cwd")).filter(|cwd| !cwd.is_empty());
                Server::Command(CommandMcp { command: command.clone(), args: args.to_vec(), env, cwd })
            }
            Kind::Remote | Kind::Bridge => {
                let url = form.text("url");
                let plain = !url.is_empty() && !url.contains(char::is_whitespace);
                let websocket = url.starts_with("ws://") || url.starts_with("wss://");
                let web = url.starts_with("http://") || url.starts_with("https://");
                if !plain || !(web || (kind == Kind::Bridge && websocket)) {
                    form.wrong("url", words.mcp_url_rule(kind == Kind::Bridge));
                    return None;
                }
                let headers = match pairs(&form.text("headers"), ':') {
                    Ok(headers) => headers,
                    Err(line) => {
                        form.wrong("headers", words.mcp_pair_wrong(&line, "Name: value"));
                        return None;
                    }
                };
                let sse = form.on("sse");
                if kind == Kind::Remote {
                    Server::Remote(RemoteMcp { url, sse, headers })
                } else {
                    let port = form.text("port");
                    let callback_port = match port.parse::<u16>() {
                        _ if port.is_empty() => None,
                        Ok(port) if port > 0 => Some(port),
                        _ => {
                            form.wrong("port", words.mcp_port_rule());
                            return None;
                        }
                    };
                    let given = |id: &str| Some(form.text(id)).filter(|value| !value.is_empty());
                    let oauth = OAuth {
                        client_id: given("client_id"),
                        client_secret: given("client_secret"),
                        scope: given("scope"),
                        callback_port,
                    };
                    let transport = if websocket {
                        Transport::WebSocket
                    } else if sse {
                        Transport::Sse
                    } else {
                        Transport::Http
                    };
                    let oauth = (oauth != OAuth::default()).then_some(oauth);
                    Server::Bridge(BridgeMcp { url, transport, headers, headers_helper: given("helper"), oauth })
                }
            }
        };
        Some(Kept { name, server, machine, keeping })
    }
}

/// The servers a pasted text names, by the names they came with; one it
/// does not say how to reach is left out.
pub(super) fn pasted(text: &str) -> Result<Vec<(String, Server)>, Unpasted> {
    let value: Value = serde_json::from_str(text).map_err(|error| Unpasted::Json(error.to_string()))?;
    let Value::Object(document) = &value else { return Err(Unpasted::Shape) };
    let held = document.get("mcpServers").or_else(|| document.get("servers")).unwrap_or(&value);
    let Value::Object(held) = held else { return Err(Unpasted::Shape) };
    let mut servers = Vec::new();
    for (name, entry) in held {
        if !entry.is_object() {
            continue;
        }
        // Read as the World reads one, under a name it takes: the name it
        // came with is made one it takes before it is kept.
        let one = serde_json::json!({ "mcpServers": { "server": entry } }).to_string();
        let Some((_, server)) = parse_servers(&one).ok().and_then(|mut read| read.pop()) else { continue };
        if matches!(&server, Server::Command(command) if command.command.trim().is_empty()) {
            continue;
        }
        servers.push((name.clone(), server));
    }
    if servers.is_empty() { Err(Unpasted::Empty) } else { Ok(servers) }
}

impl Naming {
    pub fn new(
        ctx: &Ctx,
        servers: Vec<(String, Server)>,
        spots: &[Spot],
        taken: &[String],
        near: Option<&str>,
    ) -> Self {
        let words = &ctx.words;
        let placed = servers.iter().any(|(_, server)| !matches!(server, Server::Remote(_)));
        let options = machines(ctx, spots, false);
        let chooses = placed && !options.is_empty();
        let mut fields = vec![Field::said("said", "", words.mcp_names_said())];
        if placed {
            fields.push(on_field(ctx, options, near, false));
        }
        // A name taken is told apart by the machine it runs on, then by a
        // number.
        let machine = near.unwrap_or_default().split('.').next().unwrap_or_default().to_string();
        let mut names: Vec<String> = taken.to_vec();
        for (at, (name, server)) in servers.iter().enumerate() {
            let on = if matches!(server, Server::Remote(_)) { "" } else { machine.as_str() };
            let free = free_name(name, on, |one| names.iter().any(|taken| taken == one));
            names.push(free.clone());
            fields.push(Field::text(format!("n{at}"), kind_word(ctx, server), &free).hint(line_of(server)));
        }
        let form = Form::new(words.mcp_add_title(), words.mcp_add_go(servers.len()), fields);
        Self { form, servers, chooses }
    }

    /// The servers to keep, in order, by the names given; or none, the form
    /// saying why.
    pub fn gathered(&mut self, ctx: &Ctx, taken: &[String]) -> Option<Vec<Kept>> {
        let words = &ctx.words;
        let placed = self.servers.iter().any(|(_, server)| !matches!(server, Server::Remote(_)));
        let machine = if !placed {
            None
        } else if !self.chooses {
            self.form.failed(words.mcp_no_machine());
            return None;
        } else {
            match Written::parse(&self.form.text("on")) {
                Ok(machine) => Some(machine),
                Err(error) => {
                    self.form.wrong("on", error.to_string());
                    return None;
                }
            }
        };
        let mut named: Vec<String> = taken.to_vec();
        let mut kept = Vec::new();
        for (at, (_, server)) in self.servers.iter().enumerate() {
            let id = format!("n{at}");
            let name = self.form.text(&id);
            if let Some(why) = name_problem(ctx, &name, &named) {
                self.form.wrong(&id, why);
                return None;
            }
            named.push(name.clone());
            let machine = if matches!(server, Server::Remote(_)) { None } else { machine.clone() };
            kept.push(Kept { name, server: server.clone(), machine, keeping: false });
        }
        Some(kept)
    }

    /// The first `kept` were kept before one was refused: those after them,
    /// by the names they came with.
    pub fn left(&self, kept: usize) -> Vec<(String, Server)> {
        self.servers.iter().skip(kept).cloned().collect()
    }

    /// The machine chosen, as written.
    pub fn machine(&self) -> Option<String> {
        self.chooses.then(|| self.form.text("on"))
    }
}
