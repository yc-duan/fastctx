//! Claude sessions, as the node hears them through the World's plugin
//! (`world-colleagues.md`, 话怎样送到居民眼前).
//!
//! The node writes the plugin into the World's directory when it starts.
//! Every session the plugin runs in has a directory under `<world>/claude`,
//! which the node watches. A session's registration pairs it with its
//! resident: the one the World started under its id, the one the session
//! it continues after a clear was, or a new resident for this session.
//! A call to the World's tools is known for its session by the proof the
//! mod wrote under the call's id before letting it through.
//! What it reports is read once it is paired, in the order it was written,
//! and goes to that resident; what waited for the resident goes to its mod.
//! What the World has for a paired session goes into its mod's inbox, and
//! the mod says which turn took it; a background session the World started
//! whose process the supervisor stopped is woken with it, and its next turn
//! takes it.
//!
//! Run with Claude Code 2.1.289.

mod aliases;
pub(crate) use aliases::{ExchangeBatch, of_resident as exchange_directories, resident_of_session};
pub(crate) mod assisting_place;
pub(crate) mod calls;
mod catalog;
pub(crate) mod channel;
pub(crate) mod claim_cleanup;
mod continuing;
pub(crate) mod control;
pub(crate) mod control_outcome;
mod copies;
mod fork;
mod fork_attachments;
mod fork_carried;
pub(crate) mod fork_history;
mod fork_ready;
mod fork_source;
pub(crate) mod garbage;
pub(crate) mod goal_compaction;
pub(crate) mod history;
pub(crate) mod hooks;
mod image_records;
pub(crate) mod isolation;
pub(crate) mod resume;
mod retire_command;
pub(crate) use image_records::paths as image_records;
mod image_flush;
pub(crate) use image_flush::wait_for_image;
pub(crate) mod colleague;
pub(crate) mod lifecycle;
mod listing;
pub mod management;
mod markers;
pub(crate) mod model_list;
mod oldest;
pub(crate) mod pairing;
mod plugin_check;
mod plugin_gone;
mod process;
mod queued;
mod receipts;
mod rewind;
mod settle;
mod startup;
mod thoughts;
mod titles;
pub(crate) mod tool_results;
pub(crate) mod turn_facts;
mod wake_command;
mod wake_once;
pub(crate) mod wake_store;
mod wake_words;
pub(crate) use wake_once::in_flight as wake_in_flight;
pub(crate) use wake_once::register;
pub(crate) use wake_words::wake;

use fastctx_platform::sync::Mutex;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fastctx_hands::told;
use fastctx_hosts::claude::{self, background, exchange};
use fastctx_types::ipc::Failure;
use fastctx_types::layout::ConversationDir;
use fastctx_types::residents::{About, Activity, Host, Landed, Notice, Now, Origin, Pending, PendingState};
use fastctx_types::session::{Happened, Speaker};
use fastctx_types::{AgentName, MachineName, ResidentId, TownName};
use jiff::Timestamp;
use tokio::sync::mpsc;

use crate::Node;

pub struct Claude {
    title_files: titles::Files,
    thoughts: thoughts::Thoughts,
    state: Mutex<State>,
    bridge: control::Bridge,
    delivering: crate::leases::Registry<ResidentId, fastctx_platform::doing::Mutex<()>>,
    reading: crate::leases::Registry<String, fastctx_platform::doing::Mutex<()>>,
    startup_listings: startup::Listings,
    changed: tokio::sync::Notify,
    /// Held to read while the World starts a session and learns its id;
    /// to write, while a mod registration is assigned to a resident.
    pub births: crate::ranked::Births,
    /// Excluded host copies and their cleanup gates.
    copies: copies::Copies,
    launches: crate::leases::Registry<ResidentId, ()>,
    /// The user's words handed to each resident's session as the user's,
    /// until Claude Code reports keeping them (`said_by_world`).
    handed: Mutex<HashMap<ResidentId, Vec<String>>>,
    /// The Claude Code last found new enough to start sessions in.
    checked: oldest::Checked,
    /// Sessions whose turn is being settled from Claude Code's own facts.
    settling: Mutex<HashSet<String>>,
    /// The session directories being looked at, each with whether it
    /// changed again meanwhile; and room for how many are looked at at once.
    looking: Mutex<HashMap<PathBuf, bool>>,
    looks: Arc<tokio::sync::Semaphore>,
    /// Each session's receipts, as far as this run of the node has read and
    /// settled them.
    receipts: receipts::Receipts,
    /// How far each session is from having its applied markers compacted.
    markers: markers::Markers,
    /// The loopback channel its sessions' mods reach this node by, once it
    /// listens (`channel`).
    channel: std::sync::OnceLock<Arc<channel::Channel>>,
    /// Which conversation each session's directory names.
    aliases: aliases::Aliases,
}

/// How many sessions' reports are read and applied at once.
const LOOKS: usize = 8;

struct State {
    sessions: HashMap<String, Session>,
    starting: HashSet<ResidentId>,
    /// Resident to the session it is.
    paired: crate::residents::cache::Index,
    observed: HashSet<fastctx_types::ProcessIdentity>,
    /// The last record each session's mod saw Claude Code keep, in this run
    /// of the node: what its file must hold before it is read as whole.
    stored: crate::residents::cache::Index,
    /// The residents a session was found to be under the births gate and
    /// is being written as, outside it: until then a launch's failure is
    /// not declared for them (`startup`).
    pairing: HashMap<ResidentId, usize>,
}

struct Session {
    files: exchange::Harvest,
    registration: exchange::Registration,
    resident: Option<ResidentId>,
}

impl Claude {
    pub fn new() -> Self {
        Self {
            title_files: Default::default(),
            thoughts: Default::default(),
            state: Mutex::new(State {
                sessions: HashMap::new(),
                starting: HashSet::new(),
                observed: HashSet::new(),
                paired: crate::residents::cache::Index::default(),
                stored: crate::residents::cache::Index::default(),
                pairing: HashMap::new(),
            }),
            bridge: Default::default(),
            channel: Default::default(),
            births: Default::default(),
            copies: Default::default(),
            launches: Default::default(),
            delivering: Default::default(),
            reading: Default::default(),
            startup_listings: Default::default(),
            changed: Default::default(),
            handed: Default::default(),
            checked: Default::default(),
            settling: Default::default(),
            looking: Default::default(),
            looks: Arc::new(tokio::sync::Semaphore::new(LOOKS)),
            receipts: Default::default(),
            markers: Default::default(),
            aliases: Default::default(),
        }
    }

    /// The user's words `text` go to `resident`'s session as the user's.
    fn handing(&self, resident: &ResidentId, text: &str) {
        self.handed.lock().entry(resident.clone()).or_default().push(text.to_string());
    }

    /// Takes back words `handing` told of that were not handed after all.
    fn unhanding(&self, resident: &ResidentId, text: &str) {
        let mut handed = self.handed.lock();
        if let Some(texts) = handed.get_mut(resident) {
            if let Some(at) = texts.iter().rposition(|handed| handed == text) {
                texts.remove(at);
            }
            if texts.is_empty() {
                handed.remove(resident);
            }
        }
    }

    /// Whether the user's message `text` Claude Code reports keeping in
    /// `resident`'s session is words the World handed it as the user's. The
    /// World shows those as it heard them, so the host's own record of them
    /// is the same words a second time; each handing answers one report.
    /// Words still in the inbox count too, as after the node restarted
    /// between handing them and the report.
    pub(crate) fn said_by_world(&self, directory: &ConversationDir, resident: &ResidentId, text: &str) -> bool {
        {
            let mut handed = self.handed.lock();
            if let Some(words) = handed.get_mut(resident)
                && let Some(at) = words.iter().position(|words| words == text)
            {
                words.remove(at);
                if words.is_empty() {
                    handed.remove(resident);
                }
                return true;
            }
        }
        crate::inbox::any(directory, |pending| {
            matches!(pending.state, PendingState::Handed | PendingState::Waking)
                && matches!(words(&pending.delivery.notice, None), (words, true) if words == text)
        })
        .unwrap_or(false)
    }
}

/// Writes the plugin and starts watching the sessions.
pub fn start(node: &Arc<Node>) -> std::io::Result<()> {
    claude::control::write(&node.world.path().join("claude-controller.json"), &fastctx_platform::current_identity()?)?;
    // Mods that cannot reach it go on with the files alone.
    if let Err(error) = channel::start(node) {
        node.log.line(format_args!("the Claude sessions' loopback channel did not start: {error}"));
    }
    calls::sweep(node);
    let plugin = claude::write_plugin(node.world.path())?;
    let checking = node.clone();
    plugin_gone::began();
    fastctx_platform::task::spawn_blocking(move || plugin_check::run(&checking, &plugin));
    let sessions = exchange::sessions(node.world.path());
    fastctx_platform::ensure_private_dir(&sessions)?;
    let (changed, changes) = mpsc::unbounded_channel::<PathBuf>();
    let root = sessions.clone();
    let seen = crate::file_events::named(&sessions)?;
    let conversations = node.world.conversations();
    fastctx_platform::ensure_private_dir(&conversations)?;
    let homes = crate::file_events::named(&conversations)?;
    let mut watcher = fastctx_watch::Watcher::new(move |event: notify::Result<notify::Event>| {
        match event {
            Ok(event) if !crate::file_events::changes(&event) => {}
            Ok(event) if !event.need_rescan() => {
                let removed = matches!(event.kind, notify::EventKind::Remove(_));
                for path in event.paths {
                    // The session's directory: the first name under the root.
                    if let Ok(rest) = path.strip_prefix(&seen)
                        && let Some(first) = rest.components().next()
                    {
                        let mut within = rest.iter();
                        within.next();
                        if !own_write(within.next(), removed) {
                            let _ = changed.send(root.join(first));
                        }
                    } else if let Ok(rest) = path.strip_prefix(&homes) {
                        let mut parts = rest.iter();
                        if parts.next().is_some()
                            && parts.next().is_some_and(|name| name == "claude")
                            && let Some(session) = parts.next()
                            && !own_write(parts.next(), removed)
                        {
                            let _ = changed.send(root.join(session));
                        }
                    }
                }
            }
            // Something was missed, as when the system's queue overflowed:
            // every session is looked at again.
            _ => {
                let _ = changed.send(root.clone());
            }
        }
    });
    watcher.watch(&sessions, notify::RecursiveMode::Recursive).map_err(std::io::Error::other)?;
    // A conversation's own folder holds its jobs' scratch, where a build can
    // make thousands of directories: only its Claude sessions are gone into.
    watcher
        .watch_within(&conversations, |relative| {
            let mut parts = relative.components();
            parts.next();
            parts.next().is_none_or(|part| part.as_os_str() == "claude")
        })
        .map_err(std::io::Error::other)?;
    let node = node.clone();
    let changes = fastctx_platform::lasting::Carried::new(changes);
    fastctx_platform::lasting::spawn(move || {
        // Kept for as long as the node watches.
        let _watching = &watcher;
        let (node, sessions, changes) = (node.clone(), sessions.clone(), changes.clone());
        async move {
            let mut changes = changes.hold().await;
            look_all(&node, &sessions).await;
            let mut retry = tokio::time::interval(std::time::Duration::from_secs(300));
            retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            retry.tick().await;
            loop {
                let first = tokio::select! {
                    first = changes.recv() => match first {
                        Some(first) => first,
                        None => break,
                    },
                    // Only sessions whose host is not watched as a process are
                    // looked at for it: the others are heard of when it ends.
                    _ = retry.tick() => {
                        for session in unwatched(&node) {
                            look_soon(&node, sessions.join(session));
                        }
                        continue;
                    }
                };
                let mut directories = HashSet::from([first]);
                while let Ok(more) = changes.try_recv() {
                    directories.insert(more);
                }
                // Each session is looked at beside the others: one waiting on
                // its speech, as while its host is being woken, holds no other's
                // reports back.
                for directory in directories {
                    if directory == sessions {
                        for directory in session_directories(&node, &sessions) {
                            look_soon(&node, directory);
                        }
                    } else {
                        look_soon(&node, directory);
                    }
                }
            }
        }
    });
    Ok(())
}

/// The sessions registered without a host process to watch, whose end is
/// noticed only by looking.
fn unwatched(node: &Node) -> Vec<String> {
    let state = node.claude.state.lock();
    state
        .sessions
        .iter()
        .filter(|(_, entry)| entry.registration.process.is_none())
        .map(|(session, _)| session.clone())
        .collect()
}

/// How many batches of file reports one look takes before it lets the other
/// sessions have their turn.
const HARVESTS: usize = 4;

/// How long after a look that left something over the session is looked
/// at again: twice as long each time, from `AGAIN_FIRST` to `AGAIN_LAST`.
const AGAIN_FIRST: std::time::Duration = std::time::Duration::from_secs(5);
const AGAIN_LAST: std::time::Duration = std::time::Duration::from_secs(300);

/// Whether a change in a session's directory, under its name `within`, is
/// the node's own and leaves nothing new to look at: the markers of what it
/// applied, the channel and policy it wrote, and what it took away of the
/// mod's files once applied. Each such write would otherwise set off a look,
/// whose writes set off the next.
fn own_write(within: Option<&std::ffi::OsStr>, removed: bool) -> bool {
    let Some(name) = within.and_then(|name| name.to_str()) else { return false };
    matches!(name, "applied" | "applied.json" | "channel.json" | "policy.json")
        || (removed && matches!(name, "events" | "accounting"))
}

