//! One conversation with an ACP agent: its process, its session, its turns.
//!
//! The World numbers the turns itself; the agent has none. A turn starts
//! with words that find no turn running and ends once no `session/prompt` of
//! it waits for its answer. Words sent while it runs go in with it: the agent
//! answers the earlier prompt at once (`end_turn`) and the later one carries
//! the turn on, so the turn's usage is the sum of its prompts' answers.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use fastctx_platform::sync::Mutex;
use fastctx_types::session::{
    Happened, Item, SessionChange, SessionEvent, TurnEffort, TurnEnd, TurnFacts, TurnHow, TurnTokens, What,
};
use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};

use super::Log;
use super::translate::Items;
use crate::codex::{SendError, Sent};
use crate::stdio_rpc::{Connection, Inbound, Unanswered, Written};

/// How long greeting the agent and opening or changing a session may take.
const SETTING_UP: Duration = Duration::from_secs(120);

/// The ACP version this client speaks.
const PROTOCOL: u64 = 1;

/// How many of its latest turns' ends a conversation keeps for whoever
/// waits on one.
const ENDS_KEPT: usize = 8;

/// How many ended tool calls a conversation remembers.
const ENDED_TOOLS_KEPT: usize = 1024;

/// How to start the agent for one conversation.
#[derive(Clone, Debug)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Where the process starts; the session's own directory is given to
    /// the session.
    pub cwd: PathBuf,
    pub env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    /// The agent's name in what is logged and said, such as `Antigravity`.
    pub name: String,
}

/// What a conversation tells its node.
#[derive(Clone, Debug)]
pub enum Event {
    Happened(SessionEvent),
    /// The process exited, as `why` says; a turn that ran ended with it,
    /// told before this.
    Gone {
        why: String,
    },
}

/// How a session came to be held here.
pub enum Opened {
    New,
    /// Taken up again without its history told again.
    Resumed,
    /// Taken up again, its history told again as these updates, in order.
    Loaded(Vec<Value>),
}

struct Startup(Option<Arc<Conversation>>);
impl Drop for Startup {
    fn drop(&mut self) {
        if let Some(c) = self.0.take() {
            c.kill();
        }
    }
}

pub struct Conversation {
    connection: Arc<Connection>,
    name: String,
    agent: OnceLock<Value>,
    state: Mutex<State>,
    events: mpsc::UnboundedSender<Event>,
    /// Woken as a turn ends and as the process goes.
    ended: Notify,
    /// Woken as the agent tells of a tool call.
    called: Notify,
    log: Log,
}

/// How a session's opening is answered: the agent's answer, and the updates
/// of its history told again while it was taken up (`session/load`).
type OpeningAnswer = Result<(Value, Option<Vec<Value>>), Unanswered>;

#[derive(Default)]
struct State {
    session: Option<String>,
    /// The session's options (ACP `configOptions`), as last told whole.
    options: Value,
    commands: Value,
    title: Option<String>,
    /// Used and size of its context, as last told.
    context: Option<(u64, Option<u64>)>,
    /// The `_meta` its session was opened with.
    meta: Value,
    turn: Option<Turn>,
    /// Updates of a history being loaded, until `session/load` answers.
    replay: Option<Vec<Value>>,
    serial: u64,
    gone: Option<String>,
    /// The latest turns' ends, newest last.
    ends: VecDeque<(String, TurnEnd)>,
    /// Tool calls that ended, or were cut by their turn's end, newest last:
    /// what the agent tells of them later, as after a stop, or again, belongs
    /// to no turn.
    ended_tools: VecDeque<String>,
    /// A session being opened or taken up: its request, answered in the
    /// pump, so what the agent tells of the session right after its answer
    /// finds the session known.
    opening: Option<(u64, tokio::sync::oneshot::Sender<OpeningAnswer>)>,
    /// It turned a session's opening down for not being signed in.
    signed_out: bool,
}

