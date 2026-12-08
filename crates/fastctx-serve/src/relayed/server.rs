//! One relayed MCP server: a stdio server started for this session, the
//! World's relay to a command server or a bridge to an addressed one, to
//! which `fastctx serve` is an MCP client. It lives as long as the session's
//! server does, and ends with it.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fastctx_hosts::stdio_rpc::{Connection, Inbound, Unanswered};
use fastctx_platform::sync::Mutex;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, watch};

/// How long a server may take to start and to list its tools: the World's
/// relay waits up to 25 seconds for its node, and its handshake as long.
const STARTING: Duration = Duration::from_secs(60);

/// The MCP revision asked for; a server answers in the one it speaks.
const PROTOCOL: &str = "2025-06-18";

/// The most pages of tools read from one server, and the most tools kept.
const PAGES: usize = 20;
const TOOLS_MOST: usize = 256;

/// The pauses before asking again, while a server does not take its
/// handshake (the World's relay says it is reconnecting), and while it does
/// not list its tools.
const GREET_AGAIN: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4)];
const LIST_AGAIN: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];

/// Where a server stands.
#[derive(Clone)]
pub(super) enum State {
    Starting,
    /// Listed its tools, as it describes them.
    Listed(Arc<Vec<Value>>),
    /// Running, its tools not listed, as said: listed when it says its tools
    /// changed.
    Unlisted(String),
    /// Stopped, or never started, as said.
    Gone(String),
}

pub(crate) struct Server {
    pub name: String,
    state: watch::Sender<State>,
    connection: Mutex<Option<Arc<Connection>>>,
    /// Set when it says its tools changed: one listing follows however often
    /// it says so meanwhile, each after the one before.
    relist: Notify,
}

/// What starts a server: a program, its arguments and the variables it is
/// given beside this server's own.
struct Command {
    program: PathBuf,
    args: Vec<String>,
    env: Vec<(OsString, OsString)>,
}

fn command(spec: &Value) -> Result<Command, String> {
    let program = spec["command"].as_str().filter(|command| !command.is_empty()).ok_or("it names no command")?;
    let strings = |value: &Value| value.as_str().map(str::to_owned).ok_or("an argument is not a string");
    let args = spec["args"].as_array().map_or(Ok(Vec::new()), |args| args.iter().map(strings).collect())?;
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    for (name, value) in spec["env"].as_object().into_iter().flatten() {
        let value = value.as_str().ok_or("a variable's value is not a string")?;
        let name = OsString::from(name);
        env.retain(|(known, _)| if cfg!(windows) { !known.eq_ignore_ascii_case(&name) } else { *known != name });
        env.push((name, value.into()));
    }
    Ok(Command { program: PathBuf::from(program), args, env })
}

impl Server {
    /// Starts the server `name` as `spec` says, telling `changed` each time
    /// its tools change, from its first listing on.
    pub(super) fn start(name: &str, spec: &Value, changed: mpsc::UnboundedSender<()>) -> Arc<Self> {
        let server = Arc::new(Self {
            name: name.to_owned(),
            state: watch::Sender::new(State::Starting),
            connection: Mutex::new(None),
            relist: Notify::new(),
        });
        let started = command(spec).and_then(|command| {
            let cwd = std::env::current_dir().map_err(|error| format!("finding where it starts: {error}"))?;
            let label = format!("the MCP server {name}");
            let log: fastctx_hosts::stdio_rpc::Log = Arc::new(|line| eprintln!("fastctx serve: {line}"));
            Connection::spawn(&command.program, &command.args, &cwd, &command.env, &label, log)
                .map_err(|error| format!("starting {}: {error}", command.program.display()))
        });
        let (connection, inbound) = match started {
            Ok(started) => started,
            Err(why) => {
                server.state.send_replace(State::Gone(why));
                let _ = changed.send(());
                return server;
            }
        };
        *server.connection.lock() = Some(connection.clone());
        tokio::spawn(server.clone().hear(connection.clone(), inbound, changed.clone()));
        tokio::spawn(server.clone().greet(connection, changed));
        server
    }

    /// Greets the server, lists its tools, then lists them again each time it
    /// says they changed, one listing after another, until it stops.
    async fn greet(self: Arc<Self>, connection: Arc<Connection>, changed: mpsc::UnboundedSender<()>) {
        let greeting = json!({
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": { "name": "fastctx", "version": env!("CARGO_PKG_VERSION") },
        });
        let mut pauses = GREET_AGAIN.iter();
        loop {
            match connection.ask("initialize", greeting.clone(), Some(STARTING)).await {
                Ok(_) => break,
                Err(why) => match pauses.next() {
                    Some(pause) if !self.gone() => tokio::time::sleep(*pause).await,
                    _ => {
                        self.stopped(format!("it did not start: {why}"));
                        connection.kill();
                        let _ = changed.send(());
                        return;
                    }
                },
            }
        }
        if let Err(why) = connection.notify("notifications/initialized", json!({})) {
            self.stopped(format!("it did not start: {why}"));
            let _ = changed.send(());
            return;
        }
        let mut pauses = LIST_AGAIN.iter();
        loop {
            match list(&self.name, &connection).await {
                Ok(tools) => {
                    self.listed(tools);
                    break;
                }
                Err(why) => match pauses.next() {
                    Some(pause) if !self.gone() => tokio::time::sleep(*pause).await,
                    _ => {
                        self.unlisted(why);
                        break;
                    }
                },
            }
        }
        let _ = changed.send(());
        let mut state = self.state.subscribe();
        loop {
            tokio::select! {
                () = self.relist.notified() => {}
                _ = state.wait_for(|state| matches!(state, State::Gone(_))) => return,
            }
            match list(&self.name, &connection).await {
                Ok(tools) => {
                    self.listed(tools);
                    let _ = changed.send(());
                }
                Err(why) => eprintln!("fastctx serve: listing the tools of the MCP server {} again: {why}", self.name),
            }
        }
    }

