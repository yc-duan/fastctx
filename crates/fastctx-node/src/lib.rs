//! The node: the one long-lived process on each machine, and the only writer
//! of the World's state there.
//!
//! It holds the World's lock for as long as it runs, so a machine has one
//! node per World; it listens on the World's local endpoint, where every
//! client (commands, the MCP adapter of each agent session, the TUI, the
//! supervisors of running jobs) reaches it; it holds the machine's link to
//! each hub it is logged in to; and on start
//! it records what happened while it was away, such as jobs whose
//! supervisor did not survive a restart of the machine.

mod account_records;
mod account_watches;
mod accounts_narrowed;
pub mod activity;
mod activity_book;
mod admission;
mod admitted;
mod adoption;
mod afoot;
mod again;
mod agent_activity;
mod agents;
mod antigravity;
mod around;
mod asked;
mod assets;
mod assists;
mod attach;
mod attachment_files;
mod attachments;
mod authorization;
mod blocking;
mod books;
mod checks;
mod claude;
pub mod claude_control_claim;
pub mod claude_native_goal;
pub mod claude_request;
mod codex;
mod codex_title;
mod collab;
mod colleagues;
mod completion_debt;
mod completion_delivery;
mod composer;
mod conversation_retention;
pub use composer::compaction::compact_document as compact_composer_document;
mod consent;
pub mod context;
mod control;
mod control_letters;
mod control_long;
mod control_posts;
mod control_queue;
mod copy;
mod cut_history;
mod data;
mod delivery;
mod desk;
mod desktop;
#[cfg(windows)]
pub use desktop::run_desktop_worker;
mod devices;
mod directory_changes;
mod ending;
#[cfg(test)]
mod future_sizes;
pub use ending::flush_log;
mod asset_preservation;
mod content_upkeep;
mod conversation_store;
mod credential_shape;
mod earlier_ways;
mod elsewhere;
mod facts;
mod features;
mod file_events;
mod file_read;
mod file_search;
mod firewall;
mod focus;
mod forget;
mod forks;
mod gate_waits;
mod gates;
mod gather;
mod goals;
pub mod handoff;
/// The records of moves of logins' directories (`fastctx move-login`).
pub use logins::moves as login_moves;
mod background;
mod held_history;
mod here;
mod history;
mod homes;
mod hub_arrival;
mod hub_moving;
mod idle_compaction;
mod inbox;
mod incarnations;
mod initializing;
mod intake;
mod job_accounts;
mod job_assets;
mod job_files;
mod job_index;
mod job_metadata;
mod job_reader;
mod job_receipts;
mod job_watch;
mod jobs;
mod labels;
mod layers;
mod learned;
use fastctx_platform::leases;
mod ledger;
mod letters;
mod lifecycle;
mod lifetime;
mod limits;
mod lines;
mod local_subscriptions;
mod log;
mod login_identity;
#[cfg(target_os = "linux")]
pub mod login_transfer;
mod logins;
mod look;
mod machine;
mod managed;
mod management;
mod mcp;
mod media;
mod memories;
mod memory_room;
mod migration_control;
mod network_changes;
mod obligations;
mod on;
mod on_delivery;
mod on_steps;
mod on_stop;
mod outbox;
mod own_collab;
mod passes;
mod placement;
mod plan;
mod plan_file;
mod plan_reads;
mod profile;
mod program_collection;
mod proxy_setting;
mod purges;
mod ranked;
mod reach;
mod real;
mod received;
mod reconciler;
mod record_access;
mod record_changes;
mod record_database;
mod record_gates;
mod record_migration;
mod record_ownership;
mod record_payloads;
mod record_value;
mod record_writes;
mod records;
mod recovery;
mod relocation;
mod remote_topics;
mod removed;
mod renewal;
mod renewal_legacy;
mod reopen;
pub mod replacement;
mod replicas;
mod residents;
mod retention;
mod retired;
mod risk;
mod run_facts;
mod run_receipts;
mod run_stops;
mod said;
mod scratch;
mod server;
mod server_invitation;
mod session_live;
mod session_options;
mod session_record;
mod shown;
mod signals;
mod since;
mod skills;
mod speech;
mod start_faults;
mod startup;
mod stats;
mod step_command;
mod stop;
mod stops;
mod stuck;
mod submission_fallback;
mod submitted;
mod talk;
mod thread_host;
pub mod thumbnail;
mod thumbnail_cache;
mod thumbnail_room;
mod timeline;
/// The timeline's writing as fastctx-bench measures it.
#[cfg(feature = "bench")]
pub use timeline::bench;
pub mod timers;
mod to_end;
mod topics;
mod town;
mod turn_evidence;
mod turn_slots;
mod turns;
mod uninstall;
mod unpublished;
mod unstarted;
mod updates;
pub(crate) mod usage;
mod user_files;
mod user_images;
mod voice;
mod waiting;
mod watch;
mod watch_tasks;
mod watchdog;
mod who;
mod workers;
pub use workers::ROLES as WORKER_ROLES;
mod world;
mod world_format;
mod world_holder;
mod world_program;
mod write;
mod write_command;

use fastctx_platform::sync::RwLock;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, anyhow};
use fastctx_hosts::codex::launch;
use fastctx_net::ids::HubId;
use fastctx_net::link::Link;
use fastctx_platform::ipc::{Endpoint, Listener};
use fastctx_platform::{FileLock, ensure_private_dir};
use fastctx_types::MachineName;
use fastctx_types::layout::WorldDir;