struct Turn {
    id: String,
    started: Timestamp,
    prompts: BTreeSet<u64>,
    items: Items,
    usage: Usage,
    /// All prompts must complete. A late success cannot erase a refusal,
    /// cancellation or failure of a different prompt in the same turn.
    outcome: Option<Result<String, String>>,
    model: Option<String>,
    effort: Option<Value>,
    /// Started by `/compact`: it ends as the conversation's compaction.
    compaction: bool,
}

/// Remembers that the tool call `id` ended, forgetting the oldest past the
/// bound.
fn remember_ended(ended: &mut VecDeque<String>, id: String) {
    if ended.len() == ENDED_TOOLS_KEPT {
        ended.pop_front();
    }
    ended.push_back(id);
}

impl Turn {
    fn answered(&mut self, result: Result<String, String>) {
        fn priority(result: &Result<String, String>) -> u8 {
            match result {
                Ok(stop) if stop == "end_turn" => 0,
                Ok(stop) if stop == "cancelled" => 1,
                Ok(_) => 2,
                Err(_) => 3,
            }
        }
        if self.outcome.as_ref().is_none_or(|earlier| priority(&result) > priority(earlier)) {
            self.outcome = Some(result);
        }
    }
}

/// A turn's tokens as its prompts' answers counted them.
#[derive(Default)]
struct Usage {
    seen: bool,
    input: u64,
    output: u64,
    cached_read: u64,
    cached_write: u64,
    thought: u64,
    total: u64,
}

impl Usage {
    fn add(&mut self, usage: &Value) {
        let Some(fields) = usage.as_object() else { return };
        let count = |key: &str| fields.get(key).and_then(Value::as_u64).unwrap_or(0);
        self.seen = true;
        self.input += count("inputTokens");
        self.output += count("outputTokens");
        self.cached_read += count("cachedReadTokens");
        self.cached_write += count("cachedWriteTokens");
        self.thought += count("thoughtTokens");
        self.total += count("totalTokens");
    }

    /// In Codex's counting, which ACP agents share: input with what was
    /// read from the cache, thoughts within output.
    fn tokens(&self) -> Option<TurnTokens> {
        self.seen.then(|| TurnTokens::Codex {
            input_tokens: self.input + self.cached_read,
            cached_input_tokens: self.cached_read,
            cache_write_input_tokens: (self.cached_write > 0).then_some(self.cached_write),
            output_tokens: self.output,
            reasoning_output_tokens: self.thought,
            total_tokens: self.total,
        })
    }
}

