//! Who lives on this machine: finding a session's resident or making one,
//! knowing who is here, and, for a session whose host tells the World when
//! it works, what it is doing and who is owed the end of its turn.
//!
//! A resident the World started is named in its environment. A Codex
//! session is recognised by its thread, which stays the same across MCP
//! connections. A Claude session is registered by its mod; its process
//! lifetime establishes presence. Other sessions are residents from their
//! first call, present while their connection stays open. One the World
//! started is here unless it is asleep.
//!
//! Who is owed the end of each running turn is kept in memory and written
//! through to its `now` on every change, so a node that restarts knows whom
//! to tell.
//!
//! A resident has one directory, its conversation's home; which project it
//! is in is one record there (`town`), so changing projects moves nothing.

pub(crate) mod activity;
pub(crate) mod cache;
mod departures;
mod outcome;
pub(crate) use outcome::Outcome;
mod records;
mod removal;
pub(crate) mod speaking;
mod tombstones;
pub use removal::removal;
pub(crate) use removal::{Takes, sealed_refusal, stopped_refusal};
pub use tombstones::Tombstone;

use fastctx_platform::sync::Mutex;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::path::PathBuf;

use fastctx_types::focus::Focus;
use fastctx_types::ipc::Failure;
use fastctx_types::layout::WorldDir;
use fastctx_types::residents::{About, Activity, Hints, Host, Now, Origin, Places, Whereabouts};
use fastctx_types::{Address, AgentName, MachineName, ResidentId, TownName};
use jiff::Timestamp;

pub use records::{
    append_message, last_action, last_action_before, read_about, read_now, read_places, read_removed, read_sealed,
    read_stopped, record_action, record_owned_action, record_seen, write_sealed, write_stopped,
};

/// How often the residents' lock is taken, and of that how often for one
/// resident's `now` alone: what reading `now` without it would spare.
static LOCKS: std::sync::LazyLock<&'static fastctx_platform::readings::Counter> =
    std::sync::LazyLock::new(|| fastctx_platform::readings::counter("residents.locks"));
static NOW_READS: std::sync::LazyLock<&'static fastctx_platform::readings::Counter> =
    std::sync::LazyLock::new(|| fastctx_platform::readings::counter("residents.now_reads"));
/// How often the residents' lock was held by another as it was asked for,
/// and how long those askings waited, in microseconds.
static CONTENDED: std::sync::LazyLock<&'static fastctx_platform::readings::Counter> =
    std::sync::LazyLock::new(|| fastctx_platform::readings::counter("residents.contended"));
static WAITED_US: std::sync::LazyLock<&'static fastctx_platform::readings::Counter> =
    std::sync::LazyLock::new(|| fastctx_platform::readings::counter("residents.waited_us"));
/// Conversations whose `now` could not be read as the node started.
static NOW_SET_ASIDE: std::sync::LazyLock<&'static fastctx_platform::readings::Counter> =
    std::sync::LazyLock::new(|| fastctx_platform::readings::counter("residents.now_set_aside"));

pub struct Residents {
    state: Mutex<State>,
    /// Moves whenever a resident may have changed: came, went, or changed
    /// in what is kept of it (`changes`).
    changed: tokio::sync::watch::Sender<u64>,
    /// Where `changed` stood when it last moved for no resident's own
    /// change: what is shown of every one may have changed then.
    everyone: std::sync::atomic::AtomicU64,
    /// This machine's name now, which every resident living here is told as
    /// living on, whatever the machine was called when it was born.
    here: fastctx_platform::sync::RwLock<Option<fastctx_types::MachineName>>,
    speaking: crate::leases::Registry<ResidentId, speaking::Speaking>,
    /// Remote requesters' departures and returns, kept outside the cache.
    departed: departures::Departures,
    /// Held while a resident's records are written, one change after
    /// another: never the residents' lock, which no disk is waited for under.
    writing: crate::leases::Registry<ResidentId, Mutex<()>>,
    paying: crate::leases::Registry<ResidentId, fastctx_platform::doing::Mutex<()>>,
    management: crate::leases::Registry<ResidentId, fastctx_platform::doing::RwLock<()>>,
    /// Whether some conversation's records could not be read when the node
    /// started: what looks like nobody's may be its.
    unread: bool,
}

struct State {
    live: cache::Cache,
    /// Codex thread id to the resident it is.
    threads: cache::Index,
    current_sessions: cache::Index,
    inboxes: cache::Index,
    /// The colleagues each asker started, kept as residents are admitted:
    /// a resident's origin never changes, and finding them by walking every
    /// resident on record read the whole history back from disk each time
    /// a session left.
    colleagues: HashMap<Address, Vec<ResidentId>>,
    /// Residents being deleted, with how many deletions of each are under
    /// way: they take nothing new while their turn and commands stop.
    deleting: HashMap<ResidentId, usize>,
    /// Residents whose deletion went past what can be undone and is being
    /// finished: they take nothing new until it is.
    condemned: std::collections::HashSet<ResidentId>,
    tombstones: tombstones::Tombstones,
    /// Ids given to residents whose records are being written: no other
    /// is given them meanwhile.
    born: std::collections::HashSet<ResidentId>,
}

impl State {
    /// Puts a resident in the cache and, when it is a colleague, under the
    /// one who asked for it.
    fn admit(&mut self, live: Live) {
        let id = live.about.id.clone();
        if let Origin::Colleague { asked_by, .. } = &live.about.origin {
            let started = self.colleagues.entry(asked_by.clone()).or_default();
            if !started.contains(&id) {
                started.push(id.clone());
            }
        }
        self.live.insert(id, live);
    }

    fn record_session(&self, before: Option<&str>, after: &str) {
        if before == Some(after) {
            return;
        }
        if let Some(before) = before {
            let count = self.current_sessions.get::<u64>(before).expect("recorded session");
            if count == 1 {
                self.current_sessions.remove(&before);
            } else {
                self.current_sessions.insert(before, count - 1);
            }
        }
        let count = self.current_sessions.get::<u64>(after).unwrap_or(0);
        self.current_sessions.insert(after, count + 1);
    }

    /// A resident that held `session` is no longer on record.
    fn forget_session(&self, session: &str) {
        match self.current_sessions.get::<u64>(session) {
            Some(count) if count > 1 => self.current_sessions.insert(session, count - 1),
            Some(_) => self.current_sessions.remove(&session),
            None => {}
        }
    }
}

struct StateGuard<'a>(std::sync::MutexGuard<'a, State>, &'a tokio::sync::watch::Sender<u64>);