/// What every connection shares.
pub(crate) struct Node {
    /// Everything fastctx keeps for this user; what `FASTCTX_HOME` names for
    /// the programs the node starts.
    root: PathBuf,
    world: WorldDir,
    database: fastctx_storage::Database,
    /// Durable service work submitted with its triggering state change.
    durable_jobs: Arc<fastctx_jobs::Jobs>,
    /// What this machine asks to go the earlier way (`earlier-ways.json`).
    earlier: earlier_ways::Ways,
    /// The sorts of passes the node makes over what it keeps.
    passes: passes::Passes,
    /// The reconcilers of the conversations at work.
    reconcilers: reconciler::Reconcilers,
    submission_kinds: submission_fallback::Started,
    workers: workers::Pools,
    /// The content database: what this machine holds of conversations and
    /// other streams as items, read a page at a time (`timeline`).
    content: Option<fastctx_content::Content>,
    /// The second version's asset library and sync (`assets`).
    assets: Option<assets::Assets>,
    book_database: fastctx_storage::Database,
    record_migration: record_migration::Service,
    /// This program's own copy under the World, which everything the node
    /// starts from itself runs from (`own.rs`).
    fastctx: PathBuf,
    /// This machine's name, the same on every hub, and the names it had: it
    /// changes when a computer on no hub logs in under another, and when a
    /// hub renames it (`world::follow_rename`).
    machine: RwLock<machine::MachineFile>,
    jobs: jobs::Jobs,
    timers: std::sync::OnceLock<Arc<timers::store::Store>>,
    turn_activity: turn_evidence::Activities,
    goals: goals::Services,
    native_watches: fastctx_platform::sync::Mutex<std::collections::HashSet<fastctx_types::ResidentId>>,
    mcp_keeping: fastctx_platform::sync::Mutex<()>,
    /// The authorizations of bridged MCP servers begun here and not finished.
    mcp_authorizing: crate::mcp::authorize::Pending,
    job_watches: job_watch::Watches,
    collect_output: tokio::sync::watch::Sender<()>,
    plan_files: plan_file::PlanFiles,
    copies: placement::copies::Copies,
    context_bodies: context::memory::Bodies,
    memories: memories::Libraries,
    background: background::Tasks,
    replicas: replicas::Copies,
    /// What this machine keeps in memory of each history scope, when it
    /// has no network (`history::shelf`).
    history_shelves: history::shelf::Shelves,
    history_imports: history::import::Imports,
    /// What this machine keeps in memory of the ledgers it writes alone
    /// (`ledger::alone`).
    alone_ledgers: ledger::alone::Ledgers,
    /// What each hub was last told of each conversation's records
    /// (`record_ownership::Registered`).
    registered: record_ownership::Registered,
    /// The latest read of each conversation's collaboration asked for here
    /// (`colleagues::tree::Reads`).
    collaboration_reads: colleagues::tree::Reads,
    desktop: desktop::Service,
    timeline_usage: fastctx_client::timeline_usage::Cache,
    collaboration_followed: colleagues::live::Followed,
    cut_histories: cut_history::CutHistories,
    /// A measurement shared by concurrent readers.
    inventory: data::Inventory,
    plan_reads: plan_reads::Reads,
    skill_copies: skills::copies::Copies,
    /// The account's skills as folders any program may change.
    skill_folders: skills::folder::Folders,
    /// The account's prompts and subagents as files any program may change.
    profile_files: profile::files::Files,
    /// The skills found where hosts keep their own (`skills::sources`).
    skill_sources: skills::sources::Sources,
    skill_index: skills::cache::Cache,
    locations: placement::location::Locations,
    /// What failing background work has told already.
    said: said::Said,
    job_files: job_files::Files,
    run_dispatches: leases::Registry<PathBuf, fastctx_platform::doing::SyncMutex<()>>,

    /// Each conversation's place here, deleted alone (`data::places`).
    places: data::places::Places,

    residents: residents::Residents,
    contexts: context::Updates,
    context_deliveries: context::Deliveries,
    scratch_deliveries: scratch::Deliveries,
    native_context: codex::native_context::Observers,
    /// This machine's Codex app-server, holding the Codex residents the
    /// World started.
    codex: codex::hosts::CodexHosts,
    /// What this machine knows of its agents' logins, and the scans and
    /// changes of them under way (`logins`).
    logins: logins::Logins,
    unclaimed: codex::Unclaimed,
    /// Threads Codex spawned as agents of residents' threads
    /// (`codex::spawned`).
    codex_agents: codex::spawned::Agents,
    /// Claude sessions, as the World's plugin reports them.
    claude: claude::Claude,
    /// The processes of the Antigravity conversations the World holds.
    antigravity: antigravity::Antigravity,
    desk: desk::Desk,
    watchers: watch::Watchers,
    attached: lifecycle::attached::Attached,
    idle_probes: lifecycle::cooldown::Cooldowns,
    retrying: lifecycle::retry::Retrying,
    composers: composer::Composers,
    actions: control_queue::Actions,
    /// The controls running outside their conversation's action gate
    /// (`control_long`).
    long_controls: control_long::Running,
    /// How many turns each agent login runs at once, and the turns waiting
    /// for room (`turn_slots`).
    turn_slots: turn_slots::Slots,
    /// The assistances closed here for good, and the births by assistances
    /// under way (`purges`).
    purges: purges::Gate,
    /// How far the machine is toward its system's limits over the last day.
    limits: limits::Readings,
    /// Whom each job running here works for (`job_accounts`).
    job_accounts: job_accounts::JobAccounts,
    /// Where each account's jobs share the processors, where they do.
    cpu_shares: Option<fastctx_platform::cpu_share::Shares>,
    file_searches: file_search::Searches,
    line_sources: lines::Sources,
    log: Arc<log::Log>,
    /// The link to each hub this computer is logged in to (`reach`).
    links: RwLock<std::collections::BTreeMap<HubId, Arc<Link>>>,
    /// Moves whenever the ways to other machines may have changed, on any
    /// link (`Node::reopened`).
    ways: tokio::sync::watch::Sender<u64>,
    /// Moves whenever a hub's view may have changed, or this computer's name
    /// did: what is afoot here is told again then (`afoot`).
    views: tokio::sync::watch::Sender<u64>,
    /// The pieces of this node's state a reader waits on rather than asks
    /// for again (`topics`).
    topics: Arc<topics::Topics>,
    /// Moves whenever what an interface shows of the World may have changed,
    /// beyond the residents and jobs here (`shown`).
    shown: tokio::sync::watch::Sender<u64>,
    /// The World as the interfaces watching it are told it (`shown::Shown`).
    world_shown: shown::Shown,
    memory_changes: tokio::sync::watch::Sender<u64>,
    /// What the other machines said of themselves (`facts`).
    facts: facts::Facts,
    /// What the other machines last said of their agents and logins
    /// (`elsewhere`).
    elsewhere: elsewhere::Answers,
    /// Deletions of conversations still to be asked of hubs (`forget`).
    forget_asks: forget::Asks,
    /// What of the node's work is stuck, as it last looked at itself.
    stuck: stuck::Stuck,
    /// What the agents' logins here were used for (`usage`).
    usage: usage::Usage,
    /// The subjects whose use of a login here is paused (`risk`).
    risk: risk::Risk,
    /// When this machine first saw each account as it is now (`incarnations`).
    incarnations: incarnations::Incarnations,
    /// Held while the projects' ledgers are taken or written, one at a time.
    syncing: ranked::Syncing,
    ledger_updates: ledger::syncing::Updates,
    /// What went out with an answer of a World tool and is not yet known to
    /// have been taken: no other answer hands it over meanwhile.
    taking:
        fastctx_platform::sync::Mutex<std::collections::HashSet<(fastctx_types::ResidentId, fastctx_types::NoticeId)>>,
    /// Stops asked for while words were on their way, kept until the turn
    /// those words start is known (`stops`).
    stops: stops::Stops,
    /// The `on` jobs here whose sender is following them now: their end
    /// goes to it, not in a letter, unless it leaves first (`on`).
    following: fastctx_platform::sync::Mutex<std::collections::HashMap<PathBuf, usize>>,
    /// Each job's end is claimed and told by one at a time.
    job_ends: gates::Gates,
    /// Each destination of a copy is written by one copy at a time (`copy`).
    copying: gates::Gates,
    /// What copies here read of files, for the tries that go on after them.
    learned: learned::Learned,
    /// Words coming for residents here, and for residents elsewhere that
    /// work here, for the `run` calls waiting.
    words: signals::Signals,
    /// Turns of residents here, and of residents elsewhere that work here,
    /// interrupted: the job a `run` call of the turn waits for stops.
    interrupts: signals::Signals,
    /// Jobs run for residents here on the machines they work on, answered
    /// whole, until their hosts have the answers (`here`).
    births: here::Births,
    /// The jobs `on` sent from here to other machines, by machine and id,
    /// as a letter telling one's end finds them (`on`).
    on_deliveries: on_delivery::Deliveries,
    received: received::Received,
    control_letters: control_letters::Receiving,
    outbox: outbox::Outbox,
    delivery_work: delivery::work::Work,
    on_stopping: fastctx_platform::sync::Mutex<std::collections::HashSet<PathBuf>>,
    on_delivering: fastctx_platform::sync::Mutex<std::collections::HashSet<PathBuf>>,
    notifying_jobs: fastctx_platform::sync::Mutex<std::collections::HashSet<PathBuf>>,
    startup: startup::Recovery,
    effects_ready: std::sync::atomic::AtomicBool,
    effects_changed: tokio::sync::Notify,
    /// Which resident's offered tools may have changed, or everyone's
    /// (`WatchTools`).
    tools: tokio::sync::broadcast::Sender<Option<fastctx_types::ResidentId>>,
    /// Whether turns may start, while a guardian may ask for the World to
    /// be handed on.
    handoff: Arc<handoff::Handoff>,
    /// Who watches the interface's optional parts (`features`).
    features: features::Switches,
    own_collab: own_collab::Keeping,
    own_history: history::own_switch::Keeping,
    renewal: renewal::Startup,
    /// New versions of Fastctx here (`updates`).
    updates: updates::Updates,
    supervised: bool,
    lifetime: fastctx_types::node_lifetime::NodeLifetime,
    windows: lifetime::windows::Windows,
    /// When this node started.
    started: jiff::Timestamp,
}