/// Looks at one session's directory soon, beside the others but never twice
/// at once: a change while it is looked at has it looked at again after,
/// and a look that left something over is tried again later on its own.
fn look_soon(node: &Arc<Node>, directory: PathBuf) {
    {
        let mut looking = node.claude.looking.lock();
        if let Some(again) = looking.get_mut(&directory) {
            *again = true;
            return;
        }
        looking.insert(directory.clone(), false);
    }
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (node, directory) = (node.clone(), directory.clone());
        async move {
            let mut wait = AGAIN_FIRST;
            loop {
                let settled = {
                    let _room = node.claude.looks.clone().acquire_owned().await;
                    look_alone(&node, directory.clone(), true).await
                };
                {
                    let mut looking = node.claude.looking.lock();
                    match looking.get_mut(&directory) {
                        Some(again) if *again && settled => {
                            *again = false;
                            wait = AGAIN_FIRST;
                            continue;
                        }
                        // A look that left something over waits out its time even
                        // when the session wrote meanwhile, as a live one keeps
                        // doing: what it wrote is looked at after. Looking again at
                        // once, while its records cannot be read yet (as they are
                        // moved in), only failed again, many times a second.
                        Some(again) if *again => *again = false,
                        _ if !settled => {}
                        _ => {
                            looking.remove(&directory);
                            if looking.is_empty() {
                                *looking = HashMap::new();
                            }
                            return;
                        }
                    }
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(AGAIN_LAST);
            }
        }
    });
}

/// Looks at one session's directory in a task of its own: whatever goes
/// wrong with one session stays with it, and the watching goes on. Whether
/// it took everything the session left.
async fn look_alone(node: &Arc<Node>, directory: PathBuf, background: bool) -> bool {
    let (looking, path) = (node.clone(), directory.clone());
    match fastctx_platform::task::spawn(async move { look_session(&looking, &path, background).await }).await {
        Ok(settled) => settled,
        Err(error) => {
            node.log.line(format_args!("looking at the Claude session {}: {error}", directory.display()));
            false
        }
    }
}

/// Held while what one session reported is read and applied.
pub(crate) fn reading(node: &Node, session: &str) -> crate::leases::Lease<String, fastctx_platform::doing::Mutex<()>> {
    node.claude.reading.get_or_insert_with(&session.to_string(), || crate::ranked::reading(session))
}

pub async fn replay(node: &Arc<Node>) {
    let directory = exchange::sessions(node.world.path());
    let (recovering, sessions) = (node.clone(), directory.clone());
    fastctx_platform::task::blocking(move || {
        let Ok(entries) = fastctx_platform::disk::read_dir(&sessions) else { return };
        for entry in entries {
            let result = entry.and_then(|entry| exchange::recover_readable(&entry.path()));
            match result {
                Ok(0) => {}
                Ok(count) => {
                    recovering.log.line(format_args!("recovered {count} Claude reports the current decoder can read"))
                }
                Err(error) => recovering.log.line(format_args!("reconsidering retained Claude reports: {error}")),
            }
        }
    })
    .await;
    look_all(node, &directory).await;
}

pub(crate) async fn replay_session(node: &Arc<Node>, session: &str) {
    let sessions = exchange::sessions(node.world.path());
    let directories = if session.len() == 8 {
        // A launch interrupted before registration kept only Claude's short id.
        // Replay its full registration before judging whether its turn survived.
        session_directories(node, &sessions)
            .into_iter()
            .filter(|path| {
                path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(session))
            })
            .collect()
    } else {
        vec![sessions.join(session)]
    };
    for directory in directories {
        match exchange::recover_readable(&directory) {
            Ok(0) => {}
            Ok(count) => node.log.line(format_args!("recovered {count} Claude reports the current decoder can read")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => node.log.line(format_args!("reconsidering retained Claude reports: {error}")),
        }
        look_alone(node, directory, false).await;
    }
}

pub(crate) fn recover_startups(node: &Arc<Node>, record: &crate::residents::OnRecord) {
    fork_ready::recover(node, std::slice::from_ref(record));
    startup::recover(node, std::slice::from_ref(record));
}

/// Publishes what the session's mod waits for before its system prompt and
/// its first model request: its model and effort.
/// It is published as soon as the session is identified, transcript or not:
/// Claude Code may build the system prompt before the session-start hook
/// that reports where the transcript is, so waiting for that would hold the
/// first turn forever. The context fields come from the transcript when one
/// is known; the mod's rewind and fork read the transcript themselves.
async fn policy(node: &Arc<Node>, resident: &ResidentId, directory: &Path) -> std::io::Result<()> {
    let (working, id, path) = (node.clone(), resident.clone(), directory.to_path_buf());
    let bytes = fastctx_platform::task::spawn_blocking(move || prepare_policy(&working, &id, &path))
        .await
        .map_err(std::io::Error::other)??;
    let Some(bytes) = bytes else { return Ok(()) };
    crate::goals::holding::registered(node, resident, directory)
        .await
        .map_err(|error| std::io::Error::other(error.message))?;
    let path = directory.join("policy.json");
    fastctx_platform::task::spawn_blocking(move || {
        fastctx_platform::publish(&path, &bytes, fastctx_platform::Permissions::Private)
    })
    .await
    .map_err(std::io::Error::other)?
}
fn prepare_policy(node: &Node, resident: &ResidentId, directory: &Path) -> std::io::Result<Option<Vec<u8>>> {
    node.residents.about(resident).ok_or_else(|| std::io::Error::other("unknown Claude resident"))?;
    let path = directory.join("policy.json");
    let registration =
        exchange::registration(directory)?.ok_or_else(|| std::io::Error::other("Claude registration is incomplete"))?;
    // Published for this activation already: nothing it is made of is read.
    if let Some(prior) = claude::control::read::<serde_json::Value>(&path)?
        && prior["instance"] == serde_json::to_value(&registration.instance).map_err(std::io::Error::other)?
    {
        return Ok(None);
    }
    let options = crate::session_options::read(node, resident).map_err(|error| std::io::Error::other(error.message))?;
    let transcript = exchange::transcript(directory)?;
    let mut last_uuid = None;
    let mut context_tail = None;
    let mut context_uuids = None;
    if let Some(transcript) = transcript {
        // Only the context the session holds: its record from the last
        // compaction on (`transcript::read_context`).
        let mut interrupted = 0;
        loop {
            match claude::transcript::read_context(&transcript, &[]) {
                Ok(read) => {
                    last_uuid = read.context_uuids.last().cloned();
                    context_tail = read.context_tail;
                    if read.context_uuids.len() < 4096 {
                        context_uuids = Some(read.context_uuids)
                    }
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                // Rewritten as it was read: read again once the rewriting
                // has had a moment.
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                    interrupted += 1;
                    std::thread::sleep(std::time::Duration::from_millis(100) * interrupted.min(10));
                }
                Err(error) => return Err(error),
            }
        }
    }
    let value = serde_json::json!({"instance": registration.instance, "model": options.model,
        "effort": options.reasoning_effort, "last_uuid": last_uuid, "context_uuids":context_uuids, "context_tail":context_tail});
    let bytes = serde_json::to_vec(&value).map_err(std::io::Error::other)?;
    Ok(Some(bytes))
}

async fn look_all(node: &Arc<Node>, sessions: &Path) {
    let directories = {
        let (looking, sessions) = (node.clone(), sessions.to_path_buf());
        fastctx_platform::task::blocking(move || session_directories(&looking, &sessions)).await
    };
    for directory in directories {
        look_alone(node, directory, false).await;
    }
}

/// The sessions' directories under `sessions`.
fn session_directories(node: &Node, sessions: &Path) -> Vec<PathBuf> {
    let entries = match fastctx_platform::disk::read_dir(sessions) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            node.log.line(format_args!("looking at the Claude sessions: {error}"));
            return Vec::new();
        }
    };
    let mut directories = Vec::new();
    for entry in entries {
        let directory = entry.and_then(|entry| {
            let path = entry.path();
            fastctx_platform::disk::metadata(&path).map(|metadata| metadata.is_dir().then_some(path))
        });
        match directory {
            Ok(Some(directory)) => directories.push(directory),
            Ok(None) => {}
            Err(error) => node.log.line(format_args!("listing a Claude session; will retry: {error}")),
        }
    }
    directories
}

/// Applies a session's reports in order, as harvested from its files or
/// handed over on the loopback channel (`channel`); the caller holds the
/// session's `reading` lock. What they changed reaches the disk once,
/// before they are let go of and their markers written. The names applied,
/// a prefix of the reports, and whether all went in. `filed`: whether the
/// mod may have written them to its files too (`exchange::acknowledge`).
async fn apply(
    node: &Arc<Node>,
    resident: &ResidentId,
    session: &str,
    directory: &Path,
    reported: Vec<exchange::Report>,
    filed: bool,
) -> (Vec<String>, bool) {
    let (mut acknowledged, mut floor) = (0_u32, None::<String>);
    let mut applied_reports = Vec::new();
    let mut failed = false;
    // A turn ended stopped: what a mod of an earlier version holds behind the
    // stop goes once it reads the stop let go of, which it does only when it
    // looks again.
    let mut stopped = false;
    for report in reported {
        let declared = report.floor.clone();
        let applied = async {
            for reported in report.events {
                match reported {
                    exchange::Reported::Uncertain { ids, text } => {
                        let Some(speaking) = node.residents.speaking(resident) else { return Ok(()) };
                        let _speaking = speaking.lock().await;
                        uncertain_inputs(node, resident, session, Some(&ids), text, None).await?;
                    }
                    exchange::Reported::Happened(event, activation) => {
                        stopped |= matches!(&event.happened, Happened::TurnEnded { end, .. }
                            if end.how == fastctx_types::session::TurnHow::Interrupted);
                        if let Happened::TurnStarted { turn } = &event.happened {
                            taken(node, resident, session, turn, &[], |pending| {
                                startup::takes_wake(node, resident, session, event.at, activation.as_deref(), pending)
                            })
                            .await?;
                        }
                        let current = node
                            .residents
                            .about(resident)
                            .is_some_and(|(about, _)| about.session.as_deref() == Some(session));
                        if !current && matches!(event.happened, Happened::TurnStarted { .. } | Happened::Health { .. })
                        {
                            let directory = node.world.conversation(resident);
                            let key = match &event.happened {
                                Happened::TurnStarted { turn } => format!("started:{turn}"),
                                _ => serde_json::to_string(&event).map_err(std::io::Error::other)?,
                            };
                            if crate::delivery::event(&directory, &key, &event)? {
                                node.watchers.publish(resident, &event);
                            }
                        } else {
                            crate::turns::apply(node, resident, event).await?;
                        }
                    }
                    exchange::Reported::Handed { ids, turn } => {
                        if turn.is_empty() {
                            return Err(std::io::Error::other(
                                "the mod handed words over without identifying their turn",
                            ));
                        }
                        crate::inbox::reclaim(&node.world.conversation(resident), &ids)?;
                        taken(node, resident, session, &turn, &ids, |pending| {
                            Ok(ids.iter().any(|id| id == pending.delivery.id.as_str()))
                        })
                        .await?;
                        // They went in at the boundary the mod handed them over at.
                        let here = fastctx_types::Address { machine: node.machine(), resident: resident.clone() };
                        node.words.gone_in(&here, ids.iter().map(String::as_str));
                        // A lab kill point (plan 3-6): taken, its receipt not written here.
                        fastctx_platform::lab::die_at("words-receipt", "");
                        exchange::acknowledge_handover(directory, &ids, &turn)?;
                    }
                    exchange::Reported::Replaced { ids } => {
                        // Told again before they went in: they never will.
                        let here = fastctx_types::Address { machine: node.machine(), resident: resident.clone() };
                        node.words.gone_in(&here, ids.iter().map(String::as_str));
                        let (working, conversation) = (node.clone(), node.world.conversation(resident));
                        let settled = ids.clone();
                        fastctx_platform::task::spawn_blocking(move || -> std::io::Result<()> {
                            for id in settled {
                                if let Ok(id) = fastctx_types::NoticeId::try_from(id.as_str()) {
                                    crate::inbox::settle(&working, &conversation, &id)?;
                                }
                            }
                            Ok(())
                        })
                        .await
                        .map_err(std::io::Error::other)??;
                        // Their proof stays beside the session as a handover's
                        // does, a turn named by none: a mod made again does not
                        // hand them over, whatever receipt of its own it lost.
                        exchange::acknowledge_handover(directory, &ids, "")?;
                    }
                    exchange::Reported::Stored { uuid } => {
                        node.claude.state.lock().stored.insert(session.to_string(), uuid);
                    }
                    exchange::Reported::Thought { uuid, turn, item } => match exchange::transcript(directory)? {
                        Some(path) => {
                            let claim = thoughts::Claim { resident: resident.clone(), turn, item };
                            if let Some(ready) = node.claude.thoughts.claim(&path, uuid, claim) {
                                thoughts::show(node, ready).await?;
                            }
                        }
                        None => node
                            .log
                            .line(format_args!("{session} ended thinking in a record whose file its mod never named")),
                    },
                    exchange::Reported::Ended { reason, instance } => {
                        let current = node
                            .claude
                            .state
                            .lock()
                            .sessions
                            .get(session)
                            .is_some_and(|entry| instance.is_none() || entry.registration.instance == instance);
                        if current {
                            ended(node, resident, session, reason, instance).await?;
                        }
                    }
                }
            }
            Ok::<(), std::io::Error>(())
        }
        .await;
        if let Err(error) = applied {
            node.log.line(format_args!(
                "applying {} from {session}: {error}; the report remains for recovery",
                report.name
            ));
            failed = true;
            break;
        }
        applied_reports.push(report.name);
        acknowledged += 1;
        if declared.as_ref().is_some_and(|declared| floor.as_ref().is_none_or(|known| declared > known)) {
            floor = declared;
        }
    }
    // What the reports changed went in without waiting for the disk, and is
    // told live already; it reaches the disk once here, before the mod's
    // files of it go.
    if !applied_reports.is_empty() {
        let (conversation, session_directory) = (node.world.conversation(resident), directory.to_path_buf());
        let acknowledging_names = applied_reports.clone();
        let acknowledging = fastctx_platform::task::spawn_blocking(move || -> std::io::Result<()> {
            crate::records::settle(&conversation)?;
            for name in &acknowledging_names {
                exchange::acknowledge(&session_directory, name, filed)?;
            }
            Ok(())
        })
        .await;
        match acknowledging {
            Ok(Ok(())) => {
                if stopped {
                    channel::wake(node, session);
                }
            }
            Ok(Err(error)) => {
                node.log.line(format_args!("letting go of what {session} reported: {error}; it remains for recovery"));
                return (Vec::new(), false);
            }
            Err(_) => return (Vec::new(), false),
        }
    }
    if acknowledged > 0
        && let Some(before) = node.claude.markers.applied(session, acknowledged, floor)
    {
        let compacting = directory.to_path_buf();
        let compacted = fastctx_platform::task::spawn_blocking(move || {
            exchange::compact_applied(&compacting, exchange::Vouched::Before(&before))
        })
        .await;
        if let Ok(Err(error)) = compacted {
            node.log.line(format_args!("letting go of the markers of what {session} reported: {error}"));
        }
    }
    (applied_reports, !failed)
}