impl std::ops::Deref for StateGuard<'_> {
    type Target = State;
    fn deref(&self) -> &State {
        &self.0
    }
}

impl std::ops::DerefMut for StateGuard<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.0
    }
}

impl Drop for StateGuard<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.0.live.release();
        }
        // Said under the lock, each with where the count came to: who asks
        // which of them changed (`changed_since`) waits for the lock, and
        // finds every one told so far.
        let touched = self.0.live.take_touched();
        if !touched.is_empty() {
            let live = &mut self.0.live;
            self.1.send_modify(|changes| {
                *changes = changes.wrapping_add(1);
                live.stamp(touched, *changes);
            });
        }
    }
}

/// Which residents may have changed since `changes` stood somewhere
/// (`Residents::changed_since`).
pub(crate) struct Changed {
    /// Where `changes` stands now: what to ask from next.
    pub at: u64,
    /// What is shown of every resident may have changed, not of some alone.
    pub everyone: bool,
    /// Those that may have changed, where not everyone.
    pub residents: Vec<ResidentId>,
}

impl Changed {
    /// Whether `id` may have changed.
    pub(crate) fn has(&self, id: &ResidentId) -> bool {
        self.everyone || self.residents.contains(id)
    }

    /// Whether anything did.
    pub(crate) fn any(&self) -> bool {
        self.everyone || !self.residents.is_empty()
    }
}

/// A town a resident lived in and moved away from.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Former {
    pub id: ResidentId,
    pub town: Option<TownName>,
    pub to: Option<TownName>,
    pub at: Timestamp,
}

/// What a resident has been told of the town it lives in: the town, and
/// how far into its ledger.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Heard {
    #[serde(default)]
    pub scratch: Option<crate::scratch::Receipt>,
    #[serde(default)]
    pub context: Option<crate::context::Receipt>,
    #[serde(default)]
    pub user_prompt: Option<String>,
    pub town: Option<TownName>,
    pub ledger: u64,
}