impl Node {
    pub(crate) async fn ready_for(&self, id: &fastctx_types::ResidentId) {
        self.startup.wait(id).await;
    }

    pub(crate) async fn ready(&self) {
        loop {
            let changed = self.effects_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.effects_ready.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            changed.await;
        }
    }
    /// The tools `resident` is offered, or every session here, may have
    /// changed.
    pub(crate) fn tools_changed(&self, resident: Option<&fastctx_types::ResidentId>) {
        let _ = self.tools.send(resident.cloned());
    }

    /// What an interface shows of the World may have changed.
    pub(crate) fn memory_changed(&self) {
        self.memory_changes.send_modify(|value| *value = value.wrapping_add(1));
        self.shown_changed();
    }

    pub(crate) fn shown_changed(&self) {
        self.shown.send_modify(|changes| *changes = changes.wrapping_add(1));
    }

    /// A hub's view may have changed, or this computer's name did: what is
    /// afoot here, and what an interface shows, may change with it.
    pub(crate) fn views_changed(&self) {
        self.contexts.reading.changed(self);
        self.views.send_modify(|changes| *changes = changes.wrapping_add(1));
        self.topics.changed_prefix(fastctx_types::topics::MAP_PREFIX);
        self.topics.changed(fastctx_types::topics::UPDATE);
        self.shown_changed();
    }

    pub(crate) fn machine(&self) -> MachineName {
        self.machine.read().name.clone()
    }

    /// Whether `machine` names this computer: its name now, or one it had.
    /// What was written under a name it had, a conversation's records, a
    /// job's, a letter, is this computer's all the same.
    pub(crate) fn is_me(&self, machine: &MachineName) -> bool {
        self.machine.read().is(machine)
    }

    /// Takes the name and the names it had that `machine.json` keeps now.
    pub(crate) fn set_names(&self, names: machine::MachineFile) {
        self.residents.set_here(names.name.clone());
        *self.machine.write() = names;
    }

    /// This computer's name and the names it had.
    pub(crate) fn machine_names(&self) -> machine::MachineFile {
        self.machine.read().clone()
    }

    /// The names machines answer to, as this computer knows them: its own,
    /// and the names the machines on its hubs had (`world-network.md`, 机器的
    /// 名字). Another machine is known by its key, one machine however many
    /// hubs it is on, by every name it has or had on any of them but this
    /// computer's own: one renamed on one hub that another hub knows by
    /// another name alone, its former names not kept there, is one machine
    /// all the same. A name two machines had may name either
    /// (`Names::names_of`): an address written by name alone, which no hub
    /// disambiguates here, is looked for under both rather than missed under
    /// the one it was written for.
    pub(crate) fn names(&self) -> fastctx_types::layout::Names {
        let own = self.machine.read().clone();
        let views: Vec<_> = self.links().iter().map(|link| (link.view(), link.public())).collect();
        // Each other machine's first name and any further ones, borrowed from
        // the views: most have one, and only those with more are made a group.
        let mut keys: Vec<fastctx_net::sign::PublicKey> = Vec::new();
        let mut by_key: std::collections::HashMap<fastctx_net::sign::PublicKey, (&MachineName, Vec<&MachineName>)> =
            std::collections::HashMap::new();
        for (view, mine) in &views {
            for member in view.members.iter().filter(|member| member.key != *mine) {
                let (first, more) = by_key.entry(member.key).or_insert_with(|| {
                    keys.push(member.key);
                    (&member.name, Vec::new())
                });
                for name in std::iter::once(&member.name).chain(member.was.iter()) {
                    if name != *first && !more.contains(&name) {
                        more.push(name);
                    }
                }
            }
        }
        let renamed = keys
            .iter()
            .filter_map(|key| {
                let (first, more) = &by_key[key];
                if more.is_empty() {
                    return None;
                }
                let names: Vec<MachineName> =
                    std::iter::once(*first).chain(more.iter().copied()).filter(|name| !own.is(name)).cloned().collect();
                (names.len() > 1).then_some(names)
            })
            .collect();
        fastctx_types::layout::Names { me: own.name, was: own.was, renamed }
    }

    /// This computer's own names alone, now and before: what tells whether
    /// a name is this machine's (`Here::is_here`), no other machine's looked
    /// up.
    pub(crate) fn own_names(&self) -> fastctx_types::layout::Names {
        let own = self.machine.read().clone();
        fastctx_types::layout::Names { me: own.name, was: own.was, renamed: Vec::new() }
    }

    /// Every name `machine` goes by here, `machine` itself among them: this
    /// machine's own names, or another's names now and before.
    pub(crate) fn every_name(&self, machine: &MachineName) -> Vec<MachineName> {
        use fastctx_types::layout::Here as _;
        let own = self.own_names();
        let mut names = if own.is_here(machine) { own.names_of(machine) } else { self.names().names_of(machine) };
        if !names.contains(machine) {
            names.push(machine.clone());
        }
        names
    }

    /// Raises the signal of `signals` for `resident` of `machine` under every
    /// name the machine goes by: a call of it waiting here listens under the
    /// name it had as it began, which a rename since leaves behind.
    pub(crate) fn raise_for(
        &self,
        signals: &signals::Signals,
        machine: &MachineName,
        resident: &fastctx_types::ResidentId,
    ) {
        for name in self.every_name(machine) {
            signals.raise(&fastctx_types::Address { machine: name, resident: resident.clone() });
        }
    }
}

