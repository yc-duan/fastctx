//! Antigravity conversations the World holds, driven over ACP
//! (`fastctx_hosts::acp`): one `agy acp` process each while it works, the
//! conversation's identity in its environment so that the World's tools it
//! calls are its own (the login's MCP server reads `FASTCTX_RESIDENT`), let
//! go once its model rested (`lifecycle::retention`) and started again with
//! the next words, its session taken up without its history told again.

pub(crate) mod background;
pub(crate) mod calls;
pub(crate) mod control;
mod events;
mod fork_record;
mod input;
mod launch;
pub(crate) mod limits;
pub(crate) mod models;
pub(crate) mod open;
mod preferences;
pub(crate) mod program;
pub(crate) mod schemas;
pub(crate) mod sign_in;
mod spec;

use std::collections::HashMap;
use std::ffi::OsString;
use std::sync::Arc;

use fastctx_hosts::acp::Conversation;
use fastctx_platform::sync::Mutex;
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::residents::{About, Activity, Now};
use jiff::Timestamp;
use serde_json::json;

pub(crate) use fastctx_hosts::acp::antigravity::HOST;
pub(crate) use input::blocks;
pub(crate) use launch::{is_login_folder, not_login_folder};

use crate::Node;

pub(crate) struct Antigravity {
    /// The user's environment, as every host is started with.
    environment: Vec<(OsString, OsString)>,
    live: Mutex<HashMap<ResidentId, Arc<Conversation>>>,
    /// Processes let go that have not exited yet: the next of the same
    /// conversation starts once its last is gone.
    closing: Mutex<HashMap<ResidentId, Arc<Conversation>>>,
    /// One start, opening or letting go of a conversation's process at a
    /// time.
    starting: Mutex<HashMap<ResidentId, Arc<tokio::sync::Mutex<()>>>>,
    /// The sign-ins waiting for their code (`sign_in`).
    sign_ins: sign_in::SignIns,
    readings: Mutex<limits::Readings>,
}

impl Antigravity {
    pub(crate) fn new(environment: Vec<(OsString, OsString)>) -> Self {
        Self {
            environment,
            live: Mutex::default(),
            closing: Mutex::default(),
            starting: Mutex::default(),
            sign_ins: sign_in::SignIns::default(),
            readings: Mutex::default(),
        }
    }

    /// The conversation's process, while it runs.
    pub(crate) fn live(&self, id: &ResidentId) -> Option<Arc<Conversation>> {
        self.live.lock().get(id).filter(|conversation| conversation.gone().is_none()).cloned()
    }

    /// The turn its process runs now.
    pub(crate) fn running_turn(&self, id: &ResidentId) -> Option<String> {
        self.live(id).and_then(|conversation| conversation.running_turn())
    }

    pub(crate) fn starting(&self, id: &ResidentId) -> Arc<tokio::sync::Mutex<()>> {
        self.starting.lock().entry(id.clone()).or_default().clone()
    }
}

/// The conversation's process, started and its session taken up where it
/// does not run.
pub(crate) async fn wake(node: &Arc<Node>, about: &About) -> Result<Arc<Conversation>, Failure> {
    if let Some(conversation) = node.antigravity.live(&about.id) {
        return Ok(conversation);
    }
    let session = about.session.clone().ok_or_else(|| Failure::new("the Antigravity session is unknown"))?;
    let starting = node.antigravity.starting(&about.id);
    let _starting = starting.lock().await;
    if let Some(conversation) = node.antigravity.live(&about.id) {
        return Ok(conversation);
    }
    let mut spec = spec::read(node, &about.id)?;
    gone_before(node, &about.id).await;
    let (conversation, events) =
        launch::start(node, &about.id, &about.acting, &about.mcp_off, about.home.as_deref(), &spec.cwd).await?;
    conversation.knows_title(node.residents.now(&about.id).and_then(|now| now.title));
    // Antigravity takes the session up with the instructions given now: its
    // context as it stands goes with them, and is what it holds from then on.
    let town = node.residents.about(&about.id).and_then(|(_, town)| town);
    let (instructions, heard) =
        match crate::colleagues::instructions_again(node, &about.id, town.as_ref(), &spec.instructions).await {
            Ok(told) => told,
            Err(failure) => {
                conversation.kill();
                return Err(failure);
            }
        };
    let Some(meta) = fastctx_hosts::acp::antigravity::session_meta(conversation.greeting(), &instructions) else {
        conversation.kill();
        return Err(untold(&conversation));
    };
    if let Err(error) = conversation.take_up(&session, &spec.cwd, Some(meta), false).await {
        conversation.kill();
        let failure = Failure::new(format!("Antigravity did not take up its session {session}: {error}"));
        return Err(sign_in::or_signed_out(node, &conversation, about.home.as_deref(), failure));
    }
    match crate::context::instructed(node, &about.id, &heard).await {
        Ok(()) => node.residents.set_instructed(&about.id, heard),
        Err(error) => node.log.line(format_args!("noting what {} was told as it woke: {error}", about.id)),
    }
    // What was chosen for it through the World stands over what the session
    // came back with; a choice it no longer takes gives way to what it runs.
    let mut gave_way = false;
    for (option, chosen) in [("model", &mut spec.model), ("thought_level", &mut spec.effort), ("mode", &mut spec.mode)]
    {
        let Some(wanted) = chosen.clone() else { continue };
        let current = fastctx_hosts::acp::selected(&conversation.options(), option);
        if current.as_ref().and_then(|value| value.as_str()) == Some(wanted.as_str()) {
            continue;
        }
        let options = conversation.options();
        let key = preferences::identifier(&options, option);
        if let Err(error) = conversation.set_option(key, json!(wanted)).await {
            node.log.line(format_args!("setting {option} {wanted} on {}'s Antigravity session: {error}", about.id));
            *chosen = fastctx_hosts::acp::selected(&conversation.options(), option)
                .and_then(|value| value.as_str().map(str::to_string));
            gave_way = true;
        }
    }
    if gave_way
        && let Err(failure) = spec::update(node, &about.id, |kept| {
            kept.model = spec.model.clone();
            kept.effort = spec.effort.clone();
            kept.mode = spec.mode.clone();
        })
    {
        node.log.line(format_args!("keeping what {}'s Antigravity session runs on: {}", about.id, failure.message));
    }
    if let Some(dir) = login_dir(about) {
        models::remember(node, &dir, &conversation.options());
    }
    adopt(node, &about.id, conversation.clone(), events);
    Ok(conversation)
}