impl Heard {
    /// Full context and scratch receipts have already been acknowledged by their
    /// durable stores. Runtime presence and compaction retain only town position.
    fn position(self) -> Self {
        Self { scratch: None, context: None, user_prompt: None, town: self.town, ledger: self.ledger }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Live {
    removed: Option<Timestamp>,
    /// Sealed for good: it takes nothing new again (`risk`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed: Option<fastctx_types::risk::Sealed>,
    /// Its work stopped for good, the conversation it worked for sealed: it
    /// takes nothing new again (`risk::stops`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stopped: Option<fastctx_types::risk::Stopped>,
    /// Invalidates background eligibility after an archive or restore in this process.
    #[serde(default)]
    availability_revision: u64,
    about: About,
    places: Places,
    /// A Claude session's inbox address, for commands from its native shell.
    inbox: Option<String>,
    /// Open connections the resident arrived on.
    connections: usize,
    /// Observed host runtime, independent of the conversation's availability.
    #[serde(default, alias = "claude_here")]
    host_present: bool,
    now: Option<Now>,
    /// For each turn running, whose words went into it.
    owed: HashMap<String, BTreeSet<Address>>,
    /// Held while words go into its session until the turn they joined is
    /// known and owed, and while a turn's end is taken: so a turn's end goes
    /// to exactly those whose words went into it.
    /// `None` until it is told who and where it is.
    heard: Option<Heard>,
    /// What the instructions its session started with tell it of its town,
    /// which is all it knows of it after compacting; `None` for a session
    /// that started with none of the World's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instructed: Option<Heard>,
    /// When its host last told of its context compacted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compacted_at: Option<Timestamp>,
}

impl Live {
    fn new(about: About, places: Places, now: Option<Now>) -> Self {
        let owed = now
            .iter()
            .flat_map(|now| now.owed.iter())
            .map(|(turn, readers)| (turn.clone(), readers.iter().cloned().collect()))
            .collect();
        Self {
            removed: None,
            sealed: None,
            stopped: None,
            availability_revision: 0,
            about,
            places,
            inbox: None,
            connections: 0,
            host_present: false,
            now,
            owed,
            heard: None,
            instructed: None,
            compacted_at: None,
        }
    }

    fn town(&self) -> Option<TownName> {
        self.places.now().cloned()
    }
}

/// One resident on record, as `fastctx w` needs it.
pub struct OnRecord {
    pub entered_at: Option<Timestamp>,
    pub removed: Option<Timestamp>,
    pub sealed: Option<fastctx_types::risk::Sealed>,
    pub stopped: Option<fastctx_types::risk::Stopped>,
    pub id: ResidentId,
    pub town: Option<TownName>,
    pub here: bool,
    pub about: About,
    pub now: Option<Now>,
}

impl Residents {
    pub(crate) fn host_open(&self, id: &ResidentId) -> bool {
        self.lock_for(id).live.get(id).is_some_and(|live| live.host_present || live.connections > 0)
    }
    /// Reads every resident this machine has a record of. A record that
    /// cannot be read is reported and left as it is, but for a `now`: that
    /// one is set aside and its conversation starts from no state, so that
    /// one conversation's file keeps none of the others from loading.
    pub fn load(world: &WorldDir) -> io::Result<(Self, Vec<(PathBuf, io::Error)>)> {
        let departed = departures::Departures::load(world)?;
        let root = cache::prepare(world.path())?;
        let mut problems = Vec::new();
        let mut state = State {
            live: cache::Cache::new(root.join("residents"))?,
            threads: cache::Index::default(),
            current_sessions: cache::Index::default(),
            inboxes: cache::Index::default(),
            colleagues: HashMap::new(),
            deleting: HashMap::new(),
            condemned: std::collections::HashSet::new(),
            tombstones: tombstones::Tombstones::load(world, &mut problems)?,
            born: std::collections::HashSet::new(),
        };
        for kept in world.kept()? {
            let fastctx_types::layout::Kind::Home(id) = &kept.kind else { continue };
            // What a deletion stopped halfway left of it; the node finishes
            // that deletion (`data::delete::finish_interrupted`).
            if state.tombstones.of(id).is_some() {
                continue;
            }
            let directory = &kept.directory;
            // Files attached for a conversation not opened yet have a home
            // and no resident.
            if !fastctx_platform::disk::exists(directory.about())? {
                continue;
            }
            // A deletion that began before the node stopped is finished,
            // and it takes nothing new until then.
            if fastctx_platform::disk::exists(directory.path().join(crate::data::delete::INTENT))? {
                state.condemned.insert(id.clone());
            }
            let about = match records::read_about(directory) {
                Ok(about) if about.id == *id => about,
                Ok(about) => {
                    problems.push((directory.about(), io::Error::other(format!("it is the record of {}", about.id))));
                    continue;
                }
                Err(error) => {
                    problems.push((directory.about(), error));
                    continue;
                }
            };
            let places = match records::read_places(directory, &about) {
                Ok(places) => places,
                Err(error) => {
                    problems.push((directory.town(), error));
                    continue;
                }
            };
            let removed = match records::read_removed(directory) {
                Ok(removed) => removed,
                Err(error) => {
                    problems.push((directory.removed(), error));
                    continue;
                }
            };
            let sealed = match records::read_sealed(directory) {
                Ok(sealed) => sealed,
                Err(error) => {
                    problems.push((directory.sealed(), error));
                    continue;
                }
            };
            let stopped = match records::read_stopped(directory) {
                Ok(stopped) => stopped,
                Err(error) => {
                    problems.push((directory.stopped(), error));
                    continue;
                }
            };
            let now = match records::read_now(directory) {
                Ok(now) => now,
                Err(error) => {
                    NOW_SET_ASIDE.add(1);
                    let told = match records::set_aside_now(directory) {
                        Ok(aside) => format!("{error}; set aside as {}", aside.display()),
                        Err(moving) => format!("{error}; setting it aside: {moving}"),
                    };
                    problems.push((directory.now(), io::Error::new(error.kind(), told)));
                    None
                }
            };
            if let Some(session) = &about.session {
                state.threads.insert(session.clone(), about.id.clone());
                state.record_session(None, session);
            }
            // Whoever sat at the desk sat there for a turn the node that
            // stopped kept; the desk is the new node's to see afresh.
            let mut now = now;
            if let Some(now) = &mut now {
                now.desk = false;
                // Older nodes projected a retired host as a sleeping user
                // conversation. Preserve its last activity time during migration.
                if about.world_started && matches!(about.origin, Origin::User) && now.activity == Activity::Asleep {
                    now.activity = Activity::Idle;
                    // Made again at the next start where it cannot be written.
                    if let Err(error) = records::write_now(directory, now) {
                        problems.push((directory.now(), error));
                    }
                }
                // A departure may have been committed before the node stopped
                // halfway through putting its idle colleagues to sleep.
                if removed.is_none()
                    && now.activity == Activity::Idle
                    && let Origin::Colleague { asked_by, .. } = &about.origin
                    && departed.get(asked_by)
                {
                    now.activity = Activity::Asleep;
                    if let Err(error) = records::write_now(directory, now) {
                        problems.push((directory.now(), error));
                    }
                }
            }
            // Who is owed the turns the node stopped under: they are told how
            // those turns ended once the node is up (`unfinished`).
            let mut live = Live::new(about, places, now);
            live.removed = removed;
            live.sealed = sealed;
            live.stopped = stopped;
            state.admit(live);
            state.live.release();
        }
        Ok((
            Self {
                state: Mutex::new(state),
                changed: tokio::sync::watch::channel(0).0,
                everyone: Default::default(),
                here: Default::default(),
                speaking: Default::default(),
                departed,
                writing: Default::default(),
                paying: Default::default(),
                management: Default::default(),
                unread: !problems.is_empty(),
            },
            problems,
        ))
    }

    /// Whether every conversation's records were read when the node started.
    pub(crate) fn all_read(&self) -> bool {
        !self.unread
    }

    /// The resident `id` lives in `town` from now on. Returns whether it
    /// moved: it may live there already.
    pub fn enter(&self, world: &WorldDir, id: &ResidentId, town: &TownName) -> io::Result<bool> {
        self.relocate(world, id, Some(town))
    }

    /// The resident `id` is in `town` from now on, or in no project. Only its
    /// `town` record changes, in one write: the move is done or not done.
    pub fn relocate(&self, world: &WorldDir, id: &ResidentId, town: Option<&TownName>) -> io::Result<bool> {
        self.active(id).map_err(io::Error::other)?;
        self.relocate_kept(world, id, town)
    }

    /// Changes only project membership, including that of an archived conversation.
    pub(crate) fn relocate_kept(&self, world: &WorldDir, id: &ResidentId, town: Option<&TownName>) -> io::Result<bool> {
        let writing = self.writing(id);
        let _written = writing.lock_for_io();
        let mut places = {
            let mut state = self.lock();
            let Some(live) = state.live.get(id) else {
                return Err(io::Error::new(io::ErrorKind::NotFound, format!("no resident {id} lives here")));
            };
            live.places.clone()
        };
        if !places.enter(town.cloned(), Timestamp::now()) {
            return Ok(false);
        }
        let directory = world.conversation(id);
        let bytes = serde_json::to_vec_pretty(&places).map_err(io::Error::other)?;
        let published = fastctx_platform::atomic::publish_checked(
            &directory.town(),
            &bytes,
            fastctx_platform::Permissions::Private,
            true,
            || Ok(()),
        );
        if published.as_ref().is_ok() || published.as_ref().is_err_and(|failure| failure.published) {
            let mut state = self.lock();
            if let Some(live) = state.live.get_mut(id) {
                live.places = places;
            }
        }
        published.map(|()| true).map_err(|failure| failure.error)
    }

    /// Held while `id`'s records are written (`writing`).
    fn writing(&self, id: &ResidentId) -> crate::leases::Lease<ResidentId, Mutex<()>> {
        self.writing.get_or_insert_with(id, || Mutex::new(()))
    }

    /// Where residents lived before they moved.
    pub fn former(&self) -> Vec<Former> {
        let ids = self.lock().live.ids();
        ids.flat_map(|id| {
            self.lock_for(&id).live.get(&id).map(|live| former(&live.about.id, &live.places)).unwrap_or_default()
        })
        .collect()
    }

    /// What the resident has been told of where it lives.
    pub fn heard(&self, id: &ResidentId) -> Option<Heard> {
        self.lock_for(id).live.get(id).and_then(|live| live.heard.clone())
    }

    pub fn set_heard(&self, id: &ResidentId, heard: Heard) {
        if let Some(live) = self.lock_for(id).live.get_mut(id) {
            live.heard = Some(heard.position());
        }
    }

    /// The session of `id` starts with instructions that tell it `heard` of
    /// its town: it has heard that, and is back there when it compacts.
    pub fn set_instructed(&self, id: &ResidentId, heard: Heard) {
        let heard = heard.position();
        if let Some(live) = self.lock_for(id).live.get_mut(id) {
            live.heard = Some(heard.clone());
            live.instructed = Some(heard);
        }
    }

    /// Its host told of its context compacted, at `at`.
    pub fn compacted_at(&self, id: &ResidentId, at: Timestamp) {
        if let Some(live) = self.lock_for(id).live.get_mut(id) {
            live.compacted_at = Some(at);
            live.heard = live.instructed.clone();
        }
    }

    /// Compaction retains the opening instructions, not earlier tool-response notes.
    pub(crate) fn restore_opening_heard(&self, id: &ResidentId) {
        if let Some(live) = self.lock_for(id).live.get_mut(id) {
            live.heard = live.instructed.clone();
        }
    }

    /// When its host last told of its context compacted.
    pub fn last_compaction(&self, id: &ResidentId) -> Option<Timestamp> {
        self.lock_for(id).live.get(id).and_then(|live| live.compacted_at)
    }

    /// A tool reply was written. Concurrent replies must not move the
    /// cursor backwards or acknowledge news from a town the resident left.
    pub fn acknowledge_heard(&self, id: &ResidentId, heard: Heard) {
        if let Some(live) = self.lock_for(id).live.get_mut(id)
            && live.town() == heard.town
            && live.heard.as_ref().is_none_or(|prior| prior.town != heard.town || prior.ledger <= heard.ledger)
        {
            live.heard = Some(heard.position());
        }
    }

    fn lock(&self) -> StateGuard<'_> {
        LOCKS.add(1);
        if let Some(state) = self.state.try_lock() {
            return StateGuard(state, &self.changed);
        }
        CONTENDED.add(1);
        let began = std::time::Instant::now();
        let state = self.state.lock();
        WAITED_US.add(u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX));
        StateGuard(state, &self.changed)
    }