/// Runs the node of the World kept under `fastctx_root` until the process
/// is ended.
/// Puts away what an old fastctx left on this machine, when this World
/// lives where the old versions did, and logs every step; the record of it
/// is `upgrade-clean.json` beside the World.
fn legacy(node: &Node) {
    match fastctx_install::upgrade::is_legacy_root(&node.root) {
        Ok(true) => {}
        Ok(false) => return,
        Err(error) => {
            node.log.line(format_args!("could not tell whether an old fastctx lived here: {error}"));
            return;
        }
    }
    let mut places = match fastctx_install::apply::Places::here() {
        Ok(places) => places,
        Err(error) => {
            node.log.line(format_args!("cleaning up after an old fastctx: {error}"));
            return;
        }
    };
    places.root = node.root.clone();
    places.world = node.world.path().to_path_buf();
    match fastctx_install::upgrade::clean(&places) {
        Ok(report) => {
            for path in &report.changed {
                node.log.line(format_args!("put away what an old fastctx left: {}", path.display()));
            }
            for notice in &report.notices {
                node.log.line(format_args!("left what an old fastctx left, {}: {}", notice.location, notice.reason));
            }
            for leftover in &report.leftovers {
                node.log.line(format_args!("an old fastctx's leftover: {leftover}"));
            }
        }
        Err(error) => node.log.line(format_args!("cleaning up after an old fastctx: {error}")),
    }
}

/// This node took the World: the successor it said it was is not waiting
/// any more, unless another said so since.
fn no_longer_waiting(world: &WorldDir) {
    let named = fastctx_platform::disk::read(world.node_successor())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<fastctx_types::ProcessIdentity>(&bytes).ok());
    if named.is_some_and(|named| fastctx_platform::current_identity().is_ok_and(|me| me == named)) {
        let _ = fastctx_platform::disk::remove_file(world.node_successor());
    }
}

/// Runs the node for the World under `fastctx_root`; `supervision` is the
/// guardian's channel when a guardian keeps it (`handoff`).
pub async fn run(fastctx_root: &Path, supervision: Option<handoff::Supervision>) -> anyhow::Result<()> {
    run_replacing(fastctx_root, supervision, None).await
}

/// Runs a prepared local successor, or the ordinary node when no digest is
/// supplied. A successor waits for the current node to release the World.
pub async fn run_replacing(
    fastctx_root: &Path,
    supervision: Option<handoff::Supervision>,
    successor: Option<&str>,
) -> anyhow::Result<()> {
    run_prepared(fastctx_root, supervision, successor, None, None).await
}

/// Whether this node was started by the system's service manager for its
/// fastctx service: systemd names each start of a unit, launchd the job a
/// process runs for.
fn started_by_service_manager() -> bool {
    (cfg!(target_os = "linux") && std::env::var_os("INVOCATION_ID").is_some())
        || (cfg!(target_os = "macos")
            && std::env::var("XPC_SERVICE_NAME").is_ok_and(|job| job.starts_with("fastctx-service-node-")))
}

/// Another node serves the World already: this one ends, having taken
/// nothing of it.
#[derive(Debug)]
pub struct AlreadyServed(pub PathBuf);

impl std::fmt::Display for AlreadyServed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "a node is already running for the World in {}", self.0.display())
    }
}

impl std::error::Error for AlreadyServed {}

/// The stack each thread of the node's runtime gets. Its calls run deep (one
/// that opens a conversation goes through the server, the speech, the host
/// and the login records), and an unoptimized build gives every temporary of
/// a function a slot of its own, so the default 2 MiB leaves a debug build
/// without room. Only the pages a thread touches are committed.
pub const THREAD_STACK: usize = 8 * 1024 * 1024;