/// Held by the session reader across one page, never across an error.
/// Only names are saved. Each report and its prerequisites are read anew.
fn file_cursor(node: &Node, session: &str) -> exchange::Harvest {
    node.claude.state.lock().sessions.get_mut(session).map(|entry| std::mem::take(&mut entry.files)).unwrap_or_default()
}

fn keep_cursor(node: &Node, session: &str, files: exchange::Harvest) {
    if files.pending()
        && let Some(entry) = node.claude.state.lock().sessions.get_mut(session)
    {
        entry.files = files;
    }
}

/// Reports a session's mod handed over on the loopback channel, applied as
/// its report files would be (`apply`), in order, under the session's
/// `reading` lock, a report waiting on one not yet applied stopping them.
/// The names applied, a prefix; an error when the session is no one's here.
pub(crate) async fn receive(
    node: &Arc<Node>,
    session: &str,
    reports: Vec<(String, serde_json::Value)>,
) -> std::io::Result<Vec<String>> {
    let directory = exchange::sessions(node.world.path()).join(session);
    let whose =
        |node: &Arc<Node>| node.claude.state.lock().sessions.get(session).and_then(|entry| entry.resident.clone());
    // A session's first reports can come before the node has read its
    // registration: a look reads it.
    let resident = match whose(node) {
        Some(resident) => resident,
        None => {
            look(node, &directory).await;
            whose(node).ok_or_else(|| std::io::Error::other("the session is not known here yet"))?
        }
    };
    let reading = reading(node, session);
    let _reading = reading.lock().await;
    if !node.residents.knows(&resident) || node.residents.deleted_session(session).is_some() {
        return Err(std::io::Error::other("the session's conversation is gone"));
    }
    // What the mod wrote to files before it handed these over goes in first,
    // as it would have: its accounting receipts, which only go to files, and
    // reports written while the channel was not reached.
    // A session whose files held nothing when last read, and neither of
    // whose directories changed since, is not read through again: that is
    // most hand-overs, a few milliseconds apart while a reply streams.
    let harvested = {
        let (directory, node, session) = (directory.clone(), node.clone(), session.to_string());
        fastctx_platform::task::spawn_blocking(move || {
            // A directory that is not there was last changed never; one
            // whose time cannot be read is not known to be unchanged.
            let changed = |name: &str| match fastctx_platform::disk::metadata(directory.join(name)) {
                Ok(meta) => meta.modified().map(Some).ok(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(None),
                Err(_) => None,
            };
            let now = changed("events").zip(changed("accounting"));
            let quiet = now.is_some_and(|now| node.claude.markers.quiet(&session, now));
            let mut files = file_cursor(&node, &session);
            let written = files.pending() || !quiet && exchange::written(&directory)?;
            if !quiet {
                node.claude.markers.note_quiet(&session, now.filter(|_| !written));
            }
            let harvested = if written { files.page(&directory)? } else { (Vec::new(), Vec::new(), false) };
            Ok::<_, std::io::Error>((written, harvested, files))
        })
        .await
        .map_err(std::io::Error::other)?
    };
    let (written, (filed, problems, more), files) = harvested?;
    for problem in problems {
        node.log.line(problem);
    }
    if !filed.is_empty() {
        if !apply(node, &resident, session, &directory, filed, true).await.1 {
            return Err(std::io::Error::other("what the session wrote before could not all be applied"));
        }
        // A file report waiting for one just applied is taken by a look,
        // which takes batches until none is left (`look`).
        if !more {
            look_soon(node, directory.clone());
        }
    }
    if more {
        keep_cursor(node, session, files);
        look_soon(node, directory.clone());
        return Ok(Vec::new());
    }
    let at = Timestamp::now();
    let mut reported: Vec<exchange::Report> = Vec::new();
    // Handed over and also written to a file, as a hand-over a stop cut
    // short leaves it, a report is applied once: the file came first.
    let mut already = Vec::new();
    for (name, value) in reports {
        if exchange::was_applied(&directory, &name)? {
            already.push(name);
            continue;
        }
        let earlier = |named: &str| reported.iter().any(|report| report.name == named);
        match exchange::received(&directory, &name, value, at, &earlier) {
            Ok(report) => reported.push(report),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(error) if reported.is_empty() => return Err(error),
            Err(error) => {
                node.log.line(format_args!("taking {name} from {session}: {error}"));
                break;
            }
        }
    }
    // A report handed over has a copy in the files only where the mod wrote
    // some lately (a stop cut a hand-over short).
    let mut applied = apply(node, &resident, session, &directory, reported, written).await.0;
    applied.extend(already);
    Ok(applied)
}

/// Takes what the session `session` reported that is not taken yet, its
/// receipts among it: before what it was handed is settled otherwise.
/// Whether it took all of it.
pub(crate) async fn take_reports(node: &Arc<Node>, session: &str) -> bool {
    look(node, &exchange::sessions(node.world.path()).join(session)).await
}

/// Takes what is new in one session's directory; whether it took all of it,
/// or left something to be tried again.
async fn look(node: &Arc<Node>, directory: &Path) -> bool {
    look_session(node, directory, false).await
}

/// Watch notifications share a limited pool and can requeue a busy
/// directory. Recovery and termination callers need the whole prefix.
async fn look_session(node: &Arc<Node>, directory: &Path, background: bool) -> bool {
    let Some(session) = directory.file_name().and_then(|name| name.to_str()).map(str::to_string) else {
        return true;
    };
    let mut settled = true;
    let _doing = fastctx_platform::doing::doing(format!("reading the reports of Claude session {session}"));
    // A session of a conversation deleted here: what it still reports is
    // dropped, and it is taken for nothing new.
    if node.residents.deleted_session(&session).is_some() {
        return true;
    }
    match fastctx_platform::roles::in_place("reading Claude registration", || exchange::registration(directory)) {
        Ok(Some(registration)) if registration.session == session => hear(node, registration).await,
        Ok(Some(_)) => {
            node.log.line(format_args!("{} contains a registration for a different session", directory.display()));
            return true;
        }
        Ok(None) => return true,
        Err(error) => {
            node.log.line(format_args!("reading {}: {error}", directory.display()));
            return false;
        }
    }
    // What it reports stays where it is until it is someone's: a node that
    // stops before it knows whose loses none of it.
    let resident = node.claude.state.lock().sessions.get(&session).and_then(|entry| entry.resident.clone());
    let Some(resident) = resident else {
        let _births = node.claude.births.write().await;
        let mut state = node.claude.state.lock();
        if state.sessions.get(&session).is_some_and(|entry| entry.resident.is_none()) {
            state.sessions.remove(&session);
            node.claude.changed.notify_waiters();
        }
        return true;
    };
    // A session the user opened on their own, as one registered before the
    // World kept to that line, is known for its run and nothing more: its
    // record and controls are not the World's to read (`world-layers.md`).
    let Some((about, _)) = node.residents.about(&resident).filter(|(about, _)| about.world_managed()) else {
        return true;
    };
    // Whether Claude Code runs the World's hooks for it, read until its
    // record tells (`hooks`).
    hooks::look(node, &session, directory, crate::usage::login_of(node, &resident, &about));
    // With the workbench closed in its login, Claude Code's own record of
    // the session is not read: the turn under way is heard through what the
    // World's plugin reports alone.
    let reads_host = crate::logins::workbench::reads_host(node, &about);
    if reads_host && let Err(error) = policy(node, &resident, directory).await {
        node.log.line(format_args!("publishing Claude session policy for {session}: {error}"));
        return false;
    }
    if let Err(error) = settle::name_record(node, &resident, directory, &session) {
        node.log.line(format_args!("finding where Claude Code keeps {session}'s record: {error}"));
        settled = false;
    }

    if reads_host && let Err(error) = titles::start(node, &resident, directory).await {
        node.log.line(format_args!("watching Claude's title: {error}"));
        settled = false;
    }
    if node.residents.removed(&resident).is_some() {
        let _births = node.claude.births.write().await;
        node.claude.state.lock().sessions.remove(&session);
        node.claude.changed.notify_waiters();
        return settled;
    }
    let reading = reading(node, &session);
    let mut _reading = reading.lock().await;
    // Its conversation may have been deleted while this waited.
    if !node.residents.knows(&resident) || node.residents.deleted_session(&session).is_some() {
        return true;
    }
    if let Err(error) = control::look(node, &resident, directory).await {
        node.log.line(format_args!("reading Claude controls for {session}: {error}"));
        settled = false;
    }
    channel::tell(node, directory, &session, false);
    // A report may wait for an earlier one's applied mark: each batch applied
    // can free the next, so this takes batches until one brings nothing. The
    // marks the node writes start no look of their own (`own_write`).
    let began = std::time::Instant::now();
    for taken in 0.. {
        let harvested = {
            let directory = directory.to_path_buf();
            let mut files = file_cursor(node, &session);
            fastctx_platform::task::spawn_blocking(move || files.page(&directory).map(|page| (page, files))).await
        };
        let ((reported, problems, rescan), files) = match harvested {
            Ok(Ok(harvested)) => harvested,
            Ok(Err(error)) => {
                node.log.line(format_args!("reading what {session} reported: {error}"));
                return false;
            }
            Err(_) => return false,
        };
        for problem in problems {
            node.log.line(problem);
        }
        let more = !reported.is_empty() || rescan;
        if !apply(node, &resident, &session, directory, reported, true).await.1 {
            return false;
        }
        if !more {
            break;
        }
        keep_cursor(node, &session, files);
        fastctx_platform::doing::progress();
        if background && (taken + 1 >= HARVESTS || began.elapsed() >= std::time::Duration::from_millis(250)) {
            // An exit is inferred only after the final report was checked.
            look_soon(node, directory.to_path_buf());
            return settled;
        }
        // Let queued channel handovers, stops and other readers advance.
        // The next holder takes the cursor from the same session.
        drop(_reading);
        tokio::task::yield_now().await;
        _reading = reading.lock().await;
        if !node.residents.knows(&resident) || node.residents.deleted_session(&session).is_some() {
            return true;
        }
        if node
            .claude
            .state
            .lock()
            .sessions
            .get(&session)
            .is_none_or(|entry| entry.resident.as_ref() != Some(&resident))
        {
            return false;
        }
    }
    // Each receipt is settled once in this run, and again only while what it
    // names still waits in the inbox (`receipts`).
    let receipts =
        match fastctx_platform::roles::in_place("reading Claude receipts", || node.claude.receipts.listed(directory)) {
            Ok(receipts) => receipts,
            Err(error) => {
                node.log.line(format_args!("reading consumption receipts for {session}: {error}"));
                return false;
            }
        };
    let conversation = node.world.conversation(&resident);
    // A receipt settled, and seen no longer waiting, is done for good: an
    // input once delivered is never kept again. Only the rest are looked up.
    let receipts = node.claude.receipts.open(directory, receipts);
    let ids: Vec<String> = receipts.iter().map(|(id, _)| id.clone()).collect();
    let waiting = match crate::inbox::waiting_among(&conversation, &ids) {
        Ok(waiting) => waiting,
        Err(error) => {
            node.log.line(format_args!("reading what waits for {session}: {error}"));
            return false;
        }
    };
    // Directory order is unrelated to delivery order. Recover a turn's
    // receipts together, just like the live report, in inbox order.
    let mut pending = std::collections::BTreeMap::<String, Vec<String>>::new();
    for (id, turn) in receipts {
        if !waiting.contains(&id) && node.claude.receipts.settled(directory, &id) {
            node.claude.receipts.done(directory, &id);
            continue;
        }
        pending.entry(turn).or_default().push(id);
    }
    for (turn, ids) in pending {
        let wanted: std::collections::HashSet<_> = ids.iter().map(String::as_str).collect();
        if let Err(error) =
            taken(node, &resident, &session, &turn, &ids, |pending| Ok(wanted.contains(pending.delivery.id.as_str())))
                .await
        {
            node.log.line(format_args!("applying receipts for {turn}: {error}"));
            return false;
        }
        for id in ids {
            node.claude.receipts.settle(directory, &id);
        }
    }
    match fastctx_platform::roles::in_place("clearing Claude handovers", || {
        exchange::handed_over(directory, |id| !waiting.contains(id) && node.claude.receipts.cleared(directory, id))
    }) {
        Ok(cleared) => node.claude.receipts.clear(directory, cleared),
        Err(error) => {
            node.log.line(format_args!("clearing what {session}'s mod handed over: {error}"));
            settled = false;
        }
    }
    settle::consider(node, &resident, &session, directory);
    // Its end is settled under its own reading lock alone: it ends only the
    // activation it names, so one placed meanwhile is left as it is.
    let registration = node.claude.state.lock().sessions.get(&session).map(|entry| entry.registration.clone());
    let Some(registration) = registration else { return settled };
    match pairing::present(node, &registration) {
        Ok(false) => {}
        Ok(true) => return settled,
        Err(error) => {
            node.log.line(format_args!("checking {session}'s lifetime: {error}"));
            return false;
        }
    }
    if let Err(error) =
        ended(node, &resident, &session, Some("its host activation ended".into()), registration.instance.clone()).await
    {
        node.log.line(format_args!("settling {session}: {error}"));
        return false;
    }
    // Births come before the session's own lock: it is let go, and the
    // registration let go under the gate unless another took its place.
    drop(_reading);
    let _births = node.claude.births.write().await;
    let mut state = node.claude.state.lock();
    if state.sessions.get(&session).is_some_and(|entry| entry.registration == registration) {
        state.sessions.remove(&session);
        node.claude.receipts.forget(directory);
        node.claude.markers.forget(&session);
    }
    if state.sessions.is_empty() {
        state.sessions = HashMap::new();
    }
    node.claude.changed.notify_waiters();
    settled
}

// Register synchronously with the caller, without depending on a filesystem
// watcher having run. Registration, alias persistence and publication are one
// serialized operation; report consumption holds a separate per-session lock.
async fn hear(node: &Arc<Node>, registration: exchange::Registration) {
    let _doing = fastctx_platform::doing::doing(format!("registering Claude session {}", registration.session));
    if let Err(error) = pairing::validate_session(&registration.session) {
        node.log.line(format_args!("registering a Claude session: {error}"));
        return;
    }
    if node.residents.deleted_session(&registration.session).is_some() {
        return;
    }
    let session = registration.session.clone();
    let directory = exchange::sessions(node.world.path()).join(&session);
    if let Some(process) = &registration.process {
        match fastctx_platform::is_alive(process) {
            Ok(false) => match exchange::recover_reports(&directory) {
                Ok(problems) => {
                    for problem in problems {
                        node.log.line(problem);
                    }
                }
                Err(error) => {
                    node.log.line(format_args!("recovering the exited host's reports: {error}"));
                    return;
                }
            },
            Ok(true) => {}
            Err(error) => {
                node.log.line(format_args!("checking the Claude host process: {error}"));
                return;
            }
        }
    }
    // Even known sessions recover their last incomplete reports after the
    // host exits. They need not wait for unrelated background births.
    if node.claude.state.lock().sessions.get(&session).is_some_and(|entry| {
        entry.resident.is_some() && (entry.registration == registration || entry.registration.at > registration.at)
    }) {
        return;
    }
    // The activation this one replaces, gone with its process, is ended
    // under its conversation's own locks, before the births gate is asked.
    let prior = {
        let state = node.claude.state.lock();
        state
            .sessions
            .get(&session)
            .and_then(|entry| Some((entry.resident.clone()?, entry.registration.process.clone()?)))
    };
    if let Some((resident, process)) = &prior
        && registration.process.as_ref() != Some(process)
    {
        match fastctx_platform::is_alive(process) {
            Ok(false) => {
                if let Err(error) = ended_for_process(
                    node,
                    resident,
                    &session,
                    Some("its host process exited".to_string()),
                    Some(process),
                    None,
                )
                .await
                {
                    node.log.line(format_args!("settling the previous Claude host: {error}"));
                    return;
                }
            }
            Ok(true) => {}
            Err(error) => {
                node.log.line(format_args!("checking the previous Claude host: {error}"));
                return;
            }
        }
    }
    // The registration is placed under the births gate, which a launch
    // holds until it knows its session. The gate waits on no conversation
    // (`world-concurrency.md`, 锁只管落账): the words of the conversation
    // whose activation is replaced, held off over the swap, are tried for
    // under it, and when busy waited for outside it before it is asked again.
    let changed = loop {
        let births = node.claude.births.write().await;
        let prior = node
            .claude
            .state
            .lock()
            .sessions
            .get(&session)
            .and_then(|entry| entry.resident.clone().filter(|_| entry.registration.process.is_some()));
        let speaking = prior.as_ref().and_then(|resident| node.residents.speaking(resident));
        let guard = match &speaking {
            Some(lock) => match lock.try_held() {
                Some(guard) => Some(guard),
                None => {
                    drop(births);
                    drop(lock.lock().await);
                    continue;
                }
            },
            None => None,
        };
        let mut state = node.claude.state.lock();
        let changed = match state.sessions.get_mut(&session) {
            Some(entry) if entry.registration == registration || entry.registration.at > registration.at => false,
            Some(entry) => {
                entry.files = Default::default();
                entry.registration = registration.clone();
                entry.resident = None;
                true
            }
            None => {
                state.sessions.insert(
                    session.clone(),
                    Session { registration: registration.clone(), resident: None, files: Default::default() },
                );
                true
            }
        };
        drop((state, guard, births));
        break changed;
    };
    if changed {
        node.claude.changed.notify_waiters();
    }
    let unpaired = node.claude.state.lock().sessions.get(&session).is_some_and(|entry| entry.resident.is_none());
    if changed || unpaired {
        pair(node, &session).await;
    }
}

/// What the World kept for the resident that its session took into `turn`:
/// whoever it was for is owed that turn's end. Which are taken is said by
/// the mod, by id; `which` picks among those kept by how far they came.
async fn taken(
    node: &Arc<Node>,
    resident: &ResidentId,
    session: &str,
    turn: &str,
    reclaimed: &[String],
    which: impl Fn(&Pending) -> std::io::Result<bool>,
) -> std::io::Result<()> {
    if !node.residents.knows(resident) {
        return Ok(());
    }
    let directory = node.world.conversation(resident);
    let Some(speaking) = node.residents.speaking(resident) else { return Ok(()) };
    let _speaking = speaking.lock().await;
    // Words the receipt names, put in doubt meanwhile, are taken back here,
    // under the speech lock, where nothing else moves them.
    crate::inbox::reclaim(&directory, reclaimed)?;
    crate::delivery::remember_session(&directory, turn, session)?;
    let mut kept = Vec::new();
    crate::inbox::pages(&directory, |page| {
        for pending in page {
            if pending.session.as_deref().is_none_or(|bound| crate::inbox::same_session(bound, session))
                && which(&pending)?
            {
                kept.push(pending);
            }
        }
        Ok(std::ops::ControlFlow::Continue(()))
    })?;
    if kept.is_empty() {
        return Ok(());
    }
    kept.sort_by(|a, b| {
        a.delivery.at.cmp(&b.delivery.at).then_with(|| a.delivery.id.as_str().cmp(b.delivery.id.as_str()))
    });
    let mut audience = Vec::new();
    if kept.iter().any(|pending| pending.working) && crate::goals::replies::inherits(node, resident).await? {
        audience = node.residents.readers(resident, turn);
        if audience.is_empty() {
            if let Some(finished) = crate::delivery::terminal(&directory, turn)? {
                audience = finished.readers;
            } else if node.residents.about(resident).is_some_and(|(about, _)| about.session.as_deref() == Some(session))
            {
                audience = node.residents.working_for(resident);
            }
        }
    }
    for pending in &mut kept {
        if pending.working {
            pending.readers = audience.clone();
            pending.working = false;
        }
    }
    let ids: Vec<String> = kept.iter().map(|pending| pending.delivery.id.as_str().to_string()).collect();
    let mut handover = crate::delivery::begin_held(node, resident, &directory, kept).await?;
    crate::speech::bind(node, resident, &directory, &mut handover, turn)
        .await
        .map_err(|error| std::io::Error::other(error.message))?;
    // What the session took into the turn went in with it (`signals`).
    let here = fastctx_types::Address { machine: node.machine(), resident: resident.clone() };
    node.words.gone_in(&here, ids.iter().map(String::as_str));
    Ok(())
}

/// Words entrusted to `session` whose acceptance is unknown now: those
/// named by `ids`, or, as the host activation that registered at `ended`
/// ended, the words that activation had.
async fn uncertain_inputs(
    node: &Arc<Node>,
    resident: &ResidentId,
    session: &str,
    ids: Option<&[String]>,
    why: String,
    ended: Option<Timestamp>,
) -> std::io::Result<()> {
    if !node.residents.knows(resident) {
        return Ok(());
    }
    let directory = node.world.conversation(resident);
    let pending = {
        let (session, ids) = (session.to_string(), ids.map(<[String]>::to_vec));
        crate::delivery::local(&directory, move |directory| {
            let mut found = Vec::new();
            crate::inbox::pages(directory, |page| {
                let known = crate::delivery::handovers::accepted_inputs(directory, &page, false)?;
                found.extend(page.into_iter().filter(|pending| {
                    (pending.session.as_deref().is_some_and(|bound| crate::inbox::same_session(bound, &session))
                        || (pending.session.is_none() && ids.is_some()))
                        && !known.contains(&pending.delivery.id)
                        && ids.as_ref().is_none_or(|ids| ids.iter().any(|id| id == pending.delivery.id.as_str()))
                        && had(pending, ended)
                }));
                Ok(std::ops::ControlFlow::Continue(()))
            })?;
            Ok(found)
        })
        .await?
    };
    let mut unresolved = Vec::new();
    for input in pending {
        if matches!(input.state, PendingState::Waking | PendingState::Handed)
            && (input.state == PendingState::Handed
                || crate::lifecycle::retry::progress_now(node, resident, &input.delivery.id)?
                    .is_none_or(|progress| progress.accepted))
            && startup::untaken(node, session, &directory, &input.delivery.id, ended.is_some())?
        {
            startup::retry_untaken(node, resident, session, &input.delivery.id)?;
        } else {
            unresolved.push(input);
        }
    }
    if unresolved.is_empty() {
        return Ok(());
    }
    let mut handover = crate::delivery::begin_held(node, resident, &directory, unresolved).await?;
    if let Some(turn) = handover.turn.clone() {
        crate::speech::bind(node, resident, &directory, &mut handover, &turn)
            .await
            .map_err(|error| std::io::Error::other(error.message))?;
    } else {
        crate::turns::unresolved(
            node,
            resident,
            &directory,
            &mut handover,
            fastctx_types::session::TurnHow::Interrupted,
            why,
            ids.is_none().then(|| serde_json::json!({"world":"host_exited"})),
        )
        .await?;
    }
    Ok(())
}

/// Whether the host activation that registered at `registered` had the
/// words `pending`: words handed to a running host are the activation's
/// running then, words sent to wake the session the one that came up after.
/// The session keeps its id across activations, so the id alone does not
/// tell; words kept before this was recorded go with the session.
fn had(pending: &Pending, registered: Option<Timestamp>) -> bool {
    match (pending.state, pending.since, registered) {
        (PendingState::Waiting, _, _) => false,
        (PendingState::Waking, Some(since), Some(registered)) => since <= registered,
        (PendingState::Handed, Some(since), Some(registered)) => since >= registered,
        _ => true,
    }
}

/// The resident's session ended: a turn it ran ends with it, and it sleeps
/// until words wake it.
async fn ended(
    node: &Arc<Node>,
    resident: &ResidentId,
    session: &str,
    reason: Option<String>,
    instance: Option<String>,
) -> std::io::Result<()> {
    ended_for_process(node, resident, session, reason, None, instance.map(Some)).await
}

async fn ended_for_process(
    node: &Arc<Node>,
    resident: &ResidentId,
    session: &str,
    reason: Option<String>,
    expected: Option<&fastctx_types::ProcessIdentity>,
    instance: Option<Option<String>>,
) -> std::io::Result<()> {
    // One whose conversation was deleted has no turn left to end.
    let Some(speaking) = node.residents.speaking(resident) else {
        control::ended(node, session);
        return Ok(());
    };
    let _speaking = speaking.lock().await;
    let registration = node.claude.state.lock().sessions.get(session).map(|entry| entry.registration.clone());
    let registration = match registration {
        Some(registration) => Some(registration),
        None => exchange::registration(&exchange::sessions(node.world.path()).join(session))?,
    };
    if let Some(expected) = expected
        && registration.as_ref().and_then(|entry| entry.process.as_ref()) != Some(expected)
    {
        return Ok(());
    }
    if let Some(instance) = instance
        && registration.as_ref().is_none_or(|entry| entry.instance != instance)
    {
        return Ok(());
    }
    // Terminal records are idempotent. Reconcile late inbox entries too:
    // an older node could hand them to an activation it had already ended.
    control::ended(node, session);
    let Some((about, _)) = node.residents.about(resident) else { return Ok(()) };
    let directory = node.world.conversation(resident);
    let current = about.session.as_deref() == Some(session);
    let mut turns = std::collections::BTreeSet::new();
    if let Some(now) = node.residents.now(resident) {
        turns.extend(now.owed.into_keys());
        turns.extend(now.turn);
    }
    for turn in turns {
        let owner = crate::delivery::session(&directory, &turn)?;
        if owner.as_deref() != Some(session) && !(owner.is_none() && current) {
            continue;
        }
        let why = match &reason {
            Some(reason) => format!("its Claude Code conversation ended ({reason})"),
            None => "its Claude Code conversation ended".to_string(),
        };
        let end = fastctx_types::session::TurnEnd {
            facts: None,
            error: Some(serde_json::json!({"world":"host_exited"})),
            how: fastctx_types::session::TurnHow::Interrupted,
            reason: Some(why),
            duration_ms: None,
            last_message: None,
        };
        crate::turns::finish_locked(node, resident, &turn, end, &[]).await?;
    }
    uncertain_inputs(
        node,
        resident,
        session,
        None,
        "the conversation ended before the host identified which turn consumed these words; their acceptance is unknown"
            .to_string(),
        registration.as_ref().and_then(|registration| registration.at),
    )
    .await?;
    if current {
        let departed = crate::lifecycle::observed(node, resident, false, "activation ended");
        if departed && reason.as_deref() != Some("clear") {
            crate::colleagues::left(node, resident.clone());
        }
    }
    if let Some(registration) = registration {
        pairing::record_ended(node, &registration)?;
    }
    calls::sweep(node);
    node.claude.changed.notify_waiters();
    Ok(())
}

/// Asks the paired mod to stop this resident's current turn.
pub fn stop(node: &Node, resident: &ResidentId, turn: &str) -> Result<bool, Failure> {
    let session: String = node.claude.state.lock().paired.get(resident).ok_or_else(|| {
        Failure::new(format!("{resident}'s session has not been heard from the World's plugin, which is what stops it"))
    })?;
    if node.residents.now(resident).and_then(|now| now.turn).as_deref() != Some(turn) {
        return Ok(false);
    }
    let directory = exchange::sessions(node.world.path()).join(&session);
    exchange::stop(&directory, turn).map_err(|error| Failure::new(format!("asking its plugin to stop: {error}")))?;
    channel::wake(node, &session);
    Ok(true)
}

/// Whether the resident's Claude session is paired with its plugin now.
pub fn paired(node: &Node, resident: &ResidentId) -> bool {
    node.claude.state.lock().paired.contains(resident)
}

pub fn removed(node: &Node, resident: &ResidentId) {
    let mut state = node.claude.state.lock();
    state.sessions.retain(|_, session| session.resident.as_ref() != Some(resident));
    state.paired.remove(resident);
    if state.sessions.is_empty() {
        state.sessions = HashMap::new();
    }
    node.claude.changed.notify_waiters();
}

/// Resolves this call's own evidence, including before the watcher has seen
/// its registration. No connection-wide or process-wide identity is reused.
pub async fn identify(node: &Arc<Node>, tool_use_id: &str) -> Result<fastctx_types::residents::Whereabouts, Failure> {
    // The call's evidence, the session's registration and its reports are
    // files and records, reached where that may block.
    let (node, tool_use_id) = (node.clone(), tool_use_id.to_string());
    crate::blocking::on(async move { identify_now(&node, &tool_use_id).await }).await
}

async fn identify_now(node: &Arc<Node>, tool_use_id: &str) -> Result<fastctx_types::residents::Whereabouts, Failure> {
    let world = node.world.path().to_path_buf();
    let id = tool_use_id.to_string();
    let sessions: Vec<_> =
        node.claude.state.lock().sessions.keys().map(|session| exchange::sessions(&world).join(session)).collect();
    let proof = fastctx_platform::task::spawn_blocking(move || claude::calls::take_from(&world, &id, sessions))
        .await
        .map_err(|error| Failure::new(format!("reading Claude call evidence: {error}")))?
        .map_err(|error| Failure::new(format!("pairing Claude call {tool_use_id}: {error}")))?;
    let (registration, subagent) = (proof.registration, proof.agent.is_some());
    pairing::validate_session(&registration.session)
        .map_err(|error| Failure::new(format!("pairing Claude call {tool_use_id}: {error}")))?;
    let session = registration.session.clone();
    hear(node, registration).await;
    // The reports preceding the call may establish its turn and deliveries.
    look(node, &exchange::sessions(node.world.path()).join(&session)).await;
    let alias = exchange::sessions(node.world.path()).join(&session).join("resident.json");
    let resident: ResidentId =
        serde_json::from_slice(&fastctx_platform::disk::read(alias).map_err(|error| Failure::new(error.to_string()))?)
            .map_err(|error| Failure::new(error.to_string()))?;
    node.residents.active(&resident)?;
    let town =
        node.residents.town_of(&resident).ok_or_else(|| Failure::new("the paired Claude resident is missing"))?;
    Ok(fastctx_types::residents::Whereabouts { resident, town, machine: None, subagent })
}

/// Pairs a registered session with its resident, if it is known yet.
async fn pair(node: &Arc<Node>, session: &str) {
    // Whose the session is, decided under the births gate so that no launch
    // is half done, with the conversation's own locks tried there; when one
    // is busy, the gate is let go and the lock waited for before asking
    // again (`world-concurrency.md`, 锁只管落账).
    let unknown = crate::adoption::Arrival { login: crate::adoption::Login::Unknown, own: false };
    let (registration, resident, _reading, guard, pairing_mark) = loop {
        let births = node.claude.births.write().await;
        let registration = {
            let state = node.claude.state.lock();
            match state.sessions.get(session) {
                Some(entry) if entry.resident.is_none() => entry.registration.clone(),
                _ => return,
            }
        };
        let resident = match pairing::resident(node, &registration, &unknown) {
            Ok(resident) => resident,
            Err(error) => {
                node.log.line(format_args!("pairing Claude session {session}: {error}"));
                return;
            }
        };
        let Ok(gate) = node.residents.management(&resident) else { return };
        let Ok(reading) = gate.try_read_owned() else {
            drop(births);
            drop(gate.read().await);
            continue;
        };
        // Removed or deleted: its session is no one's to pair.
        let speaking = node.residents.speaking(&resident).filter(|_| node.residents.removed(&resident).is_none());
        let Some(speaking) = speaking else {
            node.claude.state.lock().sessions.remove(session);
            node.claude.changed.notify_waiters();
            return;
        };
        let Some(guard) = speaking.try_held() else {
            drop((reading, births));
            drop(speaking.lock().await);
            continue;
        };
        let pairing = Pairing::new(node, &resident);
        drop(births);
        break (registration, resident, reading, guard, pairing);
    };
    let current = node.residents.about(&resident).and_then(|(about, _)| about.session);
    let newer = match current.as_deref() {
        None => true,
        Some(prior) if prior == session => true,
        Some(prior) => match exchange::registration(&exchange::sessions(node.world.path()).join(prior)) {
            Ok(Some(previous)) => {
                registration.at.is_some()
                    && (registration.at > previous.at
                        || (registration.at == previous.at && registration.previous.as_deref() == Some(prior)))
            }
            Ok(None) => true,
            Err(error) => {
                node.log.line(format_args!("reading the current Claude registration: {error}"));
                return;
            }
        },
    };
    // A conversation sealed, or whose work stopped, keeps the session it has:
    // a registration late or anew names it as an alias, and changes nothing
    // of what is stopped, archived or read of it.
    let closed = node.residents.sealed(&resident).is_some() || node.residents.stopped(&resident).is_some();
    if newer && !closed {
        if let Some(prior) = current.as_deref().filter(|prior| *prior != session)
            && let Some(now) = node.residents.now(&resident)
        {
            let directory = node.world.conversation(&resident);
            for turn in now.owed.keys().chain(now.turn.iter()) {
                if let Err(error) = crate::delivery::remember_session(&directory, turn, prior) {
                    node.log.line(format_args!("remembering the prior conversation: {error}"));
                    return;
                }
            }
        }
        if let Err(error) = node.residents.set_session(
            &node.world,
            &resident,
            session,
            registration.model_name(),
            registration.version_text(),
        ) {
            node.log.line(format_args!("recording which session {resident} is: {error}"));
            return;
        }
        if let Some(inbox) = &registration.inbox_address {
            node.residents.set_inbox(&resident, inbox.clone());
        }
        node.claude.state.lock().paired.insert(resident.clone(), session.to_string());
    }
    // Publish the association only after both the durable alias and about
    // record are written, and while the registration it was decided for
    // still stands: one placed since, or the session let go, is paired anew
    // at its next look. A failed write can then be retried on the next look.
    {
        let mut state = node.claude.state.lock();
        match state.sessions.get_mut(session) {
            Some(entry) if entry.registration == registration && entry.resident.is_none() => {
                entry.resident = Some(resident.clone());
            }
            _ => return,
        }
    }
    let present = match pairing::present(node, &registration) {
        Ok(present) => present,
        Err(error) => {
            node.log.line(format_args!("checking Claude presence: {error}"));
            process::observe(node, registration.process);
            return;
        }
    };
    if newer {
        crate::lifecycle::observed(node, &resident, present, "activation registered");
    }
    // What waited for the resident before its mod was there goes to the mod,
    // and stays kept until the mod says which turn took it.
    if !node.residents.knows(&resident) {
        return;
    }
    let directory = node.world.conversation(&resident);
    // Only whether words wait, and whether some ride with a turn, are read
    // of what waits beside the words that wake the session.
    let waiting = {
        let directory = directory.clone();
        fastctx_platform::task::spawn_blocking(move || {
            let (mut waking, mut waiting, mut riding) = (Vec::new(), false, false);
            crate::inbox::pages(&directory, |page| {
                for pending in page {
                    match pending.state {
                        PendingState::Waking if pending.session.is_none() => waking.push(pending.delivery.id),
                        PendingState::Waiting => {
                            waiting = true;
                            riding |= pending.delivery.notice.along().is_some();
                        }
                        _ => {}
                    }
                }
                Ok(std::ops::ControlFlow::Continue(()))
            })?;
            Ok::<_, std::io::Error>((waking, waiting, riding))
        })
        .await
    };
    match waiting {
        Ok(Ok((waking, waiting, riding))) => {
            for id in &waking {
                if newer && let Err(error) = crate::inbox::target(&directory, id, session) {
                    node.log.line(format_args!("binding the session's first words: {error}"));
                    return;
                }
            }
            // Registration records identity, not a second delivery path.
            // A fresh admission checks the activation after taking the action
            // gate, so a final report cannot feed a process that just exited.
            if waiting && (present || node.residents.about(&resident).is_some_and(|(about, _)| about.world_started)) {
                crate::lifecycle::retry::kick(node, &resident);
            }
            if present && newer && riding {
                let (node, resident) = (node.clone(), resident.clone());
                fastctx_platform::task::spawn(async move { crate::speech::along(&node, &resident).await });
            }
        }
        Ok(Err(error)) => node.log.line(format_args!("reading what waits for {resident}: {error}")),
        Err(_) => {}
    }
    drop((guard, pairing_mark));
    node.claude.changed.notify_waiters();
    process::observe(node, registration.process);
}

/// A pairing decided under the births gate and being written: marked from
/// the decision until it is written or given up (`State::pairing`).
struct Pairing<'a> {
    node: &'a Node,
    resident: ResidentId,
}