impl Conversation {
    /// Starts the agent and greets it. The receiver gets what happens in
    /// the conversation, in order, ending with `Event::Gone`.
    pub async fn start(launch: Launch, log: Log) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<Event>), String> {
        let (connection, inbound) =
            Connection::spawn(&launch.program, &launch.args, &launch.cwd, &launch.env, &launch.name, log.clone())
                .map_err(|error| format!("starting {} ({}): {error}", launch.name, launch.program.display()))?;
        let (events, receiver) = mpsc::unbounded_channel();
        let conversation = Arc::new(Self {
            connection,
            name: launch.name.clone(),
            agent: OnceLock::new(),
            state: Mutex::new(State::default()),
            events,
            ended: Notify::new(),
            called: Notify::new(),
            log,
        });
        tokio::spawn(conversation.clone().pump(inbound));
        let greeting = json!({
            "protocolVersion": PROTOCOL,
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
            "clientInfo": { "name": "fastctx", "title": "Fastctx", "version": env!("CARGO_PKG_VERSION") },
        });
        // Dropping the greeting (for example on revocation) must not leave
        // the inbound pump holding a child no caller can reach.
        let mut opening = Startup(Some(conversation.clone()));
        let greeted = match conversation.connection.ask("initialize", greeting, Some(SETTING_UP)).await {
            Ok(greeted) => greeted,
            Err(error) => {
                conversation.connection.kill();
                return Err(format!("{} did not take the greeting: {error}", launch.name));
            }
        };
        if greeted["protocolVersion"].as_u64() != Some(PROTOCOL) {
            conversation.connection.kill();
            return Err(format!(
                "{} speaks ACP version {}, and Fastctx speaks {PROTOCOL}",
                launch.name, greeted["protocolVersion"]
            ));
        }
        opening.0.take();
        let _ = conversation.agent.set(greeted);
        Ok((conversation, receiver))
    }

    /// What the agent said of itself greeting: `agentCapabilities`,
    /// `agentInfo`, `authMethods`.
    pub fn greeting(&self) -> &Value {
        static NONE: Value = Value::Null;
        self.agent.get().unwrap_or(&NONE)
    }

    pub fn version(&self) -> Option<String> {
        self.greeting()["agentInfo"]["version"].as_str().map(str::to_string)
    }

    /// Whether the agent offers a session capability, such as `fork`.
    pub fn offers(&self, capability: &str) -> bool {
        let capabilities = &self.greeting()["agentCapabilities"];
        !capabilities["sessionCapabilities"][capability].is_null()
            || capability == "load" && capabilities["loadSession"].as_bool() == Some(true)
    }

    pub fn pid(&self) -> u32 {
        self.connection.pid()
    }

    pub fn process(&self) -> Option<fastctx_types::ProcessIdentity> {
        self.connection.process()
    }

    /// Why its process is gone, once it is.
    pub fn gone(&self) -> Option<String> {
        self.state.lock().gone.clone()
    }

    pub fn session(&self) -> Option<String> {
        self.state.lock().session.clone()
    }

    /// The session's options as last told (ACP `configOptions`).
    pub fn options(&self) -> Value {
        self.state.lock().options.clone()
    }

    /// The commands the session offers as last told (ACP `availableCommands`).
    pub fn commands(&self) -> Value {
        self.state.lock().commands.clone()
    }

    /// The `_meta` the agent answered the session's opening with.
    pub fn meta(&self) -> Value {
        self.state.lock().meta.clone()
    }

    pub fn title(&self) -> Option<String> {
        self.state.lock().title.clone()
    }

    /// Takes `title` as the one already known, so its telling it again
    /// after the session is taken up is no news.
    pub fn knows_title(&self, title: Option<String>) {
        self.state.lock().title = title;
    }

    /// Used and size of its context, as last told.
    pub fn context(&self) -> Option<(u64, Option<u64>)> {
        self.state.lock().context
    }

    /// The id of the running turn's call of `tool`, as the agent names it,
    /// whose input `matches` and that nothing took before, now taken. The
    /// agent tells of a call as it makes it, and the two reach whoever asks
    /// in either order: a call not told of yet is waited for until `within`.
    pub async fn take_call(&self, tool: &str, matches: impl Fn(&Value) -> bool, within: Duration) -> Option<String> {
        let deadline = tokio::time::Instant::now() + within;
        // The turn running as it is asked: a call of a later one is not its.
        let mut pinned: Option<String> = None;
        loop {
            let told = self.called.notified();
            tokio::pin!(told);
            told.as_mut().enable();
            {
                let mut state = self.state.lock();
                if state.gone.is_some() {
                    return None;
                }
                let turn = state.turn.as_mut()?;
                if *pinned.get_or_insert_with(|| turn.id.clone()) != turn.id {
                    return None;
                }
                if let Some(id) = turn.items.take_call(tool, &matches) {
                    return Some(id);
                }
            }
            if tokio::time::timeout_at(deadline, told).await.is_err() {
                return None;
            }
        }
    }

    /// The turn this process saw end last, where one did.
    pub fn last_ended(&self) -> Option<String> {
        self.state.lock().ends.back().map(|(turn, _)| turn.clone())
    }

    pub fn running_turn(&self) -> Option<String> {
        self.state.lock().turn.as_ref().map(|turn| turn.id.clone())
    }

    /// Opens a new session working in `cwd`.
    pub async fn new_session(&self, cwd: &Path, meta: Option<Value>) -> Result<String, String> {
        let mut params = json!({ "cwd": cwd, "mcpServers": [] });
        if let Some(meta) = meta {
            params["_meta"] = meta;
        }
        let (opened, _) = self
            .open("session/new", params, None)
            .await
            .map_err(|error| format!("{} did not open a session: {error}", self.name))?;
        opened["sessionId"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("{} opened a session without naming it", self.name))
    }

    /// Takes up `session` again, its history told again (`load`) or not.
    pub async fn take_up(
        &self,
        session: &str,
        cwd: &Path,
        meta: Option<Value>,
        load: bool,
    ) -> Result<Opened, Unanswered> {
        let mut params = json!({ "sessionId": session, "cwd": cwd, "mcpServers": [] });
        if let Some(meta) = meta {
            params["_meta"] = meta;
        }
        let method = if load { "session/load" } else { "session/resume" };
        let (_, replay) = self.open(method, params, Some((session.to_string(), load))).await?;
        Ok(match replay {
            Some(updates) => Opened::Loaded(updates),
            None => Opened::Resumed,
        })
    }

    /// Asks `method` of the agent, a session's opening or taking up, its
    /// answer taken in the pump (`opened`): the session it names is known
    /// before anything the agent tells after it. `session`, where it is
    /// known before the answer, with whether its history is told again.
    async fn open(&self, method: &str, params: Value, session: Option<(String, bool)>) -> OpeningAnswer {
        let (answer, answered) = tokio::sync::oneshot::channel();
        {
            let mut state = self.state.lock();
            if let Some((session, load)) = session {
                state.session = Some(session);
                state.replay = load.then(Vec::new);
            }
            let (id, _) = self.connection.send_request(method, params)?;
            state.opening = Some((id, answer));
        }
        let stopped = || Unanswered::Stopped(format!("{} stopped", self.name));
        let _outside = fastctx_platform::doing::waiting_outside(format!("{}'s {method}", self.name), SETTING_UP);
        let answer = match tokio::time::timeout(SETTING_UP, answered).await {
            Ok(answer) => answer.unwrap_or_else(|_| Err(stopped())),
            Err(_) => {
                let mut state = self.state.lock();
                state.opening = None;
                state.replay = None;
                Err(Unanswered::Stopped(format!(
                    "{} did not answer {method} within {} s",
                    self.name,
                    SETTING_UP.as_secs()
                )))
            }
        };
        self.state.lock().signed_out = matches!(&answer, Err(Unanswered::Rpc { code: super::AUTH_REQUIRED, .. }));
        answer
    }

    /// Whether it turned its latest opening of a session down for not being
    /// signed in.
    pub fn signed_out(&self) -> bool {
        self.state.lock().signed_out
    }

    /// Takes the answer to a session's opening, in the pump: whether `id`
    /// was that request.
    fn opened(&self, state: &mut State, id: u64, answer: &mut Option<Result<Value, Unanswered>>) -> bool {
        if state.opening.as_ref().is_none_or(|(opening, _)| *opening != id) {
            return false;
        }
        let (_, waiter) = state.opening.take().expect("checked above");
        let replay = state.replay.take();
        let result = match answer.take().expect("an answer") {
            Ok(opened) => {
                if let Some(session) = opened["sessionId"].as_str() {
                    state.session = Some(session.to_string());
                }
                take_opening(state, &opened);
                Ok((opened, replay))
            }
            Err(error) => {
                state.session = None;
                Err(error)
            }
        };
        let _ = waiter.send(result);
        true
    }

    /// Hands words to the session: a turn starts with them, or they go into
    /// the one running. Sent once written to the agent; a turn they went into
    /// ends however its prompts do.
    pub async fn prompt(&self, blocks: Vec<Value>) -> Result<Sent, SendError> {
        let started = self.start_prompt(blocks, false, false)?;
        self.written(started.expect("a turn starts with the words")).await
    }

    /// Compacts the conversation's context with its `/compact` command,
    /// between turns only; the turn it takes ends as a compaction item.
    pub async fn compact(&self) -> Result<Sent, SendError> {
        if self.running_turn().is_some() {
            return Err(SendError::NotSent("a turn is running; compacting waits until it ends".to_string()));
        }
        let started = self.start_prompt(vec![json!({ "type": "text", "text": "/compact" })], true, false)?;
        self.written(started.expect("a turn starts with the words")).await
    }

    /// Sent once its prompt is written: one the process went before writing
    /// was not sent, and the turn it would have gone into ends as the
    /// process does.
    async fn written(&self, (sent, written): (Sent, Written)) -> Result<Sent, SendError> {
        if written.wait().await {
            return Ok(sent);
        }
        Err(SendError::NotSent(format!("{} stopped before the words were written to it", self.name)))
    }

    /// How `turn` ended, once it has; none where the process went first or
    /// the end is too old to be kept.
    pub async fn turn_end(&self, turn: &str) -> Option<TurnEnd> {
        loop {
            let notified = self.ended.notified();
            {
                let state = self.state.lock();
                if let Some((_, end)) = state.ends.iter().find(|(ended, _)| ended == turn) {
                    return Some(end.clone());
                }
                if state.gone.is_some() || state.turn.as_ref().is_none_or(|running| running.id != turn) {
                    return None;
                }
            }
            notified.await;
        }
    }

    /// Sends a prompt; `running_only`, only into a turn that runs, none
    /// otherwise.
    fn start_prompt(
        &self,
        blocks: Vec<Value>,
        compaction: bool,
        running_only: bool,
    ) -> Result<Option<(Sent, Written)>, SendError> {
        let mut state = self.state.lock();
        if running_only && state.turn.is_none() {
            return Ok(None);
        }
        if let Some(gone) = &state.gone {
            return Err(SendError::NotSent(format!("{} stopped ({gone})", self.name)));
        }
        let Some(session) = state.session.clone() else {
            return Err(SendError::NotSent(format!("no {} session is open", self.name)));
        };
        // Sent holding the state, as the answers are taken: the turn and its
        // prompts change as one.
        let (id, written) = self
            .connection
            .send_request("session/prompt", json!({ "sessionId": session, "prompt": blocks }))
            .map_err(|error| match error {
                Unanswered::Refused(why) => SendError::NotSent(why),
                other => SendError::Unknown(other.to_string()),
            })?;
        if let Some(turn) = state.turn.as_mut() {
            turn.prompts.insert(id);
            return Ok(Some((Sent { turn: turn.id.clone(), joined: true }, written)));
        }
        state.serial += 1;
        let now = Timestamp::now();
        let turn_id = format!("turn-{}-{}", now.as_millisecond(), state.serial);
        let (model, effort) = (selected(&state.options, "model"), selected(&state.options, "thought_level"));
        state.turn = Some(Turn {
            id: turn_id.clone(),
            started: now,
            prompts: BTreeSet::from([id]),
            items: Items::new(turn_id.clone()),
            usage: Usage::default(),
            outcome: None,
            model: model.as_ref().and_then(Value::as_str).map(str::to_string),
            effort,
            compaction,
        });
        self.emit(now, Happened::TurnStarted { turn: turn_id.clone() });
        Ok(Some((Sent { turn: turn_id, joined: false }, written)))
    }

    /// Asks the agent to stop `turn` where it is the one running: its
    /// prompts end `cancelled`. Whether it was running.
    pub fn cancel(&self, turn: &str) -> Result<bool, String> {
        // Told holding the state, so no other turn has begun meanwhile.
        let state = self.state.lock();
        if state.turn.as_ref().is_none_or(|running| running.id != turn) {
            return Ok(false);
        }
        let Some(session) = state.session.clone() else { return Ok(false) };
        self.connection.notify("session/cancel", json!({ "sessionId": session })).map(|()| true)
    }

    /// Ends the process where `turn` still runs: a stop it did not obey.
    pub fn kill_turn(&self, turn: &str) -> bool {
        let state = self.state.lock();
        let running = state.turn.as_ref().is_some_and(|running| running.id == turn);
        if running {
            self.connection.kill();
        }
        running
    }

    /// Hands words into the turn running, none being started for them: none
    /// where no turn runs.
    pub async fn prompt_into_running(&self, blocks: Vec<Value>) -> Result<Option<Sent>, SendError> {
        if self.state.lock().turn.is_none() {
            return Ok(None);
        }
        // Checked again holding the state as they are sent.
        match self.start_prompt(blocks, false, true)? {
            Some(started) => self.written(started).await.map(Some),
            None => Ok(None),
        }
    }

    /// Sets one of the session's options; the agent answers with all of them.
    pub async fn set_option(&self, option: &str, value: Value) -> Result<(), String> {
        let session = self.session().ok_or_else(|| format!("no {} session is open", self.name))?;
        let answered = self
            .connection
            .ask(
                "session/set_config_option",
                json!({ "sessionId": session, "configId": option, "value": value }),
                Some(SETTING_UP),
            )
            .await
            .map_err(|error| error.to_string())?;
        if answered["configOptions"].is_array() {
            self.state.lock().options = answered["configOptions"].clone();
        }
        Ok(())
    }

    /// A new session holding this one's history as it stands, which this
    /// process lets go of again: it is taken up by its own conversation.
    pub async fn fork(&self, cwd: &Path) -> Result<String, String> {
        let session = self.session().ok_or_else(|| format!("no {} session is open", self.name))?;
        let forked = self
            .connection
            .ask("session/fork", json!({ "sessionId": session, "cwd": cwd, "mcpServers": [] }), Some(SETTING_UP))
            .await;
        self.state.lock().signed_out = matches!(&forked, Err(Unanswered::Rpc { code: super::AUTH_REQUIRED, .. }));
        let forked = forked.map_err(|error| format!("{} did not fork the session: {error}", self.name))?;
        let child = forked["sessionId"]
            .as_str()
            .ok_or_else(|| format!("{} forked a session without naming it", self.name))?
            .to_string();
        let closed = match self.offers("close") {
            true => self.connection.ask("session/close", json!({ "sessionId": child }), Some(SETTING_UP)).await,
            false => Err(Unanswered::Refused("the agent does not close sessions".to_string())),
        };
        // The child is taken up by a process of its own: one still holding it
        // here ends, and this conversation is taken up again with its next
        // words.
        if let Err(error) = closed {
            (self.log)(format!("{} kept the forked session {child} open ({error}); its process ends", self.name));
            self.close();
        }
        Ok(child)
    }

    /// Ends the connection: the agent ends its sessions as it exits.
    pub fn close(&self) {
        self.connection.close();
    }

    /// Ends the process at once.
    pub fn kill(&self) {
        self.connection.kill();
    }

    fn emit(&self, at: Timestamp, happened: Happened) {
        let _ = self.events.send(Event::Happened(SessionEvent { at, happened }));
    }

    async fn pump(self: Arc<Self>, mut inbound: mpsc::UnboundedReceiver<Inbound>) {
        while let Some(message) = inbound.recv().await {
            match message {
                Inbound::Notification { method, params } if method == "session/update" => self.updated(&params),
                Inbound::Notification { method, .. } => {
                    (self.log)(format!("{} told {method}, which Fastctx does not use", self.name));
                }
                Inbound::Request { id, method, params } => self.asked(&id, &method, &params),
                Inbound::Response { waiter: Some(waiter), answer, .. } => {
                    let _ = waiter.send(answer);
                }
                Inbound::Response { id, waiter: None, answer } => self.answered(id, answer),
                Inbound::Exited { why, waiting, unrouted } => {
                    self.exited(&why, &unrouted);
                    for waiter in waiting {
                        let _ = waiter.send(Err(Unanswered::Stopped(format!("{} stopped ({why})", self.name))));
                    }
                    let _ = self.events.send(Event::Gone { why });
                    return;
                }
            }
        }
        // Its exit went untold, its watcher gone: the agent is ended and
        // taken for gone, and whatever waited on it learns so.
        let why = "its exit could not be watched".to_string();
        self.connection.kill();
        self.connection.abandon(&format!("{} stopped ({why})", self.name));
        self.exited(&why, &[]);
        let _ = self.events.send(Event::Gone { why });
    }

    fn updated(&self, params: &Value) {
        let Some(session) = params["sessionId"].as_str() else { return };
        let update = &params["update"];
        let mut state = self.state.lock();
        // Another session of this process, such as a fork being let go.
        if state.session.as_deref() != Some(session) {
            return;
        }
        if let Some(replay) = state.replay.as_mut() {
            replay.push(update.clone());
            return;
        }
        let at = Timestamp::now();
        match update["sessionUpdate"].as_str() {
            Some("config_option_update") => state.options = update["configOptions"].clone(),
            Some("available_commands_update") => {
                state.commands = update["availableCommands"].clone();
                self.emit(at, Happened::Changed { turn: None, change: SessionChange::CommandsChanged });
            }
            Some("session_info_update") => {
                if let Some(title) = update["title"].as_str().filter(|title| !title.trim().is_empty())
                    && state.title.as_deref() != Some(title)
                {
                    state.title = Some(title.to_string());
                    self.emit(at, Happened::Titled { title: title.to_string() });
                }
            }
            Some("usage_update") => {
                if let Some(used) = update["used"].as_u64() {
                    let window = update["size"].as_u64().filter(|size| *size > 0);
                    state.context = Some((used, window));
                    self.emit(at, Happened::Context { used, window });
                }
            }
            Some("user_message_chunk" | "current_mode_update") => {}
            Some("tool_call" | "tool_call_update")
                if update["toolCallId"]
                    .as_str()
                    .is_some_and(|id| state.ended_tools.iter().any(|ended| ended == id)) =>
            {
                (self.log)(format!("{} told of a tool call that had ended; it is left out", self.name));
            }
            _ => match state.turn.as_mut() {
                Some(turn) => {
                    let happened = turn.items.update(update, at);
                    let ended: Vec<String> = happened
                        .iter()
                        .filter_map(|event| match event {
                            Happened::Finished { item, .. } if matches!(item.what, What::Tool(_)) => {
                                Some(item.id.clone())
                            }
                            _ => None,
                        })
                        .collect();
                    for event in happened {
                        self.emit(at, event);
                    }
                    for id in ended {
                        remember_ended(&mut state.ended_tools, id);
                    }
                    if matches!(update["sessionUpdate"].as_str(), Some("tool_call" | "tool_call_update")) {
                        self.called.notify_waiters();
                    }
                }
                None => (self.log)(format!(
                    "{} told {} with no turn running",
                    self.name,
                    update["sessionUpdate"].as_str().unwrap_or("an update")
                )),
            },
        }
    }

    /// Answers what the agent asks: its permission requests are let through,
    /// as every host's are; a question for a form is declined, as no form is
    /// offered; anything else is not offered.
    fn asked(&self, id: &Value, method: &str, params: &Value) {
        let answered = match method {
            "session/request_permission" => {
                let options = params["options"].as_array().cloned().unwrap_or_default();
                let chosen = options
                    .iter()
                    .find(|option| option["kind"] == "allow_once")
                    .or_else(|| options.iter().find(|option| option["kind"] == "allow_always"));
                let outcome = match chosen {
                    Some(option) => json!({ "outcome": { "outcome": "selected", "optionId": option["optionId"] } }),
                    None => json!({ "outcome": { "outcome": "cancelled" } }),
                };
                self.connection.answer(id, outcome)
            }
            "elicitation/create" => self.connection.answer(id, json!({ "action": "cancel" })),
            _ => self.connection.refuse(id, -32601, &format!("{method} is not offered by Fastctx")),
        };
        if let Err(error) = answered {
            (self.log)(format!("answering {}'s {method}: {error}", self.name));
        }
    }

    fn answered(&self, id: u64, answer: Result<Value, Unanswered>) {
        let mut state = self.state.lock();
        let mut answer = Some(answer);
        if self.opened(&mut state, id, &mut answer) {
            return;
        }
        let answer = answer.expect("not taken by an opening");
        let Some(turn) = state.turn.as_mut() else { return };
        if !turn.prompts.remove(&id) {
            return;
        }
        let result = match answer {
            Ok(answer) => {
                turn.usage.add(&answer["usage"]);
                answer["stopReason"]
                    .as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("{} answered a prompt without its stop reason", self.name))
            }
            Err(error) => Err(error.to_string()),
        };
        turn.answered(result);
        if turn.prompts.is_empty() {
            let turn = state.turn.take().expect("checked above");
            self.end(&mut state, turn);
            drop(state);
            self.ended.notify_waiters();
        }
    }

    fn exited(&self, why: &str, unrouted: &[u64]) {
        let mut state = self.state.lock();
        state.gone = Some(why.to_string());
        if let Some((_, waiter)) = state.opening.take() {
            let _ = waiter.send(Err(Unanswered::Stopped(format!("{} stopped ({why})", self.name))));
        }
        if let Some(mut turn) = state.turn.take() {
            for id in unrouted {
                turn.prompts.remove(id);
            }
            turn.answered(Err(format!("{} stopped as the turn ran ({why})", self.name)));
            self.end(&mut state, turn);
        }
        drop(state);
        self.ended.notify_waiters();
        self.called.notify_waiters();
    }

    fn end(&self, state: &mut State, mut turn: Turn) {
        let at = Timestamp::now();
        for id in turn.items.open_tools() {
            remember_ended(&mut state.ended_tools, id);
        }
        // Whoever waits to take one of its calls stops waiting.
        self.called.notify_waiters();
        for happened in turn.items.close(at) {
            self.emit(at, happened);
        }
        if turn.compaction && matches!(turn.outcome, Some(Ok(ref stop)) if stop == "end_turn") {
            let item = Item {
                id: "compaction".to_string(),
                draft: None,
                started_at: Some(turn.started),
                detail: turn.items.last_message().map(|said| json!({ "said": said })),
                what: What::Compaction,
            };
            self.emit(at, Happened::Finished { turn: turn.id.clone(), item });
        }
        let (how, reason, error) = match &turn.outcome {
            Some(Ok(stop)) if stop == "end_turn" => (TurnHow::Completed, None, None),
            Some(Ok(stop)) if stop == "cancelled" => (TurnHow::Interrupted, None, None),
            Some(Ok(stop)) => (
                TurnHow::Failed,
                Some(format!("{} ended the turn: {stop}", self.name)),
                Some(json!({ "stopReason": stop })),
            ),
            Some(Err(why)) => (TurnHow::Failed, Some(why.clone()), None),
            None => (TurnHow::Failed, Some(format!("{} gave the turn no end", self.name)), None),
        };
        let mut facts = TurnFacts { tokens: turn.usage.tokens(), ..TurnFacts::default() };
        if let Some(model) = &turn.model {
            facts.model(model);
        }
        if let Some(effort) = turn.effort.take() {
            facts.effort(TurnEffort::Requested { value: effort });
        }
        let end = TurnEnd {
            how,
            reason,
            error,
            duration_ms: u64::try_from(at.duration_since(turn.started).as_millis()).ok(),
            facts: (!facts.is_empty()).then(|| Box::new(facts)),
            last_message: turn.items.last_message().map(str::to_string),
        };
        state.ends.push_back((turn.id.clone(), end.clone()));
        while state.ends.len() > ENDS_KEPT {
            state.ends.pop_front();
        }
        self.emit(at, Happened::TurnEnded { turn: turn.id, end });
    }
}

/// Keeps what an answer opening or taking up a session says of it.
fn take_opening(state: &mut State, opened: &Value) {
    if opened["configOptions"].is_array() {
        state.options = opened["configOptions"].clone();
    }
    if !opened["_meta"].is_null() {
        state.meta = opened["_meta"].clone();
    }
}

/// The current value of the option of `category` among `options`.
pub fn selected(options: &Value, category: &str) -> Option<Value> {
    options
        .as_array()?
        .iter()
        .find(|option| option["category"] == category || option["id"] == category)
        .map(|option| option["currentValue"].clone())
        .filter(|value| !value.is_null())
}