    /// The residents' lock, with `id` in memory: one put aside on disk is
    /// read back and decoded before the lock is taken, so that no one waits
    /// on it for the disk (`cache::Cache::aside`).
    fn lock_for(&self, id: &ResidentId) -> StateGuard<'_> {
        let state = self.lock();
        let Some(aside) = state.live.aside(id) else { return state };
        drop(state);
        let read = aside.read();
        let mut state = self.lock();
        state.live.install(id, read);
        state
    }

    /// Moves whenever a resident may have changed.
    pub fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// Which residents may have changed since `changes` stood at `seen`,
    /// and where it stands now: what one who follows `changes` asks, so
    /// that it looks again only at those. `seen` 0 asks of all there are.
    pub(crate) fn changed_since(&self, seen: u64) -> Changed {
        let state = self.state.lock();
        let at = *self.changed.borrow();
        let everyone = seen == 0 || self.everyone.load(std::sync::atomic::Ordering::SeqCst) > seen;
        let stamped = if everyone { None } else { state.live.stamped_since(seen) };
        Changed { at, everyone: stamped.is_none(), residents: stamped.unwrap_or_default() }
    }

    /// Wake viewers of this inbox without loading or rewriting its resident.
    pub(crate) fn pending_changed(&self, id: &ResidentId) {
        self.lock().live.pending_changed(id);
    }

    /// Moves `changes` though no resident changed: what is shown of them
    /// did, as when the workbench opened or closed in their login.
    pub(crate) fn touch(&self) {
        self.moved_for_everyone();
    }

    fn moved_for_everyone(&self) {
        self.changed.send_modify(|changes| {
            *changes = changes.wrapping_add(1);
            self.everyone.store(*changes, std::sync::atomic::Ordering::SeqCst);
        });
    }

    /// Reconnects a known session or admits one the local user opened without a World identity.
    pub fn arrive(
        &self,
        world: &WorldDir,
        machine: &MachineName,
        host: Host,
        hints: Hints,
    ) -> Result<Whereabouts, Failure> {
        let mut state = self.lock();
        if let Some(resident) = hints.resident {
            return match state.live.get_mut(&resident) {
                Some(live) => {
                    // Refused for good before for now, as `Residents::active` does.
                    if live.sealed.is_some() {
                        return Err(removal::sealed_refusal(&resident));
                    }
                    if live.stopped.is_some() {
                        return Err(removal::stopped_refusal(&resident));
                    }
                    if live.removed.is_some() {
                        return Err(removal::refused(&resident));
                    }
                    live.connections += 1;
                    // A thread of its own that is not the conversation's is
                    // one of its subagents, which shares its configuration.
                    let subagent = hints
                        .thread
                        .as_deref()
                        .is_some_and(|thread| live.about.session.as_deref().is_some_and(|own| own != thread));
                    Ok(Whereabouts { resident, town: live.town(), machine: None, subagent })
                }
                None => Err(Failure::new(format!(
                    "this session says it is {resident}, but {machine} has no record of that resident"
                ))),
            };
        }
        if let Some(thread) = &hints.thread
            && let Some(resident) = state.threads.get::<ResidentId>(thread)
            && let Some(live) = state.live.get_mut(&resident)
        {
            // Refused for good before for now, as `Residents::active` does.
            if live.sealed.is_some() {
                return Err(removal::sealed_refusal(&resident));
            }
            if live.stopped.is_some() {
                return Err(removal::stopped_refusal(&resident));
            }
            if live.removed.is_some() {
                return Err(removal::refused(&resident));
            }
            live.connections += 1;
            return Ok(Whereabouts { resident, town: live.town(), machine: None, subagent: false });
        }
        if let Some(resident) = hints.was {
            let live = state.live.get_mut(&resident).ok_or_else(|| {
                fastctx_types::authorization::Denial::new(
                    fastctx_types::authorization::DenialReason::NoSubject,
                    "the session's previous resident is not registered",
                )
            })?;
            // Refused for good before for now, as `Residents::active` does.
            if live.sealed.is_some() {
                return Err(removal::sealed_refusal(&resident));
            }
            if live.stopped.is_some() {
                return Err(removal::stopped_refusal(&resident));
            }
            if live.removed.is_some() {
                return Err(removal::refused(&resident));
            }
            live.connections += 1;
            return Ok(Whereabouts { resident, town: live.town(), machine: None, subagent: false });
        }
        let resident = new_id(&host.agent, &state)?;
        state.born.insert(resident.clone());
        drop(state);
        let about = About {
            side: false,
            forked_from: None,
            private_chat: false,
            mcp_off: Default::default(),
            idle_compaction: Default::default(),
            id: resident.clone(),
            host,
            machine: machine.clone(),
            born_at: Timestamp::now(),
            origin: Origin::User,
            session: hints.thread.clone(),
            world_started: false,
            native_resumed: false,
            model: None,
            acting: fastctx_types::access::Acting::Here,
            focus: Default::default(),
            home: hints.home,
            // A session the user opened: which login it runs in, the World did not choose.
            login: None,
            // For those logged in on this computer.
            born_as: Some(Vec::new()),
            callee: None,
            born_shared: Default::default(),
        };
        let places = Places::born(None, about.born_at);
        let created = records::create(&world.conversation(&resident), &about, &places);
        let mut state = self.lock();
        state.born.remove(&resident);
        created.map_err(|error| Failure::new(format!("recording a new resident: {error}")))?;
        if let Some(thread) = hints.thread {
            state.record_session(None, &thread);
            state.threads.insert(thread, resident.clone());
        }
        let mut live = Live::new(about, places, None);
        live.connections = 1;
        state.admit(live);
        Ok(Whereabouts { resident, town: None, machine: None, subagent: false })
    }

    /// A connection that residents arrived on has closed. Returns those of
    /// them the user opened that are no longer here.
    pub fn left(&self, residents: &[ResidentId]) -> Vec<ResidentId> {
        let mut state = self.lock();
        let mut gone = Vec::new();
        for resident in residents {
            if let Some(live) = state.live.get_mut(resident) {
                live.connections = live.connections.saturating_sub(1);
                if !here(live) && !live.about.world_managed() {
                    gone.push(resident.clone());
                }
            }
        }
        gone
    }

    /// Records a resident the World started, with what it is doing.
    pub fn create(&self, world: &WorldDir, about: About, town: Option<TownName>, now: Now) -> io::Result<()> {
        let directory = world.conversation(&about.id);
        let places = Places::born(town, about.born_at);
        records::create(&directory, &about, &places)?;
        // Files attached before it was opened are its own now.
        match fastctx_platform::disk::remove_file(directory.draft()) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let recorded = records::write_now(&directory, &now);
        let mut state = self.lock();
        if let Some(session) = &about.session {
            state.threads.insert(session.clone(), about.id.clone());
            state.record_session(None, session);
        }
        // The durable identity already exists even if its initial activity
        // could not be written. Retain it so a retry cannot create a second one.
        state.admit(Live::new(about, places, recorded.as_ref().ok().map(|()| now)));
        recorded
    }

    /// The resident whose Claude session has the inbox address `inbox`.
    pub fn resident_of_inbox(&self, inbox: &str) -> Option<ResidentId> {
        self.lock().inboxes.get(&inbox)
    }

    /// The mod's inbox address identifies commands from the host's native
    /// shell. MCP calls never use it as identity evidence.
    pub fn set_inbox(&self, id: &ResidentId, inbox: String) {
        let mut state = self.lock();
        let prior = state.live.get(id).and_then(|live| live.inbox.clone());
        if let Some(prior) = prior
            && state.inboxes.get::<ResidentId>(&prior).as_ref() == Some(id)
        {
            state.inboxes.remove(&prior);
        }
        state.inboxes.insert(&inbox, id);
        if let Some(live) = state.live.get_mut(id) {
            live.inbox = Some(inbox);
        }
    }

    pub(crate) fn host_present(&self, id: &ResidentId) -> bool {
        self.lock_for(id).live.get(id).is_some_and(|live| live.host_present)
    }

    /// Updates host presence and says whether a user-opened resident left.
    pub(crate) fn set_host_present(&self, id: &ResidentId, present: bool) -> bool {
        if let Some(live) = self.lock_for(id).live.get_mut(id) {
            let was_here = here(live);
            live.host_present = present;
            return was_here && !here(live) && !live.about.world_managed();
        }
        false
    }

    /// The resident's session is `session` on its host: its `about` says so
    /// from now on, with the model and version the host gave.
    pub fn set_session(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        session: &str,
        model: Option<String>,
        version: Option<String>,
    ) -> io::Result<()> {
        if !self.knows(id) {
            return Ok(());
        }
        let prior_session = std::cell::Cell::new(None);
        let changed = self.change_about(world, id, |about| {
            if about.removed {
                return false;
            }
            prior_session.set(about.about.session.clone());
            about.about.session = Some(session.to_string());
            if model.is_some() {
                about.about.model = model;
            }
            if let Some(version) = version {
                about.about.host.version = version;
            }
            true
        })?;
        if changed {
            let state = self.lock();
            state.record_session(prior_session.take().as_deref(), session);
            state.threads.insert(session.to_string(), id.clone());
        }
        Ok(())
    }

    /// Changes `id`'s `about` as `change` says, when it says it may: the
    /// record written first, outside the residents' lock, then kept. Whether
    /// it changed.
    fn change_about(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        change: impl FnOnce(&mut Changing) -> bool,
    ) -> io::Result<bool> {
        let writing = self.writing(id);
        let _written = writing.lock_for_io();
        let mut changing = {
            let mut state = self.lock();
            let Some(live) = state.live.get(id) else { return Err(io::Error::other("unknown conversation")) };
            Changing { about: live.about.clone(), removed: live.removed.is_some() }
        };
        let before = changing.about.clone();
        if !change(&mut changing) || changing.about == before {
            return Ok(false);
        }
        records::write_about(&world.conversation(id), &changing.about)?;
        let mut state = self.lock();
        if let Some(live) = state.live.get_mut(id) {
            live.about = changing.about;
        }
        Ok(true)
    }

    /// The login `id`'s first session is started in (`About::login`), as it
    /// is started: only until its session is known.
    pub(crate) fn set_born_login(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        login: Option<fastctx_types::logins::LoginId>,
    ) -> io::Result<()> {
        self.change_about(world, id, |changing| {
            if changing.removed || changing.about.session.is_some() {
                return false;
            }
            changing.about.login = login;
            true
        })
        .map(|_| ())
    }

    /// Persists the restoration contract before the first native resumption.
    pub(crate) fn set_native_resumed(&self, world: &WorldDir, id: &ResidentId) -> io::Result<()> {
        self.change_about(world, id, |changing| {
            changing.about.native_resumed = true;
            true
        })
        .map(|_| ())
    }

    /// The machines and folders the user points the resident `id` to from
    /// now on; whether they changed.
    pub fn set_focus(&self, world: &WorldDir, id: &ResidentId, focus: Focus) -> io::Result<bool> {
        if !self.knows(id) {
            return Ok(false);
        }
        self.change_about(world, id, |changing| {
            if changing.removed {
                return false;
            }
            changing.about.focus = focus;
            true
        })
    }

    pub fn set_mcp_off(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        off: std::collections::BTreeSet<String>,
    ) -> io::Result<()> {
        self.change_about(world, id, |changing| {
            changing.about.mcp_off = off;
            true
        })
        .map(|_| ())
    }

    pub fn set_idle_compaction(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        choice: fastctx_types::logins::idle::IdleChoice,
    ) -> io::Result<()> {
        self.change_about(world, id, |changing| {
            changing.about.idle_compaction = choice;
            true
        })
        .map(|_| ())
    }

    /// A new id for a resident of `agent`, unused on this machine.
    pub fn new_id(&self, agent: &AgentName) -> Result<ResidentId, Failure> {
        new_id(agent, &self.lock())
    }

    /// Learns the conversations the node's database keeps as deleted, whose
    /// tombstones here may be gone, and those let go whole to another
    /// machine, which may come back: their ids go to no new conversation.
    pub(crate) fn seal(&self, database: &fastctx_storage::Database) -> fastctx_storage::Result<()> {
        let (deleted, released) = tombstones::sealed(database)?;
        self.lock().tombstones.seal(deleted, released);
        Ok(())
    }

    /// Whether `id` was ever deleted from this machine.
    pub(crate) fn ever_deleted(&self, id: &ResidentId) -> bool {
        self.lock().tombstones.ever(id)
    }

    /// Whether the resident `id` lives on this machine, removed or not.
    pub fn knows(&self, id: &ResidentId) -> bool {
        self.lock().live.contains_key(id)
    }

    /// The town of the resident `id` living on this machine; `None` when no
    /// such resident lives here.
    pub fn town_of(&self, id: &ResidentId) -> Option<Option<TownName>> {
        self.lock_for(id).live.get(id).map(Live::town)
    }

    /// The original recorded machine, retained when a conversation directory is moved.
    pub(crate) fn birth_machine(&self, id: &ResidentId) -> Option<MachineName> {
        self.lock_for(id).live.get(id).map(|live| live.about.machine.clone())
    }

    pub fn about(&self, id: &ResidentId) -> Option<(About, Option<TownName>)> {
        self.lock_for(id).live.get(id).map(|live| (self.placed(live.about.clone()), live.town()))
    }

    /// This machine is called `name` now (`world-network.md`, 机器的名字).
    pub fn set_here(&self, name: fastctx_types::MachineName) {
        *self.here.write() = Some(name);
        self.moved_for_everyone();
    }

    /// `about` of a resident living here, on this machine as it is called
    /// now.
    fn placed(&self, mut about: About) -> About {
        if let Some(here) = &*self.here.read() {
            about.machine = here.clone();
        }
        about
    }

    pub fn now(&self, id: &ResidentId) -> Option<Now> {
        NOW_READS.add(1);
        self.lock_for(id).live.get(id).and_then(|live| live.now.clone())
    }

    pub fn resident_of_thread(&self, thread: &str) -> Option<ResidentId> {
        self.lock().threads.get(&thread)
    }

    pub fn records_for_session(&self, session: &str) -> u64 {
        self.lock().current_sessions.get(session).unwrap_or(0)
    }

    pub fn speaking(&self, id: &ResidentId) -> Option<speaking::Lease> {
        self.lock()
            .live
            .contains_key(id)
            .then(|| speaking::Lease::new(self.speaking.get_or_insert_with(id, || speaking::Speaking::new(id))))
    }

    /// Retain the caller's speech order for a worker that may outlive its future.
    pub(crate) fn keep_speaking(&self, id: &ResidentId) -> io::Result<std::sync::Arc<speaking::Held>> {
        speaking::Held::new(self.speaking.get(id).ok_or_else(|| io::Error::other("speech permit is unavailable"))?)
    }

    pub fn paying(
        &self,
        id: &ResidentId,
    ) -> Option<crate::leases::Lease<ResidentId, fastctx_platform::doing::Mutex<()>>> {
        self.lock().live.contains_key(id).then(|| self.paying.get_or_insert_with(id, || crate::ranked::paying(id)))
    }

    /// The ids of every resident here, without reading any of them.
    pub(crate) fn ids(&self) -> std::collections::HashSet<ResidentId> {
        self.lock().live.ids().collect()
    }

    /// Every resident on record.
    pub fn everyone(&self) -> impl Iterator<Item = OnRecord> + '_ {
        let ids = self.lock().live.ids();
        ids.filter_map(|id| self.on_record(&id))
    }

    /// One resident on record, read alone rather than found among everyone.
    pub fn on_record(&self, id: &ResidentId) -> Option<OnRecord> {
        let mut state = self.lock_for(id);
        state.live.get(id).map(|live| OnRecord {
            entered_at: live.places.stays.last().map(|stay| stay.from),
            id: id.clone(),
            removed: live.removed,
            sealed: live.sealed.clone(),
            stopped: live.stopped.clone(),
            town: live.town(),
            here: here(live),
            about: self.placed(live.about.clone()),
            now: live.now.clone(),
        })
    }

    /// Codex residents the World holds that were working when the node
    /// stopped, with the turn they ran (empty when none had started): their
    /// app-server stopped with the node. A Claude session runs on under
    /// Claude Code's own supervisor, and its turn ends as it ends.
    pub fn unfinished(&self) -> Vec<(ResidentId, String)> {
        let ids = self.lock().live.ids();
        ids.flat_map(|id| {
            let mut state = self.lock_for(&id);
            let Some(live) = state.live.get(&id).filter(|live| live.removed.is_none()) else { return Vec::new() };
            let mut turns: BTreeSet<String> = live.owed.keys().cloned().collect();
            if let Some(now) = &live.now
                && now.activity == Activity::Busy
                && let Some(turn) = &now.turn
            {
                turns.insert(turn.clone());
            }
            turns.into_iter().map(|turn| (live.about.id.clone(), turn)).collect::<Vec<_>>()
        })
        .collect()
    }

    /// Durably records a remote resident leaving or returning. Idle
    /// colleagues sleep before a departure can be acknowledged. `letter`
    /// names its hub and stable delivery id; an ask has no letter.
    pub fn set_departed(
        &self,
        world: &WorldDir,
        asker: &Address,
        departed: bool,
        letter: Option<(&str, &crate::letters::Identity)>,
    ) -> io::Result<()> {
        if self.departed.set(asker, departed, letter)? {
            self.sleep_colleagues(world, asker)?;
        }
        Ok(())
    }

    /// Puts only idle colleagues to sleep, under the same lock that starts
    /// and ends their turns.
    pub fn sleep_colleagues(&self, world: &WorldDir, asker: &Address) -> io::Result<()> {
        // Each decided under its own writing: one ending its turn now is
        // idle by the time it is looked at here.
        let colleagues = self.lock().colleagues.get(asker).cloned().unwrap_or_default();
        let mut failures = Vec::new();
        for colleague in colleagues {
            let slept = self.change_live(
                world,
                &colleague,
                |_, now| {
                    if now.activity == Activity::Idle {
                        now.activity = Activity::Asleep;
                    }
                },
                false,
            );
            if let Err(error) = slept {
                failures.push(format!("recording that {colleague} sleeps: {error}"));
            }
        }
        if failures.is_empty() { Ok(()) } else { Err(io::Error::other(failures.join("; "))) }
    }

    /// Changes a resident's `now` and writes it through. One with no `now`
    /// yet starts idle.
    pub fn change_now(&self, world: &WorldDir, id: &ResidentId, change: impl FnOnce(&mut Now)) -> io::Result<()> {
        self.change_live(world, id, |_, now| change(now), false)
    }

    /// A tool of `id` ran at `at`. That one ran is written at once; a later
    /// one's time goes to the disk with the next change of its `now`, unless
    /// `each` asks for every one at once: who lists conversations reads only
    /// whether one ran (`who`), and losing the latest time to a power cut
    /// costs nothing.
    pub fn tool_ran(&self, world: &WorldDir, id: &ResidentId, at: Timestamp, each: bool) -> io::Result<()> {
        if !each {
            let mut state = self.lock();
            if let Some(live) = state.live.get_mut(id)
                && let Some(now) = live.now.as_mut()
                && let Some(prior) = now.last_tool_at
            {
                now.last_tool_at = Some(prior.max(at));
                return Ok(());
            }
        }
        self.change_now(world, id, |now| now.last_tool_at = Some(now.last_tool_at.map_or(at, |prior| prior.max(at))))
    }

    /// The session runs `turn`: what was told about an earlier one is not
    /// told about it.
    pub fn turn_started(&self, world: &WorldDir, id: &ResidentId, turn: &str, at: Timestamp) -> io::Result<()> {
        self.with_live(world, id, |_live, now| {
            enter(now, turn);
            now.since = at;
            now.last_compacted = false;
        })
    }

    /// Words of `readers` went into `turn`: each is owed its end.
    pub fn owe(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        turn: &str,
        readers: &[Address],
        active: bool,
    ) -> io::Result<()> {
        self.with_proof(world, id, |live, now| {
            let already = live.owed.contains_key(turn);
            live.owed.entry(turn.to_string()).or_default().extend(readers.iter().cloned());
            if !already && active {
                enter(now, turn);
            }
            now.owed = owed(live);
        })
    }

    /// Who is owed `turn`'s end, as it stands.
    pub fn readers(&self, id: &ResidentId, turn: &str) -> Vec<Address> {
        self.lock()
            .live
            .get(id)
            .and_then(|live| live.owed.get(turn))
            .map(|readers| readers.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Who the resident is working for: those owed the turn it runs, or,
    /// between turns, those its latest turn anyone was owed was for.
    /// Colleagues incur debt only from explicit messages, never inherited background work.
    pub fn working_for(&self, id: &ResidentId) -> Vec<Address> {
        let mut state = self.lock();
        let Some(live) = state.live.get(id) else { return Vec::new() };
        let Some(now) = &live.now else { return Vec::new() };
        if matches!(live.about.origin, Origin::Colleague { .. }) {
            return Vec::new();
        }
        if now.activity == Activity::Busy
            && let Some(turn) = &now.turn
        {
            return live.owed.get(turn).map(|readers| readers.iter().cloned().collect()).unwrap_or_default();
        }
        now.answering.clone()
    }

    /// Who was owed `turn`'s end, taken now that it ended; the resident is
    /// idle, or asleep when whoever it works for is gone, unless words
    /// meanwhile started another turn. The current outcome travels with it.
    pub fn take_owed(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        turn: &str,
        names: &fastctx_types::layout::Names,
        outcome: Outcome,
    ) -> io::Result<Vec<Address>> {
        let origin = {
            let mut state = self.lock();
            let Some(origin) = state.live.get(id).map(|live| live.about.origin.clone()) else {
                return Ok(Vec::new());
            };
            origin
        };
        let mut readers = Vec::new();
        // Presence and the turn's final activity are decided together under
        // this resident's writing, as a departure puts its colleagues to
        // sleep under theirs (`sleep_colleagues`).
        let requester_here = |state: &mut State| match &origin {
            // Asked for by one of this machine under any name it had.
            Origin::Colleague { asked_by, .. } if fastctx_types::layout::Here::is_here(names, &asked_by.machine) => {
                state.live.get(&asked_by.resident).is_some_and(here)
            }
            Origin::Colleague { asked_by, .. } => !self.departed.get(asked_by),
            Origin::User => true,
        };
        self.change_live_with(
            world,
            id,
            requester_here,
            |live, now, requester_here| {
                let current = now.turn.as_deref() == Some(turn)
                    || (now.turn.is_none() && now.activity == Activity::Busy && turn.is_empty());
                readers = live.owed.remove(turn).unwrap_or_default().into_iter().collect();
                // Words may meanwhile have started the next turn, whose state
                // stands.
                if current {
                    outcome.publish(turn, now);
                    now.turn = None;
                    now.waiting_for_user = false;
                    now.waiting_since = None;
                    now.desk = false;
                    now.desk_since = None;
                    now.activity = if requester_here { Activity::Idle } else { Activity::Asleep };
                    now.since = Timestamp::now();
                }
                if !readers.is_empty() {
                    now.answering = readers.clone();
                }
                now.owed = owed(live);
            },
            true,
        )?;
        Ok(readers)
    }

    fn with_live(&self, world: &WorldDir, id: &ResidentId, change: impl FnOnce(&mut Live, &mut Now)) -> io::Result<()> {
        self.change_live(world, id, change, false)
    }

    fn with_proof(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        change: impl FnOnce(&mut Live, &mut Now),
    ) -> io::Result<()> {
        self.change_live(world, id, change, true)
    }

    /// Changes `id` as `change` says, its `now` written outside the
    /// residents' lock, one change after another: kept in memory once
    /// written. One whose `now` cannot be written keeps nothing of the
    /// change but what `proven` work already made authoritative.
    fn change_live(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        change: impl FnOnce(&mut Live, &mut Now),
        proven: bool,
    ) -> io::Result<()> {
        self.change_live_with(world, id, |_| (), |live, now, ()| change(live, now), proven)
    }

    /// `change_live`, with what `decide` finds under the residents' lock as
    /// the change is made. Nothing is written when nothing changed.
    fn change_live_with<T>(
        &self,
        world: &WorldDir,
        id: &ResidentId,
        decide: impl FnOnce(&mut State) -> T,
        change: impl FnOnce(&mut Live, &mut Now, T),
        proven: bool,
    ) -> io::Result<()> {
        let writing = self.writing(id);
        let _written = writing.lock_for_io();
        let (now, previous_owed) = {
            let mut state = self.lock();
            let decided = decide(&mut state);
            let Some(live) = state.live.get_mut(id) else {
                return Ok(());
            };
            if live.removed.is_some() {
                return Ok(());
            }
            let before = live.now.clone();
            let mut now = before.clone().unwrap_or_else(|| idle(Timestamp::now()));
            let previous_owed = live.owed.clone();
            change(live, &mut now, decided);
            // Empty reader sets only mark turns we have already entered.
            // They stay in memory but do not change the persisted projection.
            if before.as_ref() == Some(&now) {
                return Ok(());
            }
            (now, previous_owed)
        };
        let written = records::write_now(&world.conversation(id), &now);
        let mut state = self.lock();
        if let Some(live) = state.live.get_mut(id) {
            match &written {
                Ok(()) => live.now = Some(now),
                // A receipt or terminal record is authoritative even while
                // its replaceable now projection cannot be written.
                Err(_) if proven => live.now = Some(now),
                Err(_) => live.owed = previous_owed,
            }
        }
        written
    }
}

/// An `about` being changed, and whether its resident was removed.
pub(crate) struct Changing {
    pub about: About,
    pub removed: bool,
}

fn here(live: &Live) -> bool {
    if live.removed.is_some() {
        return false;
    }
    if live.about.world_managed() {
        (live.about.native_resumed && live.connections > 0)
            || live.now.as_ref().is_none_or(|now| now.activity != Activity::Asleep)
    } else {
        live.host_present || live.connections > 0
    }
}

fn enter(now: &mut Now, turn: &str) {
    if now.turn.as_deref() != Some(turn) || now.activity != Activity::Busy {
        now.since = Timestamp::now();
        now.waiting_for_user = false;
        now.waiting_since = None;
    }
    now.turn = Some(turn.to_string());
    now.activity = Activity::Busy;
}

/// Who is owed each running turn, as `now` keeps it.
fn owed(live: &Live) -> BTreeMap<String, Vec<Address>> {
    live.owed
        .iter()
        .filter(|(_, readers)| !readers.is_empty())
        .map(|(turn, readers)| (turn.clone(), readers.iter().cloned().collect()))
        .collect()
}

pub fn idle(since: Timestamp) -> Now {
    Now {
        activity: Activity::Idle,
        since,
        turn: None,
        last_turn: None,
        owed: BTreeMap::new(),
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

/// A fresh id for a resident of `agent`: its name and eight hex digits,
/// unused on this machine, and by no conversation ever deleted from it.
/// Ids are unique on their machine alone; eight digits keep two machines'
/// from meeting where a record names a conversation by its id only, as
/// four did one time in fifteen among a hundred conversations.
fn new_id(agent: &AgentName, state: &State) -> Result<ResidentId, Failure> {
    loop {
        let mut bytes = [0u8; 4];
        getrandom::fill(&mut bytes).map_err(|error| Failure::new(format!("choosing a resident id: {error}")))?;
        let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let id = ResidentId::try_from(format!("{agent}-{digits}")).expect("an agent name and eight hex digits");
        if !state.live.contains_key(&id) && !state.born.contains(&id) && state.tombstones.free(&id) {
            return Ok(id);
        }
    }
}

/// Each time the resident left a project, as `fastctx w` lists it there.
fn former(id: &ResidentId, places: &Places) -> Vec<Former> {
    places
        .departures()
        .into_iter()
        .map(|(town, moved)| Former { id: id.clone(), town, to: moved.to, at: moved.at })
        .collect()
}

#[cfg(test)]
mod lifetime_tests {
    use super::*;

    #[test]
    fn departed_residents_keep_identity_and_history_without_runtime_entries() {
        let root = std::env::temp_dir().join(format!("resident-lifetimes-{}", std::process::id()));
        let world = WorldDir::under(&root);
        let (residents, problems) = Residents::load(&world).unwrap();
        assert!(problems.is_empty());
        let machine = "private-node".parse().unwrap();
        let host = Host { agent: "codex".parse().unwrap(), version: "fixture".into(), client: "fixture".into() };
        let hints = |index| Hints {
            host_process: None,
            resident: None,
            thread: Some(format!("thread-{index}")),
            was: None,
            tool_use_id: None,
            home: None,
        };
        for index in 0..512 {
            let arrived = residents.arrive(&world, &machine, host.clone(), hints(index)).unwrap();
            let id = &arrived.resident;
            residents
                .set_heard(id, Heard { scratch: None, context: None, user_prompt: None, town: None, ledger: index });
            residents.set_inbox(id, format!("old-{index}"));
            residents.set_inbox(id, format!("new-{index}"));
            assert!(residents.resident_of_inbox(&format!("old-{index}")).is_none());
            residents.left(std::slice::from_ref(id));
            assert_eq!(residents.state.lock().live.cached(), 0);
            let held = residents.speaking(id).unwrap();
            let again = residents.speaking(id).unwrap();
            assert!(std::ptr::eq(&*held, &*again));
            assert_eq!(residents.arrive(&world, &machine, host.clone(), hints(index)).unwrap().resident, *id);
            assert_eq!(residents.heard(id).unwrap().ledger, index);
            residents.left(std::slice::from_ref(id));
        }
        assert_eq!(residents.everyone().count(), 512);
        assert_eq!(residents.state.lock().live.cached(), 0);
        let removed = residents.resident_of_thread("thread-0").unwrap();
        residents.remove(&world, &removed).unwrap();
        assert!(residents.arrive(&world, &machine, host.clone(), hints(0)).is_err());
        drop(residents);
        let (restored, problems) = Residents::load(&world).unwrap();
        assert!(problems.is_empty());
        assert_eq!(restored.everyone().count(), 512);
        assert!(restored.arrive(&world, &machine, host, hints(0)).is_err());
        drop(restored);
        fastctx_platform::disk::remove_dir_all(root).unwrap();
    }
}