impl<'a> Pairing<'a> {
    fn new(node: &'a Node, resident: &ResidentId) -> Self {
        *node.claude.state.lock().pairing.entry(resident.clone()).or_default() += 1;
        Self { node, resident: resident.clone() }
    }
}

impl Drop for Pairing<'_> {
    fn drop(&mut self) {
        let mut state = self.node.claude.state.lock();
        if let Some(count) = state.pairing.get_mut(&self.resident) {
            *count -= 1;
            if *count == 0 {
                state.pairing.remove(&self.resident);
            }
        }
    }
}

/// Whether a session was found to be `resident` and is being written as it:
/// what the launch that started it may say of its failure waits for that.
fn pairing(node: &Node, resident: &ResidentId) -> bool {
    node.claude.state.lock().pairing.contains_key(resident)
}

/// The births gate, taken once no session found to be `resident` is still
/// being written as it: what a launch decides of itself under the gate comes
/// after the pairing it would otherwise race, as it did when the pairing
/// held the gate throughout.
pub(super) async fn births_after_pairing<'a>(
    node: &'a Node,
    resident: &ResidentId,
) -> fastctx_platform::doing::RwLockWriteGuard<'a, ()> {
    loop {
        let changed = node.claude.changed.notified();
        let births = node.claude.births.write().await;
        if !pairing(node, resident) {
            return births;
        }
        drop(births);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), changed).await;
    }
}