pub async fn run_prepared(
    fastctx_root: &Path,
    supervision: Option<handoff::Supervision>,
    successor: Option<&str>,
    coordinator: Option<&fastctx_types::ProcessIdentity>,
    startup_gate: Option<FileLock>,
) -> anyhow::Result<()> {
    // The main thread runs the node's accepting loop: what it reads and
    // writes before it takes the World goes where that may block.
    {
        let (root, successor, coordinator) =
            (fastctx_root.to_path_buf(), successor.map(str::to_owned), coordinator.cloned());
        fastctx_platform::task::blocking(move || -> anyhow::Result<()> {
            anyhow::ensure!(
                !fastctx_platform::disk::exists(root.join("uninstalled.json"))?,
                "this World was uninstalled; reinstall it before starting a node"
            );
            if let Some(coordinator) = &coordinator {
                replacement::validate(
                    &root,
                    successor.as_deref().ok_or_else(|| anyhow!("prepared node has no successor digest"))?,
                    coordinator,
                )?;
            }
            Ok(())
        })
        .await?;
    }
    let world = WorldDir::under(fastctx_root);
    let mut renewal = renewal::Startup::prepare(fastctx_root, successor, coordinator.is_some()).await?;
    // A node that waits to take the World says so first: between the node
    // before it going and this one listening, nobody answers, and a client
    // that comes then waits for this one rather than giving up.
    let waits = supervision.is_some() || renewal.successor;
    if waits {
        let waiting = world.clone();
        fastctx_platform::task::blocking(move || -> anyhow::Result<()> {
            ensure_private_dir(waiting.path()).with_context(|| format!("preparing {}", waiting.path().display()))?;
            let me = serde_json::to_vec(&fastctx_platform::current_identity()?).expect("identities serialize");
            fastctx_platform::publish(&waiting.node_successor(), &me, fastctx_platform::Permissions::Private)
                .context("saying this node waits to take the World")
        })
        .await?;
    }
    let supervision = match supervision {
        Some(supervision) => Some(
            tokio::task::block_in_place(|| {
                let _blocking = fastctx_platform::roles::scoped(fastctx_platform::roles::Role::Blocking);
                supervision.prepare()
            })
            .context("talking to the guardian")?,
        ),
        None => None,
    };
    {
        let preparing = world.clone();
        fastctx_platform::task::blocking(move || {
            ensure_private_dir(preparing.path()).with_context(|| format!("preparing {}", preparing.path().display()))
        })
        .await?;
    }
    let _lock = match waits {
        // A successor prepares, then waits to be let in, then waits for the
        // node before it to let the World go. One the guardian keeps asks a
        // holder nobody keeps to let it go (`world_holder`); a successor's
        // renewal hands the World on itself.
        true if supervision.is_some() => {
            world_holder::take(fastctx_root, &world, None).await?.expect("a wait without a deadline ends with the lock")
        }
        true => {
            let lock = world.node_lock();
            fastctx_platform::task::spawn_blocking(move || FileLock::acquire(&lock)).await??
        }
        // A Linux service manager, or launchd, starts its node again the
        // moment one ends, as when a node hands the World to the newer
        // program it renewed to: the one it starts waits a while for the
        // World rather than ending at once, refused, to be started again.
        false if started_by_service_manager() => {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            world_holder::take(fastctx_root, &world, Some(deadline))
                .await?
                .ok_or_else(|| AlreadyServed(world.path().to_path_buf()))?
        }
        false => {
            let lock = world.node_lock();
            fastctx_platform::task::blocking(move || FileLock::try_acquire(&lock))
                .await?
                .ok_or_else(|| AlreadyServed(world.path().to_path_buf()))?
        }
    };
    // A login's directory moved with this node stopped may stand between its
    // two places while the move is unfinished (`logins::moves`): the node
    // takes nothing up, lets the World go to whoever finishes it, and looks
    // again each minute, rather than ending to be started at once again.
    let _lock = {
        let mut lock = _lock;
        let mut told = false;
        loop {
            let looking = world.path().to_path_buf();
            let Some(why) = fastctx_platform::task::blocking(move || logins::moves::unsettled(&looking)).await else {
                break lock;
            };
            if !told {
                eprintln!("fastctx node: {why}; waiting for it");
                told = true;
            }
            drop(lock);
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let taking = world.node_lock();
            lock = fastctx_platform::task::spawn_blocking(move || FileLock::acquire(&taking)).await??;
        }
    };
    // Who holds the World, for whoever must end a holder that no longer
    // answers (`fastctx service node hold`).
    {
        let holding = world.clone();
        let recorded = fastctx_platform::task::blocking(move || -> anyhow::Result<()> {
            let me = serde_json::to_vec(&fastctx_platform::current_identity()?).expect("identities serialize");
            fastctx_platform::publish(&holding.node_holder(), &me, fastctx_platform::Permissions::Private)?;
            Ok(())
        })
        .await;
        if let Err(error) = recorded {
            eprintln!("fastctx node: recording this node as the World's holder: {error:#}");
        }
    }
    if renewal.successor && {
        let root = fastctx_root.to_path_buf();
        fastctx_platform::task::blocking(move || fastctx_install::renewal::read(&root))
            .await?
            .is_some_and(|plan| plan.candidate.build != renewal.build)
    } {
        return Ok(());
    }
    renewal.acquired();
    let supervised = supervision.is_some();
    let root = fastctx_root.to_path_buf();
    let (node, mut listener, memberships, codex_heard, jobs_reconciled, _lock) =
        fastctx_platform::task::spawn_blocking(move || {
            // Ownership stays with preparation even if its waiter is cancelled.
            let ownership = _lock;
            let fastctx_root = root;
            let log = Arc::new(log::Log::open(&world.node_log())?);
            // The node usually has no terminal: a panic in any of its tasks is
            // written to its log, or it would leave no trace.
            let panics = log.clone();
            std::panic::set_hook(Box::new(move |info| {
                panics.line(format_args!("panicked: {info}"));
                panics.flush(std::time::Duration::from_millis(500));
            }));
            // And so is what the machinery under its tasks has to tell, as
            // one stopped on a fault and made again.
            let (told, flushed) = (log.clone(), log.clone());
            fastctx_platform::process_log::to(fastctx_platform::process_log::Sink {
                line: Box::new(move |text| told.line(text)),
                flush: Box::new(move |within| {
                    flushed.flush(within);
                }),
            });
            // What went wrong, written down while it lasts, and how long tasks wait
            // for a thread (`specs/world-engine.md`, 量与告警).
            fastctx_platform::scene::set_place(world.path().join("scenes"));
            let tail = log.clone();
            fastctx_platform::scene::set_tail(move || tail.recent());
            fastctx_platform::task::watch("node");
            // Before anything moves into the World; a newer World is refused here.
            if let Err(error) = world_format::claim(&world) {
                log.line(format_args!("{error}"));
                return Err(anyhow::Error::from(error).context("opening the World"));
            }
            let machine = machine::names(&world)?;
            log.line(format_args!("node {} starting as {}", env!("CARGO_PKG_VERSION"), machine.name));
            let lifetime = lifetime::inspect(supervised)
                .inspect_err(|error| log.line(format_args!("could not check the node's process containment: {error}")))
                .context("checking the node's process containment")?;
            if let Some(warning) = lifetime.warning() {
                log.line(&warning);
                eprintln!("fastctx: {warning}");
            }
            let fastctx = world_program::prepare(&fastctx_root).context("preparing the stable World program")?;

            // What is paused here holds from the first moment, before anything
            // recovered could go to a host (`risk`).
            let risk = risk::Risk::load(&world, &log);
            // An older World's records go into one directory per conversation before
            // anything reads them.
            recovery::prepare(&world, &log);
            let jobs_reconciled = recovery::reconcile(&world, &log);

            let (residents, problems) = residents::Residents::load(&world)?;
            residents.set_here(machine.name.clone());
            // Sealed as the sidecar keeps, before any conversation is recovered.
            risk.seal_loaded(&residents);
            let startup = startup::Recovery::new(&residents);
            for (path, error) in &problems {
                log.line(format_args!("could not read {}: {error}", path.display()));
            }

            // The proxy chosen in Fastctx goes before any hub is dialled.
            if let Err(error) = proxy_setting::take_kept(&world) {
                log.line(format_args!("{error}; the system's proxy is used"));
            }
            let memberships = world::load(&world).context("reading this computer's memberships")?;
            let endpoint = Endpoint::for_world(world.path())?;
            let listener = Listener::bind(&endpoint)?;
            log.line(format_args!("listening at {endpoint}"));
            // The processors shared evenly among the accounts whose jobs run here,
            // where the service was given its cgroup (`fastctx_platform::cpu_share`).
            let cpu_shares = match fastctx_platform::cpu_share::Shares::take_up(world.path()) {
                Ok(shares) => shares,
                Err(error) => {
                    log.line(format_args!("sharing the processors among the accounts' jobs: {error}"));
                    None
                }
            };
            if waits {
                no_longer_waiting(&world);
            }
            drop(startup_gate);

            // The app-server runs with the user's own environment, as every program
            // the node starts does, never with whatever started the node. The one
            // exception is which Codex: a `CODEX_HOME` the node itself was given
            // names it, for the node as for the app-server, which reads the same
            // variable.
            let mut environment =
                fastctx_platform::world_process_environment().context("reading the user's environment")?;
            if let Some(codex_home) = std::env::var_os("CODEX_HOME") {
                environment.retain(|(name, _)| !name.eq_ignore_ascii_case("CODEX_HOME"));
                environment.push(("CODEX_HOME".into(), codex_home));
            }
            let home = fastctx_platform::user_home().context("finding the home directory")?;
            fastctx_hosts::search_path::extend(&mut environment);
            let antigravity = antigravity::Antigravity::new(environment.clone());
            let codex_log = log.clone();
            let (codex, codex_heard) = codex::hosts::CodexHosts::new(
                launch::codex_home(&home, &environment),
                world.path().join("codex"),
                environment,
                Arc::new(move |line| codex_log.line(line)),
            );
            let claude = claude::Claude::new();
            let database = record_database::open(&world);
            if let Some(error) = database.fault() {
                log.line(format_args!("node record storage unavailable: {error}"));
            }
            if let Some(report) = database.salvaged() {
                log.line(format_args!(
                    "node record storage was damaged and set aside; what could be read was salvaged:
{report}"
                ));
            }
            if database.fault().is_none() {
                record_database::start_upgrade(&database, log.clone()).context("pinning the World upgrade snapshot")?;
            }
            let assets = match world::key(&world)
                .and_then(|key| assets::Assets::open(world.assets(), key, fastctx_root.to_path_buf()))
            {
                Ok(assets) => Some(assets),
                Err(error) => {
                    log.line(format_args!("the asset library is unavailable: {error}"));
                    None
                }
            };
            let content = match fastctx_content::Content::open(world.path()) {
                Ok(content) => Some(content),
                Err(error) => {
                    log.line(format_args!("the content database is unavailable: {error}"));
                    None
                }
            };
            let record_migration =
                record_database::register(&world, &database).context("opening the node record database")?;
            record_migration.report_to(log.clone());
            // What the ledger holds is taken in once it can be read, before
            // any conversation is recovered (`risk`).
            crate::risk::clear_readings(&world, &log);
            risk.settle(&world, &log, &residents, &machine);
            if let Err(error) = residents.seal(&database) {
                log.line(format_args!("reading the conversations deleted before: {error}"));
            }
            let book_database = activity_book::open(&world);
            if let Some(error) = book_database.fault() {
                log.line(format_args!("activity book storage unavailable: {error}"));
            }
            if let Some(report) = book_database.salvaged() {
                log.line(format_args!(
                    "activity book storage was damaged and set aside; what could be read was salvaged:
{report}"
                ));
            }
            // Built cyclically so the goal services can hold a weak handle back to the
            // node they reach account records and context through.
            let earlier = earlier_ways::Ways::read(&world, &log);
            fastctx_platform::lasting::remaking(earlier.remakes_tasks());
            fastctx_platform::waits::as_before(earlier.waits_earlier());
            let words_remembered = !earlier.words_came_earlier();
            record_payloads::stage_in_parts(earlier.payloads_in_parts());
            let usage = usage::Usage::open(world.path());
            let node = Arc::new_cyclic(|weak: &std::sync::Weak<Node>| Node {
                root: fastctx_root.to_path_buf(),
                world,
                durable_jobs: fastctx_jobs::Jobs::new(database.clone()),
                earlier,
                passes: Default::default(),
                reconcilers: Default::default(),
                submission_kinds: submission_fallback::Started::default(),
                workers: Default::default(),
                database,
                content,
                assets,
                book_database,
                record_migration,
                fastctx,
                machine: RwLock::new(machine),
                jobs: jobs::Jobs::new(),
                timers: Default::default(),
                turn_activity: Default::default(),
                goals: goals::connected(weak.clone()),
                native_watches: Default::default(),
                mcp_keeping: fastctx_platform::sync::Mutex::new(()),
                mcp_authorizing: Default::default(),
                job_watches: Default::default(),
                collect_output: tokio::sync::watch::Sender::new(()),
                plan_files: Default::default(),
                copies: Default::default(),
                context_bodies: Default::default(),
                replicas: Default::default(),
                history_shelves: Default::default(),
                history_imports: Default::default(),
                alone_ledgers: Default::default(),
                registered: Default::default(),
                collaboration_reads: Default::default(),
                desktop: Default::default(),
                timeline_usage: Default::default(),
                collaboration_followed: Default::default(),
                cut_histories: Default::default(),
                inventory: Default::default(),
                plan_reads: Default::default(),
                skill_copies: Default::default(),
                skill_folders: Default::default(),
                profile_files: Default::default(),
                skill_sources: Default::default(),
                skill_index: Default::default(),
                locations: Default::default(),
                said: Default::default(),
                contexts: Default::default(),
                context_deliveries: Default::default(),
                scratch_deliveries: Default::default(),
                native_context: Default::default(),
                job_files: Default::default(),
                run_dispatches: Default::default(),

                places: Default::default(),
                residents,
                codex,
                logins: logins::Logins::default(),
                unclaimed: codex::Unclaimed::default(),
                codex_agents: Default::default(),
                claude,
                antigravity,
                desk: desk::Desk::default(),
                watchers: watch::Watchers::default(),
                attached: Default::default(),
                idle_probes: Default::default(),
                retrying: Default::default(),
                composers: composer::Composers::default(),
                actions: Default::default(),
                long_controls: Default::default(),
                turn_slots: Default::default(),
                purges: Default::default(),
                limits: Default::default(),
                job_accounts: Default::default(),
                cpu_shares,
                file_searches: file_search::Searches::default(),
                line_sources: lines::Sources::default(),
                log,
                links: RwLock::new(std::collections::BTreeMap::new()),
                ways: tokio::sync::watch::channel(0).0,
                views: tokio::sync::watch::channel(0).0,
                topics: Arc::new(topics::Topics::new()),
                shown: tokio::sync::watch::channel(0).0,
                world_shown: Default::default(),
                memory_changes: tokio::sync::watch::channel(0).0,
                memories: Default::default(),
                background: Default::default(),
                facts: facts::Facts::default(),
                elsewhere: elsewhere::Answers::new(weak.clone()),
                forget_asks: forget::Asks::default(),
                stuck: Default::default(),
                usage,
                risk,
                incarnations: Default::default(),
                syncing: Default::default(),
                ledger_updates: Default::default(),
                taking: Default::default(),
                stops: Default::default(),
                following: Default::default(),
                job_ends: gates::Gates::new(fastctx_platform::doing::Rank::JOB_END, "job end"),
                copying: gates::Gates::new(fastctx_platform::doing::Rank::COPYING, "copying"),
                learned: Default::default(),
                words: signals::Signals::remembering(words_remembered),
                interrupts: Default::default(),
                births: Default::default(),
                on_deliveries: Default::default(),
                received: Default::default(),
                control_letters: Default::default(),
                outbox: Default::default(),
                delivery_work: Default::default(),
                on_stopping: Default::default(),
                on_delivering: Default::default(),
                notifying_jobs: Default::default(),
                startup,
                effects_ready: std::sync::atomic::AtomicBool::new(false),
                effects_changed: tokio::sync::Notify::new(),
                // A watcher that falls behind tells its session to list again, so
                // the capacity only bounds how many changes are told one by one.
                tools: tokio::sync::broadcast::channel(64).0,
                handoff: Arc::new(handoff::Handoff::default()),
                features: features::Switches::default(),
                own_collab: own_collab::Keeping::default(),
                own_history: history::own_switch::Keeping::default(),
                renewal,
                updates: Default::default(),
                supervised,
                windows: lifetime::windows::Windows::new(&lifetime),
                lifetime,
                started: jiff::Timestamp::now(),
            });
            Ok::<_, anyhow::Error>((node, listener, memberships, codex_heard, jobs_reconciled, ownership))
        })
        .await??;
    let preparing = node.clone();
    fastctx_platform::task::spawn_blocking(move || {
        let node = preparing;
        #[cfg(target_os = "linux")]
        login_transfer::fence(&node)?;
        logins::workbench::know_defaults(&node);
        // The third version's projects are kept as this computer's own, to be
        // carried into its account at its hub.
        let (kept, problems) =
            ledger::third::migrate(&node.world, &node.machine()).context("keeping the third version's projects")?;
        for town in kept {
            node.log.line(format_args!("kept {town}, a project of the network's third version, to carry into the hub"));
        }
        for problem in problems {
            node.log.line(format_args!("could not keep a project of the network's third version: {problem}"));
        }
        for problem in ledger::finish(&node).context("reading the towns' ledgers")? {
            node.log.line(format_args!("could not finish a ledger entry: {problem}"));
        }
        town::guard::start(&node).context("watching the towns' ledgers")?;
        town::description::start(&node);
        // The asset library is on the networks whose memberships stand and
        // off every other before any link writes for one: what a network
        // this computer left, and stopped before it was let go, goes now.
        let standing: Vec<_> = memberships
            .iter()
            .map(|membership| membership.id.clone())
            .filter(|hub| world::standing(&node.world, hub))
            .collect();
        // One that fails is set right later: a network's driver joins it,
        // the upkeep leaves what no membership stands for.
        if let Err(why) = assets::membership::settle(&node, &standing) {
            node.log.line(format_args!("settling which networks the asset library is on: {why}"));
        }
        for membership in memberships {
            node.log
                .line(format_args!("on the hub {} ({}) as {}", membership.hub_name, membership.id, membership.name));
            world::start(&node, membership).context("starting a link to a hub")?;
        }
        assets::commits::start(&node);
        assets::upkeep::start(&node);
        replicas::cleanup::start(&node);
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    codex::listen(node.clone(), codex_heard.events);
    logins::limits::listen(node.clone(), codex_heard.limits);
    logins::heard::listen(node.clone(), codex_heard.said);
    let preparing = node.clone();
    fastctx_platform::task::spawn_blocking(move || {
        let node = preparing;
        updates::observe(&node);
        claude::start(&node).context("writing the World's Claude Code plugin")?;
        composer::prepare_recovery(&node);
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    let recovering = node.clone();
    let stays = start_faults::stays(node.world.clone(), node.earlier.vital_start_earlier());
    // What follows names the node's kinds of work, recovers each
    // conversation and starts what serves them: a node whose start stopped
    // part way would take in words and never hand them over.
    fastctx_platform::task::spawn_vital(
        "starting the node's work",
        async move {
            let node = recovering;
            // A drill has the start stop on a fault here, to see the process end
            // and be started anew.
            fastctx_platform::lab::panic_at("node-start", String::new);
            // The queue starts whatever becomes of recovery: controls, answers
            // and waking a host wait on it, and what runs them waits for its
            // conversation to be ready itself. What is started with recovered
            // work below names its own kinds then.
            timeline::register(&node);
            attachments::kept_here::clear_left(&node);
            job_assets::start(&node);
            assets::logs::start(&node);
            claude::tool_results::start(&node);

            management::register(&node);
            record_changes::register(&node);
            record_writes::register(&node);
            control::submission::register(&node);
            talk::submission::register(&node);
            goals::submission::register(&node);
            retired::register(&node);
            logins::submitted::register(&node);
            content_upkeep::register(&node);
            outbox::register(&node);
            control_queue::register(&node);
            composer::compaction::register(&node);
            lifecycle::retry::register(&node);
            claude::register(&node);
            if node.earlier.reconcilers() {
                reconciler::start(&node);
            }
            let (durable_jobs, log) = (node.durable_jobs.clone(), node.log.clone());
            fastctx_platform::lasting::spawn(move || {
                let (durable_jobs, log) = (durable_jobs.clone(), log.clone());
                async move {
                    let (mut again, mut said) = (crate::again::Again::default(), String::new());
                    while let Err(error) = durable_jobs.start().await {
                        let error = error.to_string();
                        if error != said {
                            log.line(format_args!("starting durable jobs; trying again: {error}"));
                            said = error;
                        }
                        tokio::time::sleep(again.next().max(std::time::Duration::from_secs(1))).await;
                    }
                }
            });
            if let Err(error) = node.record_migration.wait_started().await {
                node.log.line(format_args!("record recovery remains unavailable: {error}"));
                node.effects_ready.store(true, std::sync::atomic::Ordering::Release);
                node.effects_changed.notify_waiters();
                return;
            }
            // Even an empty installation reads scoped job receipts during
            // the initial sweep. Wait for the record reader to open.
            retention::start(&node);
            startup::recover(&node).await;
            node.effects_ready.store(true, std::sync::atomic::Ordering::Release);
            node.effects_changed.notify_waiters();
            if node.database.fault().is_some() {
                node.log.line("record recovery is unavailable; durable work remains pending until storage is repaired");
                return;
            }
            let log = node.log.clone();
            if let Err(error) = fastctx_platform::task::spawn_blocking(move || {
                stops::recover(&node);
                delivery::work::recover(&node);
                composer::resume(&node);
                composer::keep(&node);
                lifecycle::start(&node);
                idle_compaction::start(&node);
                conversation_retention::expiry::start(&node);
                recovery::start(&node, jobs_reconciled);
                goals::start(&node);
                account_watches::start(&node);
                skills::follow(&node);
                on_delivery::resume(&node);
                received::resume(&node);
                control_letters::resume(&node);
                job_receipts::start(&node);
                obligations::start(&node);
                placement::copies::start(&node);
                skills::copies::start(&node);
                replicas::intake::start(&node);
                skills::folder::start(&node);
                profile::files::start(&node);
                skills::sources::start(&node);
                plan_file::start(&node);
                profile::session::start(&node);
                context::start(&node);
                turn_evidence::submitted::start(&node);
                network_changes::start(&node);
                logins::sign_in_refresh::register(&node);
                updates::start(&node);
                afoot::start(&node);
                usage::watch(&node);
                risk::observe(&node);
                forget::start(&node);
            })
            .await
            {
                log.line(format_args!("starting recovered work: {error}"));
                // Stopped on a fault, it left what comes after it unstarted.
                if let Ok(fault) = error.try_into_panic() {
                    std::panic::resume_unwind(fault);
                }
            }
        },
        stays,
    );
    // The job runners sleep until the earliest job falls due by the clock
    // they slept by: a machine that wakes from sleep, or whose ways changed
    // as it does, has them look again at once (codex-8cc17361).
    let ways = node.ways.subscribe();
    fastctx_platform::lasting::spawn(move || {
        let mut ways = ways.clone();
        async move {
            while ways.changed().await.is_ok() {
                fastctx_jobs::stir_all();
            }
        }
    });
    let jobs_node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let jobs_node = jobs_node.clone();
        async move {
            if jobs_node.record_migration.wait_started().await.is_err() {
                return;
            }
            if jobs_node.database.fault().is_some() {
                return;
            }
            let mut again = again::Again::default();
            loop {
                match inbox::settle_jobs(&jobs_node).await {
                    Ok(problems) if problems.is_empty() => break,
                    Ok(problems) => {
                        // Records still moving in are not yet, not a problem.
                        for (path, error) in
                            problems.iter().filter(|(_, error)| error.kind() != std::io::ErrorKind::WouldBlock)
                        {
                            jobs_node.log.line(format_args!("could not tell what {} owes: {error}", path.display()));
                        }
                    }
                    Err(error) => jobs_node.log.line(format_args!("recovering job notifications: {error}")),
                }
                tokio::time::sleep(again.next()).await;
            }
        }
    });

    // What an old fastctx left here is put away in the background; nothing
    // still in use is touched (`world-upgrade.md`).
    let cleaning = node.clone();
    fastctx_platform::task::spawn_blocking(move || legacy(&cleaning));

    // An apply cut short holds copies of the hosts' settings until it is
    // finished; they go as soon as the node is up (`world-run.md`, apply).
    // Then the World's tools in each login are brought up to what this
    // fastctx writes (`world-agent-logins.md`, 接入跟着版本走).
    let integrating = node.clone();
    fastctx_platform::task::spawn(async move {
        let settling = integrating.clone();
        let settled = fastctx_platform::task::spawn_blocking(move || {
            for problem in fastctx_install::apply::settle(&settling.root) {
                settling.log.line(format_args!("settling an interrupted apply: {problem}"));
            }
            login_identity::refresh(&settling);
        })
        .await;
        if let Err(error) = settled {
            integrating.log.line(format_args!("settling the World's tools in the logins: {error}"));
        }
        // The logins are watched however bringing them up to date went.
        if let Err(fault) = fastctx_platform::task::guarded(logins::refresh::all(&integrating)).await {
            integrating.log.line(format_args!("bringing the World's tools in the logins up to date: {fault}"));
        }
        logins::watch::start(&integrating);
    });

    if let Some(supervision) = supervision {
        handoff::follow(node.clone(), supervision);
    }

    #[cfg(target_os = "linux")]
    login_transfer::managed::online(&node);
    renewal::resume(&node);

    ending::start(node.log.clone()).context("starting node stop diagnostics")?;
    stuck::start(&node);
    checks::start(&node);
    reopen::start(&node);
    memory_room::start(&node);
    limits::start(&node);
    node.windows.follow(&node);
    let watchdog = watchdog::Watchdog::start().context("starting the control-loop watchdog")?;
    // Accepting fails over and over while no descriptor is left: it waits a
    // little longer each time, and says so once, until one is accepted.
    let mut refused = 0u32;
    loop {
        let accepted = tokio::select! {
            // A ready watchdog request precedes a flood of new clients;
            // its scheduling must not depend on random select fairness.
            biased;
            () = watchdog.requested() => {
                if node.links().iter().any(|link| link.failed()) {
                    crate::ending::with_reason(1, "a link task ended unexpectedly; exiting for the service to restart it".into());
                }
                continue;
            },
            accepted = record_migration::after_open(&node, listener.accept()) => accepted,
        };
        match accepted {
            Ok(connection) => {
                refused = 0;
                watchdog.progress();
                fastctx_platform::task::spawn(server::serve(node.clone(), connection));
            }
            // One client failing to connect does not stop the others.
            Err(error) => {
                if refused == 0 {
                    node.log.line(format_args!("accepting a connection: {error}"));
                }
                refused = refused.saturating_add(1);
                let pause = std::time::Duration::from_millis(10u64 << refused.min(7));
                tokio::select! {
                    biased;
                    () = watchdog.requested() => {}
                    () = tokio::time::sleep(pause) => {}
                }
            }
        }
    }
}

#[cfg(feature = "storage-drill")]
#[doc(hidden)]
pub use storage_drill::{migration as record_migration_drill, run as record_drill, transfer as record_transfer_drill};
#[cfg(feature = "storage-drill")]
mod storage_drill;
/// Holds a copy of a usage ledger's days' index against its day files (the
/// drill `usage_days_drill`).
#[cfg(feature = "storage-drill")]
#[doc(hidden)]
pub use usage::day_index_drill::run as usage_days_drill;

/// A reader holding a line source leaves the rest of it going (the release
/// test `line_sources`).
#[doc(hidden)]
pub use lines::drill::run as line_source_drill;

pub use conversation_store::transfer::status::ConversationImport;

/// Compacts the asset library in `directory` while this machine's node is
/// stopped and its lock held (`fastctx data compact`): a line for each of
/// its databases, saying what it came to.
pub fn compact_library(directory: &std::path::Path) -> std::io::Result<Vec<String>> {
    use fastctx_storage::Compacted;
    let compacted = fastctx_content::v2::compact(directory).map_err(std::io::Error::other)?;
    Ok(compacted
        .into_iter()
        .map(|(name, compacted)| match compacted {
            Compacted::Absent => format!("{name}: not there"),
            Compacted::NoRoom { free, needed } => {
                format!("{name}: left as it is, {} MiB free where {} MiB are needed", free >> 20, needed >> 20)
            }
            Compacted::Done { before, after } => format!("{name}: {} MiB -> {} MiB", before >> 20, after >> 20),
        })
        .collect())
}

/// Lists durable import progress and rejected offers without modifying the node.
pub fn conversation_imports(root: &std::path::Path) -> std::io::Result<Vec<ConversationImport>> {
    world_format::check(&WorldDir::under(root))?;
    conversation_store::transfer::status::list(root)
}

/// A conversation's records written beside it for another machine to take.
pub struct ExportedConversation {
    pub bundle: std::path::PathBuf,
    /// The export's name between machines: the one taking it keeps it, and
    /// this machine lets the conversation go by it.
    pub fingerprint: String,
    /// Where the release of the streams this machine orders in the
    /// conversation is, to the machine named (design §28.10); none when none
    /// was named, or it orders none.
    pub release: Option<std::path::PathBuf>,
}

/// Exports every conversation-owned table into its directory while the node is
/// stopped. Copy that directory with its host records before starting the target.
/// With `to`, the machine it goes to, the streams this machine orders in the
/// conversation are released to that machine beside it: there they are
/// ordered from then on (design §28.10); without, they are held there as a
/// replica.
pub fn export_conversation(
    root: &std::path::Path,
    conversation: &str,
    to: Option<&str>,
) -> std::io::Result<ExportedConversation> {
    let world = WorldDir::under(root);
    world_format::check(&world)?;
    let (bundle, fingerprint) = conversation_store::transfer::exporting::export(root, conversation)?;
    let directory = bundle.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    let release = match to {
        Some(to) => {
            let _owner = fastctx_platform::FileLock::try_acquire(&world.node_lock())?.ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::WouldBlock,
                    "stop the source node before exporting a conversation",
                )
            })?;
            risk::not_moved_sealed(&world, conversation)?;
            assets::release::export(&world, &directory, conversation, to)?
        }
        // Held there as a replica: what an earlier export released goes
        // (AP07).
        None => {
            assets::release::clear(&directory)?;
            None
        }
    };
    Ok(ExportedConversation { bundle, fingerprint, release })
}

/// Lets a conversation go from this stopped node once another machine took
/// its export whole, named by that export's fingerprint; says where its
/// directory was set aside.
pub fn release_conversation(
    root: &std::path::Path,
    conversation: &str,
    fingerprint: &str,
) -> std::io::Result<std::path::PathBuf> {
    let world = WorldDir::under(root);
    world_format::check(&world)?;
    conversation_store::transfer::release::release(root, conversation, fingerprint)
}