    fn gone(&self) -> bool {
        matches!(*self.state.borrow(), State::Gone(_))
    }

    /// Records it stopped, as `why` says, unless it was already.
    fn stopped(&self, why: String) {
        self.state.send_if_modified(|state| {
            if matches!(state, State::Gone(_)) {
                return false;
            }
            *state = State::Gone(why);
            true
        });
    }

    fn listed(&self, tools: Vec<Value>) {
        // Not over what said it stopped meanwhile.
        self.state.send_if_modified(|state| {
            if matches!(state, State::Gone(_)) {
                return false;
            }
            *state = State::Listed(Arc::new(tools));
            true
        });
    }

    fn unlisted(&self, why: String) {
        self.state.send_if_modified(|state| {
            if matches!(state, State::Gone(_)) {
                return false;
            }
            *state = State::Unlisted(why);
            true
        });
    }

    /// Answers what the server asks and hears what it tells, until it stops.
    async fn hear(
        self: Arc<Self>,
        connection: Arc<Connection>,
        mut inbound: mpsc::UnboundedReceiver<Inbound>,
        changed: mpsc::UnboundedSender<()>,
    ) {
        while let Some(message) = inbound.recv().await {
            match message {
                Inbound::Response { waiter: Some(waiter), answer, .. } => {
                    let _ = waiter.send(answer);
                }
                Inbound::Response { waiter: None, .. } => {}
                Inbound::Notification { method, .. } if method == "notifications/tools/list_changed" => {
                    self.relist.notify_one();
                }
                Inbound::Notification { .. } => {}
                Inbound::Request { id, method, .. } => {
                    let _ = match method.as_str() {
                        "ping" => connection.answer(&id, json!({})),
                        "roots/list" => connection.answer(&id, json!({ "roots": [] })),
                        _ => connection.refuse(&id, -32601, "Fastctx's relay offers no such method"),
                    };
                }
                Inbound::Exited { why, waiting, .. } => {
                    for waiter in waiting {
                        let _ = waiter.send(Err(Unanswered::Stopped(format!("it stopped ({why})"))));
                    }
                    self.connection.lock().take();
                    // Why it did not start, where it did not, says more.
                    self.stopped(format!("it stopped ({why})"));
                    let _ = changed.send(());
                    break;
                }
            }
        }
    }

    pub(super) fn state(&self) -> State {
        self.state.borrow().clone()
    }

    /// Waits until it has started, or failed to.
    pub(super) async fn started(&self) {
        let mut state = self.state.subscribe();
        let _ = state.wait_for(|state| !matches!(state, State::Starting)).await;
    }

    /// Calls its tool `tool` with `arguments`; a call no longer awaited is
    /// cancelled.
    pub(super) async fn call(&self, tool: &str, arguments: Value) -> Result<Value, Unanswered> {
        let connection = self.connection.lock().clone();
        let Some(connection) = connection else {
            let why = match self.state() {
                State::Gone(why) | State::Unlisted(why) => why,
                _ => "it is not running".to_owned(),
            };
            return Err(Unanswered::Refused(why));
        };
        connection.ask_cancelling("tools/call", json!({ "name": tool, "arguments": arguments }), None).await
    }
}

/// The tools the server `name` lists, page by page: those with a name and a
/// schema of their arguments.
async fn list(name: &str, connection: &Connection) -> Result<Vec<Value>, String> {
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..PAGES {
        let params = cursor.take().map_or_else(|| json!({}), |cursor| json!({ "cursor": cursor }));
        let page = connection.ask("tools/list", params, Some(STARTING)).await.map_err(|why| why.to_string())?;
        let listed = page["tools"].as_array().into_iter().flatten();
        tools.extend(listed.filter(|tool| tool["name"].is_string() && tool["inputSchema"].is_object()).cloned());
        match page["nextCursor"].as_str() {
            Some(next) if !next.is_empty() => cursor = Some(next.to_owned()),
            _ => break,
        }
    }
    if cursor.is_some() || tools.len() > TOOLS_MOST {
        eprintln!("fastctx serve: the MCP server {name} lists more tools than are relayed; the first {TOOLS_MOST} are");
    }
    tools.truncate(TOOLS_MOST);
    Ok(tools)
}