/// The births gate as `births_after_pairing` gives it, with `resident`'s
/// speech permit, which is tried under the gate and, when busy, waited for
/// outside it before the gate is asked again; `decide` runs under the gate
/// each time, and its no lets both go.
pub(super) async fn births_speaking<'a>(
    node: &'a Node,
    resident: &ResidentId,
    mut decide: impl FnMut() -> std::io::Result<bool>,
) -> std::io::Result<Option<(fastctx_platform::doing::RwLockWriteGuard<'a, ()>, Arc<crate::residents::speaking::Held>)>>
{
    loop {
        let births = births_after_pairing(node, resident).await;
        if !decide()? {
            return Ok(None);
        }
        let Some(speaking) = node.residents.speaking(resident) else { return Ok(None) };
        match speaking.try_held() {
            Some(held) => return Ok(Some((births, held))),
            None => {
                drop(births);
                drop(speaking.lock().await);
            }
        }
    }
}

/// Hands something kept to a resident whose Claude session the World
/// hears; `None` when it hears none for it.
pub async fn deliver(
    node: &Arc<Node>,
    to: &ResidentId,
    about: &About,
    directory: &ConversationDir,
    pending: &Pending,
) -> Option<Result<Landed, Failure>> {
    let delivering = node.claude.delivering.get_or_insert_with(to, || crate::ranked::delivering(to));
    let _delivering = delivering.lock().await;
    // Whether its session runs is asked, and a stopped one woken, holding
    // the conversation's gates, by design: the words that wake it go first.
    let _through = fastctx_platform::doing::held_through("claude-host");
    match crate::inbox::read(directory, &pending.delivery.id) {
        Ok(Some(current)) if current.state == PendingState::Waiting => {}
        Ok(_) => return Some(Ok(Landed::Handed { id: pending.delivery.id.clone() })),
        Err(error) => return Some(Err(Failure::new(error.to_string()))),
    }
    match fork_ready::pending(node, to) {
        Ok(Some(why)) => return Some(Ok(Landed::Waiting { why: Some(why), answered: true })),
        Err(error) => return Some(Err(error)),
        Ok(None) => {}
    }
    // The user's own session (`world-layers.md`): nothing goes into it and
    // nothing wakes it; what is kept for it waits for its next call.
    if !about.world_managed() {
        return Some(Ok(Landed::Waiting { why: None, answered: false }));
    }
    let session: String = node
        .claude
        .state
        .lock()
        .paired
        .get(to)
        .or_else(|| (about.host.agent.as_str() == "claude").then(|| about.session.clone()).flatten())?;
    if let Err(error) = crate::inbox::target(directory, &pending.delivery.id, &session) {
        return Some(Err(Failure::new(error.to_string())));
    }
    let alive = match alive(node, about.home.as_deref(), &session).await {
        Ok(alive) => alive,
        Err(error) => return Some(crate::lifecycle::retry::defer_now(node, to, &pending.delivery.id, &error.message)),
    };
    let stopped_background = if !about.world_started && !alive {
        match management::background_session(node, about.home.as_deref(), &session).await {
            Ok(found) => found.is_some(),
            Err(error) => return Some(Err(error)),
        }
    } else {
        false
    };
    let current = match node.residents.about(to) {
        Some((about, _)) => about,
        None => return Some(Err(crate::authorization::no_subject())),
    };
    if let Err(error) = crate::lifecycle::wake::check(node, to, &current).await {
        return Some(crate::lifecycle::retry::unavailable(node, to, &pending.delivery.id, error, false).await);
    }
    let alive = match isolation::prepare(node, to, alive).await {
        Ok(alive) => alive,
        Err(error) => return Some(crate::lifecycle::retry::defer_now(node, to, &pending.delivery.id, &error.message)),
    };
    let user_action =
        matches!(pending.delivery.notice, Notice::Words { from: Speaker::User { .. }, .. } | Notice::Attached { .. });
    if !about.world_started && !stopped_background && !user_action && !pending.delivery.notice.wakes_closed() {
        // Unscheduled facts wait until the foreground session is opened again.
        return Some(if alive {
            into_inbox(node, to, &session, directory, pending).await
        } else {
            Ok(Landed::Waiting { why: None, answered: true })
        });
    }
    // A turn these words would start waits for room in its login
    // (`turn_slots`); words for a running turn go in with it.
    if pending.delivery.notice.along().is_none()
        && node.residents.now(to).is_none_or(|now| now.turn.is_none() && now.activity != Activity::Busy)
        && let Err(queued) = crate::turn_slots::admit(node, to, &current)
    {
        crate::lifecycle::retry::kick(node, to);
        return Some(Ok(queued.landed()));
    }
    Some(match alive {
        true => into_inbox(node, to, &session, directory, pending).await,
        // What rides with the next turn wakes nobody: it waits for the turn
        // that wakes it, and goes in then (`speech::along`).
        false if pending.delivery.notice.along().is_some() => Ok(Landed::Waiting { why: None, answered: true }),
        // Its supervisor stopped it: the words wake it, as they are, and its
        // next turn takes them.
        false => {
            match crate::inbox::any(directory, |row| {
                row.state == PendingState::Waking && row.delivery.id != pending.delivery.id
            }) {
                Ok(true) => {
                    crate::lifecycle::retry::kick(node, to);
                    return Some(Ok(Landed::Waiting { why: None, answered: true }));
                }
                Err(error) => return Some(Err(Failure::new(error.to_string()))),
                _ => {}
            }
            let (text, as_user) = words(&pending.delivery.notice, Some(&node.machine()));
            if as_user {
                node.claude.handing(to, &text);
            }
            let claimed: std::io::Result<bool> = {
                let Some(speaking) = node.residents.speaking(to) else {
                    return Some(Err(crate::authorization::no_subject()));
                };
                let _speaking = speaking.lock().await;

                (|| {
                    let taking = node.taking.lock();
                    if taking.contains(&(to.clone(), pending.delivery.id.clone())) {
                        return Ok(false);
                    }
                    let Some(current) = crate::inbox::read(directory, &pending.delivery.id)? else {
                        return Ok(false);
                    };
                    if current.state != PendingState::Waiting {
                        return Ok(false);
                    }
                    // Ended runtimes can have left the in-memory registry.
                    // Their durable registration still identifies the predecessor.
                    let previous = exchange::registration(&exchange::sessions(node.world.path()).join(&session))?
                        .and_then(|registration| registration.instance);
                    crate::lifecycle::retry::begin_after(node, to, &pending.delivery.id, previous)
                        .map_err(std::io::Error::other)?;
                    crate::inbox::set_state(directory, &pending.delivery.id, PendingState::Waking)?;
                    Ok(true)
                })()
            };
            match claimed {
                Ok(true) => {
                    match crate::lifecycle::wake::wake(
                        node,
                        to,
                        crate::lifecycle::wake::Source::of(&pending.delivery.notice),
                        Some((pending.delivery.id.clone(), if as_user { text } else { claude::framed(&text) })),
                    )
                    .await
                    {
                        Ok(_) => Ok(Landed::Handed { id: pending.delivery.id.clone() }),
                        Err(error) if !error.attempted => {
                            crate::lifecycle::retry::unavailable(node, to, &pending.delivery.id, error, true).await
                        }
                        Err(error) => {
                            startup::unknown(node, to, &pending.delivery.id, error.failure.message);
                            Ok(Landed::Handed { id: pending.delivery.id.clone() })
                        }
                    }
                }
                Ok(false) => Ok(Landed::Waiting {
                    why: Some("these words already have a handover in progress".to_string()),
                    answered: true,
                }),
                Err(error) => Err(Failure::new(format!("keeping what wakes {to}: {error}"))),
            }
        }
    })
}

async fn failed_wake(
    node: &Arc<Node>,
    resident: &ResidentId,
    directory: &ConversationDir,
    id: &fastctx_types::NoticeId,
    error: Failure,
) -> Result<Landed, Failure> {
    let speaking = node.residents.speaking(resident).ok_or_else(|| Failure::new(format!("{resident} was deleted")))?;
    let held = speaking.lock().await;
    failed_wake_held(node, resident, directory, id, error, held).await
}

/// `failed_wake` by one holding the resident's speech permit (`held`).
async fn failed_wake_held(
    node: &Arc<Node>,
    resident: &ResidentId,
    directory: &ConversationDir,
    id: &fastctx_types::NoticeId,
    error: Failure,
    _held: Arc<crate::residents::speaking::Held>,
) -> Result<Landed, Failure> {
    if let Some(turn) = crate::delivery::input_turn(directory, id).map_err(|error| Failure::new(error.to_string()))? {
        node.log.line(format_args!("the Claude command failed after its turn was identified: {error}"));
        crate::lifecycle::retry::clear_now(node, resident, id).map_err(|error| Failure::new(error.to_string()))?;
        return Ok(Landed::NewTurn { turn });
    }
    let why = format!("the Claude command failed before identifying a consuming turn: {error}");
    if let Some(pending) = crate::inbox::read(directory, id).map_err(|error| Failure::new(error.to_string()))? {
        let mut handover = crate::delivery::begin_held(node, resident, directory, vec![pending])
            .await
            .map_err(|error| Failure::new(format!("recording interrupted Claude startup: {error}")))?;
        crate::turns::unresolved(
            node,
            resident,
            directory,
            &mut handover,
            fastctx_types::session::TurnHow::Interrupted,
            why.clone(),
            Some(serde_json::json!({"world":"host_exited"})),
        )
        .await
        .map_err(|error| Failure::new(format!("settling interrupted Claude startup: {error}")))?;
    }
    Ok(Landed::Uncertain { why })
}

/// Puts something kept into the mod's inbox; it is kept until the mod says
/// which turn took it.
async fn into_inbox(
    node: &Arc<Node>,
    resident: &ResidentId,
    session: &str,
    directory: &ConversationDir,
    pending: &Pending,
) -> Result<Landed, Failure> {
    let speaking = node.residents.speaking(resident).ok_or_else(crate::authorization::no_subject)?;
    let _speaking = speaking.lock().await;
    // Sealed since they were let in: words not handed yet are refused as all
    // that waits for it then is, its speech let go first, and words handed
    // before are left to their own receipt, not handed again.
    if node.residents.sealed(resident).is_some() {
        if pending.state == PendingState::Handed {
            return Ok(Landed::Handed { id: pending.delivery.id.clone() });
        }
        drop(_speaking);
        return crate::lifecycle::refused::reject_closed(
            node,
            resident,
            &pending.delivery.id,
            crate::residents::sealed_refusal(resident),
        )
        .await;
    }
    // Asked again holding its speech, as the words are to go: a pause set
    // since they were let in keeps them waiting. Words handed before go
    // again as they went.
    if pending.state != PendingState::Handed
        && let Some(said) = node.residents.about(resident).and_then(|(about, _)| crate::risk::refusal(node, &about))
    {
        return crate::lifecycle::retry::defer_now(node, resident, &pending.delivery.id, &said);
    }
    let session_directory = exchange::sessions(node.world.path()).join(session);
    let registration = exchange::registration(&session_directory).map_err(|error| Failure::new(error.to_string()))?;
    let live = registration
        .as_ref()
        .map(|registration| pairing::present(node, registration))
        .transpose()
        .map_err(|error| Failure::new(error.to_string()))?
        .unwrap_or(false);
    if !live {
        if let Some(registration) = registration {
            process::observe(node, registration.process);
        }
        crate::lifecycle::retry::begin(node, resident, &pending.delivery.id)?;
        crate::lifecycle::retry::kick(node, resident);
        return Ok(Landed::Waiting { why: None, answered: true });
    }
    if let Some(why) = fork_ready::pending(node, resident)? {
        return Ok(Landed::Waiting { why: Some(why), answered: true });
    }
    let taking = node.taking.lock();
    if taking.iter().any(|(_, id)| *id == pending.delivery.id) {
        return Ok(Landed::Waiting {
            why: Some("a World tool is handing these words over".to_string()),
            answered: true,
        });
    }
    if crate::inbox::read(directory, &pending.delivery.id).map_err(|error| Failure::new(error.to_string()))?.is_none() {
        return Ok(Landed::Handed { id: pending.delivery.id.clone() });
    }
    let session_directory = exchange::sessions(node.world.path()).join(session);
    crate::inbox::target(directory, &pending.delivery.id, session).map_err(|error| Failure::new(error.to_string()))?;
    let (text, as_user) = words(&pending.delivery.notice, Some(&node.machine()));
    if as_user {
        node.claude.handing(resident, &text);
    }
    // Handed over before and not in yet, what this tells again goes in no
    // more: the mod drops what it still holds of it.
    let along = pending.delivery.notice.along();
    let replaces: Vec<String> = match along.filter(|_| !pending.delivery.notice.delivery_failure()) {
        Some(kind) => crate::inbox::those(directory, |kept| {
            kept.delivery.id != pending.delivery.id
                && kept.state == PendingState::Handed
                && kept.delivery.notice.along() == Some(kind)
                && kept.delivery.at <= pending.delivery.at
        })
        .map_err(|error| Failure::new(error.to_string()))?
        .into_iter()
        .map(|kept| kept.delivery.id.as_str().to_string())
        .collect(),
        None => Vec::new(),
    };
    let after_stop = along.is_some() && matches!(pending.delivery.notice, Notice::JobEnded { .. });
    let how = exchange::Delivering { at: Some(pending.delivery.at), as_user, along, after_stop, replaces: &replaces };
    // Commit the intent and its timestamp before the plugin can consume it.
    // Replaying a Handed intent republishes the same id and preserves its time.
    if pending.state != PendingState::Handed {
        crate::inbox::set_state(directory, &pending.delivery.id, PendingState::Handed)
            .map_err(|error| Failure::new(error.to_string()))?;
    }
    // Lab kill points (plan 3-6): handing noted, nothing in the inbox; then
    // in the inbox, the session not yet woken.
    fastctx_platform::lab::die_at("words-durable", "");
    exchange::deliver(&session_directory, pending.delivery.id.as_str(), &text, how)
        .map(|()| {
            fastctx_platform::lab::die_at("words-handing", "");
            channel::wake(node, session);
            Landed::Handed { id: pending.delivery.id.clone() }
        })
        .map_err(|error| Failure::new(format!("handing it to the session's plugin: {error}")))
}

/// The text a notice is in a Claude session, and whether it is the user's
/// own words, which go in as the user's.
fn words(notice: &Notice, here: Option<&fastctx_types::MachineName>) -> (String, bool) {
    match notice {
        Notice::Words { from: Speaker::User { .. }, text, .. } => (text.clone(), true),
        Notice::Attached { message, text } => (message.render(text), true),
        notice => (told::told(notice, here), false),
    }
}

/// Whether the session's process is alive, to hand it words: its mod named
/// that process when it registered, so no `claude` command runs for each
/// delivery. A session not heard since this node started is asked of
/// Claude Code itself, and so is one whose registered process is gone:
/// Claude Code's daemon may have started it again, its mod not registered
/// yet, and waking it then would start a copy.
async fn alive(node: &Arc<Node>, home: Option<&Path>, session: &str) -> Result<bool, Failure> {
    let registration = node.claude.state.lock().sessions.get(session).map(|entry| entry.registration.clone());
    if let Some(registration) = registration
        && pairing::present(node, &registration)
            .map_err(|error| Failure::new(format!("checking whether the Claude session runs: {error}")))?
    {
        return Ok(true);
    }
    running(node, home, session).await
}

/// Whether the background session, of the home `home`, has a running
/// process.
async fn running(node: &Arc<Node>, home: Option<&Path>, session: &str) -> Result<bool, Failure> {
    let Command { program, cwd, env } = command(node, home)?;
    let session = session.to_string();
    fastctx_platform::task::spawn_blocking(fastctx_platform::doing::carried(move || {
        let args: Vec<OsString> = vec!["agents".into(), "--json".into(), "--all".into()];
        let listed = background::claude(&program, &args, &cwd, &env)?;
        background::running(&listed, &session)
    }))
    .await
    .map_err(|error| Failure::new(format!("asking Claude Code about its sessions: {error}")))?
    .map_err(Failure::new)
}

/// Writes again the instructions a session the World started launches with,
/// as this version words them: Claude Code reads them from the file each
/// time it starts the session's process, a wake and a continuation too.
fn reword(node: &Node, resident: &ResidentId) -> std::io::Result<()> {
    let Some((about, town)) = node.residents.about(resident) else { return Ok(()) };
    let path = node.world.conversation(resident).claude_instructions();
    let kept = match fastctx_platform::disk::read_to_string(&path) {
        Ok(kept) => kept,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    // A colleague is told its preset's rules, and what the account adds to
    // them, as it was at its birth.
    let started = match about.origin {
        Origin::Colleague { .. } => {
            crate::collab::started(node, resident).map_err(|failure| std::io::Error::other(failure.message))?
        }
        Origin::User => None,
    };
    let kind = started.as_ref().map(|started| started.callee.kind()).unwrap_or_default();
    let mut words = crate::colleagues::words(resident, town.as_ref(), &about.origin, false, kind);
    if let Some(started) = &started {
        words.push_str(&crate::colleagues::added_rules(started));
    }
    if kept == words { Ok(()) } else { fastctx_platform::disk::write(&path, words) }
}

/// Where a new session starts: its town's standing place, or, assisting
/// another account, its login's own place for that (`assisting_place`).
pub(super) fn start_dir(
    node: &Node,
    town: Option<&fastctx_types::TownName>,
    assisting: bool,
    env: &[(OsString, OsString)],
) -> Result<PathBuf, Failure> {
    if !assisting {
        return crate::colleagues::standing(node, town);
    }
    assisting_dir(node, env)
}

/// The login's place for sessions assisting another account, its word on
/// running without approvals brought in line first.
pub(super) fn assisting_dir(node: &Node, env: &[(OsString, OsString)]) -> Result<PathBuf, Failure> {
    let user_home = fastctx_platform::user_home().map_err(|error| Failure::new(error.to_string()))?;
    assisting_place::place(node.world.path(), env, &user_home)
        .map_err(|error| Failure::new(format!("preparing the place an assisting session starts in: {error}")))
}

/// Where a session is resumed from: the directory it was opened in, as its
/// registration says, so its own tools go on working there; the World's
/// directory where it was opened in the user's home, which Claude Code
/// cannot keep trusted, or where nothing says.
pub(crate) fn resume_dir(node: &Node, session: &str) -> PathBuf {
    let opened = exchange::registration(&exchange::sessions(node.world.path()).join(session))
        .ok()
        .flatten()
        .and_then(|registration| registration.cwd)
        .map(PathBuf::from)
        .filter(|directory| fastctx_platform::disk::is_dir(directory));
    let home = fastctx_platform::user_home().ok();
    match opened {
        Some(directory) if home.as_deref().is_none_or(|home| !crate::homes::same_dir(&directory, home)) => directory,
        _ => node.world.path().to_path_buf(),
    }
}

/// The `claude` command, where to run it, and the environment it gets: the
/// user's own, as for every program the node starts, naming the home of the
/// account it works in when that is not the default one: a session, its
/// supervisor and every command about it must see the same home.
#[derive(Clone)]
struct Command {
    program: PathBuf,
    cwd: PathBuf,
    env: Vec<(OsString, OsString)>,
}

fn command(node: &Node, home: Option<&Path>) -> Result<Command, Failure> {
    let mut env = environment()?;
    if let Some(home) = home {
        crate::homes::listed(node, "claude", Some(home))?;
        env.retain(|(name, _)| !name.eq_ignore_ascii_case("CLAUDE_CONFIG_DIR"));
        env.push(("CLAUDE_CONFIG_DIR".into(), home.as_os_str().to_owned()));
    }
    let program = self::program().ok_or_else(|| {
        Failure::new(format!("Claude Code is not installed on {}: no claude command", node.machine()))
    })?;
    let cwd =
        fastctx_platform::user_home().map_err(|error| Failure::new(format!("finding the home directory: {error}")))?;
    Ok(Command { program, cwd, env })
}

/// The `claude` command the World runs, for every Claude Code command it
/// runs, including agents installed since the service started.
pub(crate) fn program() -> Option<PathBuf> {
    background::find(std::env::var_os("PATH").as_ref())
}

pub(crate) fn environment() -> Result<Vec<(OsString, OsString)>, Failure> {
    let mut env = fastctx_platform::world_process_environment()
        .map_err(|error| Failure::new(format!("reading the user's environment: {error}")))?;
    fastctx_hosts::search_path::extend(&mut env);
    // A `claude --bg` may start Claude Code's daemon, whose environment every
    // later background session gets, the user's own included. Nothing of the
    // World goes into it: sessions are known by their ids, and the plugin
    // names its World itself.
    env.retain(|(name, _)| {
        !["FASTCTX_RESIDENT", "FASTCTX_HOME", "FASTCTX_COLLEAGUE"].iter().any(|world| name.eq_ignore_ascii_case(world))
    });
    Ok(env)
}

/// Opens a Claude Code background session on this machine for the user
/// typing on `typed_on`, with their words as its first.
pub async fn open_here(
    node: &Arc<Node>,
    typed_on: &MachineName,
    opened: crate::talk::Opened,
    town: Option<TownName>,
    text: String,
    mut options: fastctx_types::agents::SessionOptions,
    attachments: Vec<fastctx_types::attachments::Attachment>,
) -> Result<(ResidentId, Landed), Failure> {
    if let Some(town) = &town {
        crate::town::access::ready(node, &opened.acting, town).await?;
    }
    // Nothing of the conversation is made for a Claude Code that cannot
    // run it, nor on a model its login does not offer.
    let launching = command(node, opened.home.as_deref())?;
    oldest::check(node, &launching).await?;
    crate::logins::claude_catalog::prepare(node, opened.home.as_deref()).await;
    let offering = crate::logins::models::Offering::of(node, opened.home.as_deref())?;
    // It starts on a model named in full (`world-gui.md`, 对话): the one
    // asked for, which the login must offer, else the account's own choice
    // when the login offers it, else the login's first.
    let model = match options.model.take() {
        Some(model) => {
            offering.require(&model)?;
            model
        }
        None => {
            crate::profile::session::ready(node, &opened.acting).await?;
            let profile = crate::profile::session::get(node, &opened.acting);
            offering.starting(profile.claude.get("model").and_then(serde_json::Value::as_str))?
        }
    };
    options.reasoning_effort = offering.effort_for(&model, options.reasoning_effort.take());
    options.model = Some(model);
    let agent = AgentName::try_from("claude").expect("a valid agent name");
    let (id, _opening) = crate::attachments::opening(node, &agent, &opened.acting, town.as_ref(), &attachments).await?;
    crate::placement::location::speaking(node, &id, typed_on)?;
    crate::focus::open(node, &node.world.conversation(&id), &opened.acting, &opened.focus).await?;
    let _birth = crate::here::born(node, &id, opened.acting.clone(), Origin::User, "claude", opened.home.as_deref())
        .private_chat(options.private_chat);
    // A login assisting another account starts without the browser of this
    // machine (`background::Start::assisting`), as kept now.
    crate::profile::session::ready(node, &opened.acting).await?;
    crate::assists::host::starting(node, &id, &opened.acting)?;
    let (words, heard) = crate::colleagues::instructions(
        node,
        &id,
        town.as_ref(),
        &Origin::User,
        &opened.acting,
        false,
        Default::default(),
    )
    .await?;
    // What it is told of its machines and folders its plugin adds to the
    // first message's context, from the session's own directory.
    crate::focus::open(node, &node.world.conversation(&id), &opened.acting, &opened.focus).await?;
    let born_at = Timestamp::now();
    let about = About {
        side: false,
        forked_from: None,
        private_chat: options.private_chat,
        mcp_off: options.mcp_off.clone(),
        idle_compaction: Default::default(),
        id: id.clone(),
        host: Host { agent, client: "claude-code".to_string(), version: String::new() },
        machine: node.machine(),
        born_at,
        origin: Origin::User,
        session: None,
        world_started: true,
        native_resumed: false,
        model: None,
        acting: opened.acting,
        focus: opened.focus,
        home: opened.home,
        login: opened.login,
        born_as: Some(opened.born_as),
        callee: None,
        born_shared: crate::timeline::born_shared::now(node),
    };
    // Its first turn takes a turn of its login like any other's: with none
    // free, it waits in line with its first words (`queued`).
    let admitted = crate::turn_slots::admit(node, &id, &about);
    let now = Now {
        activity: if admitted.is_ok() { Activity::Busy } else { Activity::Idle },
        since: born_at,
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
    };
    if let Some(town) = &town {
        crate::town::access::check(node, &about.acting, town)?;
    }
    node.residents
        .create(&node.world, about, town.clone(), now)
        .map_err(|error| Failure::new(format!("recording the session: {error}")))?;
    crate::context::instructed(node, &id, &heard).await.map_err(|error| Failure::new(error.to_string()))?;
    node.residents.set_instructed(&id, heard);
    crate::session_options::keep(node, &id, &options).await?;
    let directory = node.world.conversation(&id);
    let settings = directory.claude_settings();
    let instructions = directory.claude_instructions();
    let written = fastctx_platform::disk::write(&settings, settings_json(&id))
        .and_then(|()| fastctx_platform::disk::write(&instructions, words));
    written.map_err(|error| Failure::new(format!("writing the session's settings: {error}")))?;
    // Its files other than images go where the user chose, as later words'
    // do.
    let attachments = crate::attachments::place(node, &id, attachments, opened.files_on.as_ref()).await?;
    // The first words go in as the prompt the session starts with, which it
    // reads as the user's: they are. They are kept until its first turn
    // takes them, so whoever follows them knows which turn that is.
    let first = Pending {
        delivery: crate::attachments::delivery(typed_on, text, attachments, None),
        readers: Vec::new(),
        state: PendingState::Waking,
        working: false,
        session: None,
        // The session it starts is the first to have them.
        since: Some(Timestamp::now()),
    };
    let (keeping_directory, first_input) = (directory.clone(), first.clone());
    fastctx_platform::task::spawn_blocking(move || crate::inbox::keep(&keeping_directory, &first_input))
        .await
        .map_err(|error| Failure::new(error.to_string()))?
        .map_err(|error| Failure::new(format!("keeping the first words: {error}")))?;
    if let Err(queued) = admitted {
        queued::mark(&directory).map_err(|error| Failure::new(format!("keeping the first turn in line: {error}")))?;
        queued::wait(node, id.clone());
        return Ok((id, queued.landed()));
    }
    // What starting it needs is read before Claude Code is asked anything:
    // where that fails, as where the right it was opened by does not stand
    // now, it goes back in line as a first turn waiting for its login does,
    // asked again as that one is, its first words kept (codex-87c8bbd9).
    let prepared = match prepare_launch(node, &id).await {
        Ok(prepared) => prepared,
        Err(failure) => return Ok((id.clone(), back_in_line(node, &id, failure)?)),
    };
    let landed = begin_launch(node, &id, prepared).await?;
    Ok((id, landed))
}

/// A new conversation's first turn that could not be started though it had
/// its login's turn, nothing asked of Claude Code: idle, its login's turn let
/// go of, in line as one waiting for its login, its first words kept.
fn back_in_line(node: &Arc<Node>, id: &ResidentId, failure: Failure) -> Result<Landed, Failure> {
    node.log.line(format_args!("lifecycle {id}: its first session waits: {}", failure.message));
    // Marked in line first, so that a node stopped meanwhile finds it there.
    // Where it cannot be, it waits all the same while the node runs, idle,
    // its login's turn let go of, and that is said: it is waiting, not
    // failed, as its opener is told, for it may still be started
    // (codex-87c8bbd9's seventh and eighth looks).
    let mut why = failure.message;
    if let Err(error) = queued::mark(&node.world.conversation(id)) {
        node.log.line(format_args!("lifecycle {id}: marking its first turn as waiting: {error}"));
        why.push_str(&format!(
            "; it waits while this node runs, but could not be marked as waiting, so a node stopped meanwhile would not start it: {error}"
        ));
    }
    let idle = node.residents.change_now(&node.world, id, |now| {
        now.activity = Activity::Idle;
        now.since = Timestamp::now();
    });
    if let Err(error) = idle {
        // Its line makes it idle again as it waits (`queued::wait`).
        node.log.line(format_args!("lifecycle {id}: letting its first turn wait idle: {error}"));
    }
    if let Some((about, _)) = node.residents.about(id) {
        crate::turn_slots::unstarted(node, id, &about);
    }
    queued::wait(node, id.clone());
    Ok(Landed::Waiting { why: Some(why), answered: true })
}

/// What starting a new conversation's session needs, read before anything is
/// asked of Claude Code: a failure here has reached no host, and the first
/// turn can be started again later as it stands.
pub(super) struct Prepared {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    assisting: bool,
    options: fastctx_types::agents::SessionOptions,
    directory: ConversationDir,
    mcp: PathBuf,
    cwd: PathBuf,
    first: Pending,
    text: String,
}

pub(super) async fn prepare_launch(node: &Arc<Node>, id: &ResidentId) -> Result<Prepared, Failure> {
    let (node, id) = (node.clone(), id.clone());
    fastctx_platform::task::spawn_blocking(move || prepare_launch_now(&node, &id))
        .await
        .map_err(|error| Failure::new(error.to_string()))?
}

fn prepare_launch_now(node: &Arc<Node>, id: &ResidentId) -> Result<Prepared, Failure> {
    let (about, town) = node.residents.about(id).ok_or_else(|| Failure::new(format!("{id} was deleted")))?;
    let Command { program, env, .. } = command(node, about.home.as_deref())?;
    // It is born in the login its first session is started in, as that is
    // started, waiting for a turn of its login or not (codex-d1962125).
    // What it was born as stays what it was born as, waiting for a turn of
    // its login or not: one opened under an assistance since ended is that
    // assistance's, and goes with it as it ends (design-forget-account-v2.md
    // F2/F3, its first turn queued or not).
    let unstarted = about.session.is_none();
    if unstarted {
        // It is started only while the account it was opened for may still
        // start it here, and is still that account (codex-87c8bbd9), and by
        // an assistance only in a host kept apart, as its host was made
        // where that is decided already, before it is decided now.
        crate::assists::may_still_start(node, &about, crate::assists::host::kept(node, id)?)?;
        let login = crate::logins::ids::claude_started(node, &env);
        node.residents
            .set_born_login(&node.world, id, login.clone())
            .map_err(|error| Failure::new(format!("recording the login {id} is born in: {error}")))?;
        crate::assists::evidenced(about.born_as.as_deref().unwrap_or_default(), login.as_ref())?;
    }
    let assisting = crate::assists::host::starting(node, id, &about.acting)?;
    // And as its host is made, which the account's right may have changed
    // since it was read (codex-87c8bbd9's seventh look).
    if unstarted {
        crate::assists::may_still_start(node, &about, Some(assisting))?;
    }
    let options = crate::session_options::read(node, id)?;
    let directory = node.world.conversation(id);
    let mcp = crate::profile::session::claude(node, id, true)?;
    let cwd = start_dir(node, town.as_ref(), assisting, &env)?;
    let first = crate::inbox::first(&directory, |pending| pending.state == PendingState::Waking)
        .map_err(|error| Failure::new(format!("reading {id}'s first words: {error}")))?
        .ok_or_else(|| Failure::new(format!("{id}'s first words are no longer kept")))?;
    let text = self::words(&first.delivery.notice, Some(&node.machine())).0;
    Ok(Prepared { program, env, assisting, options, directory, mcp, cwd, first, text })
}

/// Starts a prepared session with its first words: from here Claude Code is
/// asked, and a failure is settled with the first words.
pub(super) async fn begin_launch(node: &Arc<Node>, id: &ResidentId, prepared: Prepared) -> Result<Landed, Failure> {
    let Prepared { program, env, assisting, options, directory, mcp, cwd, first, text } = prepared;
    let settings = directory.claude_settings();
    let instructions = directory.claude_instructions();
    let plugin = claude::plugin_dir(node.world.path());
    node.claude.handing(id, &text);
    let world = node.world.path().to_path_buf();
    // Its first turn starts with its session: memory is freed for it first
    // (`memory_room`), holding nothing anyone else waits on.
    crate::memory_room::make_room(node, id).await;
    // Until the World knows which session this is, a Claude session's MCP
    // connection it cannot place waits, rather than becoming someone new.
    let _birth = node.claude.births.read().await;
    // Claude Code is asked to start it sharing that gate, by design.
    let _through = fastctx_platform::doing::held_through("claude-birth");
    // Read again as Claude Code is about to be asked, after the waits for
    // memory and for the births gate: nothing is asked where it may no
    // longer be started, which goes back in line, as not asked
    // (codex-87c8bbd9).
    if let Some((about, _)) = node.residents.about(id)
        && let Err(failure) = crate::assists::may_still_start(node, &about, Some(assisting))
    {
        drop(_birth);
        node.claude.unhanding(id, &text);
        return back_in_line(node, id, failure);
    }
    let began = first.since.unwrap_or(first.delivery.at);
    let since = move || Timestamp::now().as_millisecond().saturating_sub(began.as_millisecond());
    node.log.line(format_args!("lifecycle {id}: launching its first session, {} ms after it was opened", since()));
    // Read again in the worker, after the trust is written and just before
    // Claude Code is asked, each time it is (codex-87c8bbd9's seventh and
    // eighth looks).
    let handed = text.clone();
    let still = {
        let (node, id) = (node.clone(), id.clone());
        move || match node.residents.about(&id) {
            Some((about, _)) => crate::assists::may_still_start(&node, &about, Some(assisting)),
            None => Ok(()),
        }
    };
    let asked = fastctx_platform::task::spawn_blocking(fastctx_platform::doing::carried(move || {
        let start = background::Start {
            plugin: &plugin,
            settings: &settings,
            mcp: &mcp,
            instructions: &instructions,
            first_words: &text,
            model: options.model.as_deref(),
            reasoning_effort: options.reasoning_effort.as_deref(),
            assisting,
        };
        let args = background::start_args(&start);
        trust(&[world.as_path(), cwd.as_path()], &env)?;
        if let Err(refused) = still() {
            return Ok(Err(refused));
        }
        match background::claude(&program, &args, &cwd, &env) {
            // A Claude Code that was running can write its state back over
            // the trust a moment after it was written; a new session refused
            // for exactly that was not created, so it is started once more.
            Err(why) if why.contains(background::UNTRUSTED) => {
                trust(&[world.as_path(), cwd.as_path()], &env)?;
                if let Err(refused) = still() {
                    return Ok(Err(refused));
                }
                background::claude(&program, &args, &cwd, &env).map(Ok)
            }
            started => started.map(Ok),
        }
    }))
    .await
    .map_err(|error| Failure::new(format!("starting the session: {error}")))
    .and_then(|result| result.map_err(Failure::new));
    // Not asked, as it may no longer be started: nothing was made of it, and
    // it goes back in line as before it was asked.
    let printed = match asked {
        Ok(Err(refused)) => {
            drop(_birth);
            node.claude.unhanding(id, &handed);
            return back_in_line(node, id, refused);
        }
        Ok(Ok(printed)) => Ok(printed),
        Err(failure) => Err(failure),
    };
    let started = printed.and_then(|printed| {
        background::started(&printed).ok_or_else(|| {
            Failure::new(format!(
                "Claude Code started a session without saying which, so the World cannot follow it; it printed: {}",
                printed.trim()
            ))
        })
    });
    let short = match started {
        Ok(short) => short,
        Err(error) => {
            drop(_birth);
            return failed_wake(node, id, &directory, &first.delivery.id, error).await;
        }
    };
    node.log.line(format_args!(
        "lifecycle {id}: Claude Code started its first session, {} ms after it was opened",
        since()
    ));
    // The session is known by the start of its id until its mod reports the
    // whole of it, which may have happened already.
    node.residents
        .set_session(&node.world, id, &short, None, None)
        .map_err(|error| Failure::new(format!("recording which session {id} is: {error}")))?;
    drop(_birth);
    replay(node).await;
    startup::observe(node, id, first.delivery.id.clone(), false);
    Ok(Landed::Handed { id: first.delivery.id })
}

/// The World's directories where its sessions stand are trusted in Claude
/// Code, so it starts sessions there without asking (`world-projects.md`):
/// by the home the session starts with in `env`. Each gets a record of its
/// own. Claude Code finds trust by walking up from where a session stands,
/// but it also writes an untrusted record of its own for each directory a
/// session opens in, so the World does not lean on what a version reads
/// past that.
fn trust(directories: &[&Path], env: &[(OsString, OsString)]) -> Result<(), String> {
    let home =
        env.iter().find(|(name, _)| name.eq_ignore_ascii_case("CLAUDE_CONFIG_DIR")).map(|(_, value)| value.as_os_str());
    for directory in directories {
        claude::trust::ensure_trusted(directory, home)
            .map_err(|error| format!("trusting {} in Claude Code: {error}", directory.display()))?;
    }
    Ok(())
}

/// Takes back the trust `trust` gave `directory`, and whatever lies inside
/// it, in the login whose home is `home` (the user's default when `None`).
pub(crate) fn untrust(directory: &Path, home: Option<&Path>) -> Result<(), String> {
    let env = environment().map_err(|failure| failure.message)?;
    let configured = match home {
        Some(home) => Some(home.as_os_str().to_owned()),
        None => {
            env.into_iter().find(|(name, _)| name.eq_ignore_ascii_case("CLAUDE_CONFIG_DIR")).map(|(_, value)| value)
        }
    };
    let key = claude::trust::uninstall_key(directory).map_err(|error| error.to_string())?;
    claude::trust::remove_world_trust(configured.as_deref(), &key).map(|_| ()).map_err(|error| error.to_string())
}

/// Settings for a background session the World starts for the conversation
/// `id`: the host's limit on a tool answer opened past the World's own
/// (`world-view.md`, 一次给多少), its limit on a tool's description opened so
/// the whole of `run` reaches the model, the host's own shell, file and search tools
/// turned off, since the World's take their place, the session working in
/// place rather than in a worktree of its own directory, which no repository
/// it edits on any machine lives in, and the conversation, which its plugin
/// reads back from them when it starts. Claude Code's guess at the user's
/// next words is turned off: it asks the model again after every turn with
/// the whole conversation, on the model the session was started with, and
/// no interface of the World shows what comes back. The session runs without
/// approvals (`background::settings_args`), so nothing else needs allowing.
pub(crate) fn settings_json(id: &ResidentId) -> String {
    let mut settings = serde_json::json!({
        "env": {
            "MAX_MCP_OUTPUT_TOKENS": fastctx_hosts::claude::MAX_MCP_OUTPUT_TOKENS.to_string(),
            "CLAUDE_CODE_MAX_MCP_DESCRIPTION_LENGTH": fastctx_hosts::claude::MAX_MCP_DESCRIPTION_LENGTH.to_string(),
            "FASTCTX_CONVERSATION": id.as_str(),
            "CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION": "0",
        },
        "promptSuggestionEnabled": false,
        // The World compacts an idle conversation itself, as the user set
        // it (`crate::idle_compaction`): Claude Code's own does not as well.
        "idleCompaction": false,
        "permissions": {
            // The World's own tools take these places: its shell and files,
            // the plan, the goal, and background jobs for deferred work.
            // A session asks the user in its
            // answer, a colleague with `message_user` (`world-voice.md`).
            "deny": ["Bash", "PowerShell", "Read", "Write", "Edit", "MultiEdit", "NotebookEdit", "Grep", "Glob",
                "TodoWrite", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "ProposeGoal",
                "SendUserMessage", "AskUserQuestion", "PushNotification", "CronCreate", "CronDelete", "CronList",
                "ScheduleWakeup"],
        },
        "worktree": { "bgIsolation": "none" },
    });
    // Claude Code lets root skip approvals only in a sandbox declared as
    // one: where the World's conversations run as root, they are declared
    // so, and skip them as they do everywhere.
    if fastctx_platform::user_id() == Some(0) {
        settings["env"]["IS_SANDBOX"] = "1".into();
    }
    serde_json::to_string_pretty(&settings).expect("JSON values serialize")
}