/// Why a conversation is not held by an Antigravity that takes no addition
/// to its system prompt: the World could not tell it who it is.
pub(crate) fn untold(conversation: &Conversation) -> Failure {
    Failure::not_run(format!(
        "Antigravity {} takes no addition to its system prompt, so the World cannot tell it who it is; update it with `agy update`",
        conversation.version().unwrap_or_default()
    ))
}

/// Holds `conversation` as `id`'s, applying what it tells.
fn adopt(
    node: &Arc<Node>,
    id: &ResidentId,
    conversation: Arc<Conversation>,
    events: tokio::sync::mpsc::UnboundedReceiver<fastctx_hosts::acp::Event>,
) {
    if let Some(earlier) = node.antigravity.live.lock().insert(id.clone(), conversation.clone()) {
        node.antigravity.closing.lock().insert(id.clone(), earlier.clone());
        earlier.close();
    }
    events::listen(node.clone(), id.clone(), conversation, events);
}

/// How long a process let go may take to exit before the next of its
/// conversation starts without it.
const EXIT_TAKES: std::time::Duration = std::time::Duration::from_secs(10);

/// Waits for the process `id` let go last to exit, ending it past
/// `EXIT_TAKES`: two processes never hold one session.
async fn gone_before(node: &Node, id: &ResidentId) {
    let Some(closing) = node.antigravity.closing.lock().get(id).cloned() else { return };
    let since = std::time::Instant::now();
    while closing.gone().is_none() {
        if since.elapsed() > EXIT_TAKES {
            closing.kill();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let mut kept = node.antigravity.closing.lock();
    if kept.get(id).is_some_and(|held| Arc::ptr_eq(held, &closing)) {
        kept.remove(id);
    }
}

/// Asks `id`'s process to stop `turn`: whether that turn runs there. Its end
/// comes as the turn's prompts answer `cancelled`.
pub(crate) fn stop(node: &Node, id: &ResidentId, turn: &str) -> Result<bool, Failure> {
    let Some(conversation) = node.antigravity.live(id) else { return Ok(false) };
    match conversation.cancel(turn) {
        Ok(false) => return Ok(false),
        Ok(true) => {}
        // Not told, it is ended with its process at once.
        Err(error) => {
            node.log.line(format_args!("asking {id}'s Antigravity to stop {turn}: {error}; its process ends"));
            conversation.kill_turn(turn);
            return Ok(true);
        }
    }
    // A turn its process does not end once asked is ended with the process.
    let (stopping, turn) = (conversation, turn.to_string());
    fastctx_platform::task::spawn(async move {
        tokio::time::sleep(STOP_TAKES).await;
        stopping.kill_turn(&turn);
    });
    Ok(true)
}

/// How long a turn asked to stop may take to end before its process is.
const STOP_TAKES: std::time::Duration = std::time::Duration::from_secs(20);

/// The login folder of `about`: its own, or the default one.
fn login_dir(about: &About) -> Option<std::path::PathBuf> {
    about.home.clone().or_else(|| fastctx_platform::user_home().ok().map(|home| home.join(".gemini")))
}

/// Lets go of `id`'s process: it ends its session as its input closes.
/// What it offered last is kept for its menus meanwhile.
pub(crate) fn release(node: &Node, id: &ResidentId) {
    let Some(conversation) = node.antigravity.live.lock().remove(id) else { return };
    node.antigravity.closing.lock().insert(id.clone(), conversation.clone());
    let (options, commands) = (conversation.options(), conversation.commands());
    if !options.is_null()
        && let Err(failure) = spec::update(node, id, |kept| {
            kept.options = options;
            kept.commands = commands;
        })
    {
        node.log.line(format_args!("{}", failure.message));
    }
    conversation.close();
}

/// Lets go of `id`'s process for good, its conversation deleted.
pub(crate) fn forget(node: &Node, id: &ResidentId) {
    release(node, id);
    node.antigravity.starting.lock().remove(id);
}

/// A conversation that has done nothing yet.
fn idle(since: Timestamp) -> Now {
    Now {
        activity: Activity::Idle,
        since,
        turn: None,
        last_turn: None,
        owed: Default::default(),
        answering: Vec::new(),
        trouble: None,
        desk: false,
        desk_since: None,
        waiting_for_user: false,
        waiting_since: None,
        title: None,
        last_tool_at: None,
        first_words: None,
        last_said: None,
        last_compacted: false,
        last_end: None,
        latest_input: None,
        last_heard_user: None,
        asked: None,
        told: None,
    }
}
