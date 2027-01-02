//! A machine's link to one hub, held by its node.
//!
//! The link keeps one control connection to the hub open for as long as the
//! node runs, connecting again whenever it drops: by its own line, and when
//! that is down through a machine that allows direct connections and
//! forwards the hub's bytes. Over it the node calls other machines and
//! answers their calls, sends letters and takes the letters kept for it,
//! and asks the hub for its view of the directory and to make changes for
//! an account. With the machines that allow direct connections it keeps
//! direct links besides (`direct`), and calls between the two go over those
//! while they are up. Everything another machine says is checked here
//! against the view before the node sees it, whichever way it came: that it
//! is for this machine, and that the directory lets the sender say it for
//! the account it names (`crate::directory`). The node checks again what
//! each call asks.

pub mod account_records;
mod accounts;
mod addresses;
pub mod admission;
mod afoot;
mod answer_pack;
mod answering;
mod answers;
mod asked;
pub use asked::question_kind;
mod asset_lines;
mod assets;
mod calls;
mod changes;
mod clock;
mod collab;
mod conversation_history;
mod declarations;
mod direct;
mod heartbeat;
mod history_api;
mod history_catalogs;
mod history_switch;
mod kernel;
mod layer;
mod ledger;
mod letters;
mod owned_plans;
mod owned_records;
mod posting;
pub mod residence;
mod topic_history;
mod view_index;
pub use posting::{Posted, Posting};
mod line;
mod login_identity;
mod machine_log;
mod memory;
mod moving;
mod outgoing;
mod plan_copies;
mod plans;
mod presence;
mod profile;
mod questions;
mod session;
mod skill_files;
pub mod skill_sources;
pub mod state;
mod update_policy;
mod version_parts;
pub mod versions;
mod view_changes;
mod watching;
mod ways;
pub use watching::{Input as WatchInput, Watching};

use fastctx_platform::sync::Mutex;
use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, MutexGuard, Weak};

use fastctx_types::access::{Purpose, TownId};
use fastctx_types::contract::Pool;
use fastctx_types::remote::{Letter, RemoteCall, RemoteResult};
use fastctx_types::{AccountName, MachineName};
use jiff::Timestamp;
use tokio::sync::{Notify, mpsc, oneshot, watch};

use crate::data::{Endpoint, Stream};
use crate::dial::Upstream;
use crate::directory::View;
use crate::envelope::{Envelope, Kind};
use crate::message::LetterId;
use crate::sign::{Domain, PublicKey, SecretKey, Signed};
use crate::wire::{CallStatus, Change, Question, Told};
pub use afoot::Elsewhere;
pub use asset_lines::{AssetLine, Given, LINES_AT_ONCE, PutAsked};
pub use assets::{Incoming, Outgoing};
pub use direct::DataWay;
pub(crate) use direct::Demand;
pub use ledger::{Page, PageItem};
use state::{Counter, LettersFile};
pub use state::{Membership, NetDir};
pub use ways::Way;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What a caller does with its end of a call's data connection, the source.
pub type Feed = Box<dyn FnOnce(Stream) -> BoxFuture<Result<(), String>> + Send>;

/// Who says something to this machine: the member it comes from, and the
/// account it speaks for there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    /// The member, by its name now.
    pub machine: MachineName,
    pub account: AccountName,
    /// The admitted computer's immutable public identity.
    pub key: PublicKey,
    /// Its known names, retained only for older stored records.
    pub names: Vec<MachineName>,
    /// The original envelope name, used only to admit older message bodies.
    pub sent_as: MachineName,
    /// Where a letter came in its hub's numbering: once that place is
    /// acknowledged, what the letter did is settled. None for a call.
    pub received: Option<fastctx_storage::receipts::Reference>,
}

/// What the link hands the node: calls to answer and letters to keep.
pub trait Node: Send + Sync + 'static {
    /// Waits for this caller's fair share, before opening or executing work.
    fn acquire(
        &self,
        request: admission::Request,
    ) -> BoxFuture<Result<admission::Admitted, fastctx_types::ipc::Failure>> {
        let place = self.place(&request.machine, &request.account, request.pool);
        Box::pin(async move {
            place.map(|guard| {
                Arc::new(admission::Held { _guard: fastctx_platform::sync::Mutex::new(guard) }) as admission::Admitted
            })
        })
    }
    fn codex_budget(&self, _home: Option<std::path::PathBuf>) -> BoxFuture<Result<bool, String>> {
        Box::pin(async { Ok(false) })
    }
    /// Known local login directories, without scanning or asking a host.
    fn login_homes(&self, agent: &fastctx_types::AgentName) -> Result<Vec<(std::path::PathBuf, bool)>, String> {
        Err(format!("this device has no local {agent} logins"))
    }
    /// Whether one of this machine's logins has the workbench open, once
    /// that is known (`world-layers.md`): told the hub with each heartbeat,
    /// so it must answer at once.
    fn workbench(&self) -> Option<bool> {
        None
    }
    /// The numbers this machine's answers to others stand at
    /// (`crate::wire::Up::Ping::numbers`): told the hub with each heartbeat,
    /// so it must answer at once.
    fn numbers(&self) -> Option<fastctx_types::numbers::Numbers> {
        None
    }
    /// Takes the place a call from `from` takes here while it is answered,
    /// of the kind `pool` (`fastctx_types::contract::Pool`), before anything
    /// waits on it; or says why there is none: this machine is answering as
    /// many of that kind as it takes. The place is let go when the guard is
    /// dropped.
    fn place(
        &self,
        machine: &MachineName,
        account: &AccountName,
        pool: Pool,
    ) -> Result<Box<dyn Send>, fastctx_types::ipc::Failure> {
        let _ = (machine, account, pool);
        Ok(Box::new(()))
    }
    /// Admits a call and keeps its work alive through writing the reply,
    /// including a large reply's data transfer. Streams may return no guard.
    fn answering(&self, call: &RemoteCall) -> Result<Option<Box<dyn Send>>, fastctx_types::ipc::Failure>;
    /// Does what `from` asks and answers. A call that comes with a data
    /// connection hands over this machine's end of it, the sink.
    fn call(&self, from: Caller, call: RemoteCall, stream: Option<Stream>) -> BoxFuture<RemoteResult>;
    /// Keeps a letter from `from`, which it named `id` and sent for
    /// `purpose`. An inner error says why the letter cannot be taken, and it
    /// is set aside with that reason; an outer one is a failure of this
    /// machine, and the letter comes again, with the same id, as it may once
    /// more when this machine stops before it records having taken it.
    fn letter(
        &self,
        from: Caller,
        purpose: Purpose,
        id: LetterId,
        letter: Letter,
    ) -> BoxFuture<io::Result<Result<(), String>>>;
    /// The ledger of `town`, or of every project when `None`, may have
    /// entries this machine does not have yet.
    fn ledger_changed(&self, town: Option<TownId>);
    fn history_changed(&self, town: TownId, _name: String, _version: u64) {
        self.ledger_changed(Some(town));
    }
    /// The hub's asset sync told this machine something unasked.
    fn assets_pushed(&self, _push: fastctx_types::assets::Push) {}
    fn replicas_changed(&self) {
        self.ledger_changed(None);
    }
    /// This machine's view of the directory may have changed: the link has
    /// just asked the hub.
    fn directory_changed(&self) {}
    /// Only how a member is connected changed; the directory's authority and
    /// project contents are unchanged. Implementations may retain a full refresh.
    fn presence_changed(&self) {
        self.directory_changed();
    }
    /// Only what a member's answers stand at changed (`Presence::numbers`):
    /// nothing of how it is reached, nor of what anyone may do. A machine at
    /// work moves them every few seconds; what reads them follows, and no
    /// more than that is done.
    fn numbers_changed(&self) {
        self.presence_changed();
    }
    /// An account record changed; consumers fetch the authoritative body as needed.
    fn account_record_changed(&self, _change: &fastctx_types::account_records::Changed) {}
    /// The hub calls this machine `to` now, no longer `from`.
    fn renamed(&self, from: &MachineName, to: &MachineName) {
        let _ = (from, to);
    }
    /// The link connected to the hub again and has asked it for the view.
    fn connected(&self) {}
    /// The hub ended this machine's place on it, for good: the machine was
    /// taken off, or, `dissolved`, the whole network was; `then`, what its
    /// remover asked it to do now.
    fn place_ended(&self, dissolved: bool, then: Option<fastctx_types::uninstall::Then>) {
        let _ = (dissolved, then);
    }
    /// The ways to other machines may have changed (`Link::way_to`): the
    /// line to the hub came or went, the hub said anew who is online, or a
    /// direct link came up or went down.
    fn ways_changed(&self) {}
    /// What the hub told of what is afoot on the other machines changed
    /// (`Link::afoot`), or the session on now has given its first telling
    /// of it (`Link::afoot_ready`).
    fn afoot_changed(&self) {}
    /// Deletes what this member keeps of the conversation the hub has it
    /// forget, and says how that went (`crate::wire::Down::Forget`). The hub
    /// tells it again at the next session until it says it is done, so it
    /// may come for what is gone already.
    fn forget(&self, forgetting: crate::wire::Forgetting) -> BoxFuture<crate::wire::Forgot>;
    /// Lets go of what this member keeps of an account the hub deleted, and
    /// says how that went (`crate::wire::Down::ForgetAccount`). The hub tells
    /// it again at the next session until it says it is done. A member that
    /// keeps nothing done for an account is done at once.
    fn forget_account(&self, forgetting: crate::wire::AccountForgetting) -> BoxFuture<crate::wire::Forgot> {
        let _ = forgetting;
        Box::pin(async { crate::wire::Forgot::Done })
    }
    /// Whether this member deletes the conversations born on it under an
    /// assistance the hub ended (`purge`), as its session says.
    fn purges(&self) -> bool {
        false
    }
    /// Does a step of deleting what was born under an assistance ended for
    /// good, and says how that went (`crate::wire::Down::Purge`). The hub asks
    /// again until it is answered, so it may come for what is done already.
    /// Asked only of a member that says it `purges`.
    fn purge(&self, purging: crate::wire::Purging) -> BoxFuture<crate::wire::Purged> {
        let _ = purging;
        Box::pin(async { crate::wire::Purged::Failed { reason: "this member deletes no conversations".into() } })
    }
    /// What the hub tells of the network's versions changed
    /// (`Link::versions`).
    fn versions_changed(&self) {}
    /// Retains a local package throughout preparation and delivery to a hub.
    fn retain_package(&self, version: &str) -> Box<dyn Send + Sync> {
        let _ = version;
        Box::new(())
    }
    /// Brings here the package the hub asks for, for machines that cannot
    /// reach GitHub, checked against its signature, and says where it is
    /// (`crate::wire::Down::Fetch`).
    fn relay(
        &self,
        fetch: fastctx_types::update::Fetch,
        progress: tokio::sync::watch::Sender<fastctx_types::update::PackageProgress>,
    ) -> BoxFuture<Result<std::path::PathBuf, String>> {
        let _ = (fetch, progress);
        Box::pin(async { Err("this device does not fetch packages for others".to_string()) })
    }
    /// Lets other computers reach this machine at exactly the TCP `ports`
    /// through its own firewall, as far as the World does that, and says
    /// what it knows of that firewall: this machine takes direct connections
    /// there (`crate::peer`). With no ports, what was let in before is
    /// closed again. It may block.
    fn open_ports(&self, ports: &BTreeSet<u16>) -> Result<crate::wire::Firewall, String> {
        let _ = ports;
        Ok(crate::wire::Firewall::Unknown { why: "this device does not look at its firewall".to_string() })
    }
    fn log(&self, line: String);
}

/// How the link stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not connected; trying. `last_error` says why the last try failed.
    Connecting { since: Timestamp, last_error: Option<String> },
    /// Connected at `address`, to the hub or through the machine `through`
    /// that forwards to it; `route` says the way the connection leaves this
    /// machine.
    Online { since: Timestamp, address: SocketAddr, through: Option<String>, route: fastctx_types::world::Route },
    /// The hub removed this machine, or the link was stopped locally.
    /// Other refusals remain retryable.
    Stopped { reason: String },
}

/// Why a call got no answer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CallFailure {
    #[error("this machine is not connected to the hub now ({reason}); nothing was sent")]
    NotConnected { reason: String },
    /// The machines are not listed: a session sees only those it may reach
    /// (`world-network.md`, 一个居民替谁干活), which `fastctx nodes` lists.
    #[error("there is no machine named {name}; `fastctx nodes` lists those within reach")]
    NotMember { name: MachineName },
    #[error("{name} is offline{}", last_seen.map(offline_for).unwrap_or_default())]
    Offline { name: MachineName, last_seen: Option<Timestamp> },
    #[error("the hub did not pass the call to {name}: {reason}; nothing ran there")]
    Refused { name: MachineName, reason: String },
    #[error("the call to {name} was not made: {reason}; nothing ran there")]
    NotAllowed { name: MachineName, reason: String },
    #[error("{name} did not answer ({reason}); whether it did what was asked is not known")]
    Unknown { name: MachineName, reason: String },
    /// It answered, in a form this release cannot read: a newer release's.
    #[error(
        "{name} answered in a form this Fastctx cannot read ({reason}): it may run a newer release; whether it did what was asked is not known"
    )]
    Unreadable { name: MachineName, reason: String },
    #[error("the call did not reach {name} ({reason}); nothing ran there")]
    Unreachable { name: MachineName, reason: String },
}

/// How long a machine has been offline, as `fastctx nodes` writes it: its
/// reader knows no machine's clock or zone.
fn offline_for(last_seen: Timestamp) -> String {
    let seconds = Timestamp::now().as_second().saturating_sub(last_seen.as_second()).max(0);
    let span = match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => match seconds % 3600 / 60 {
            0 => format!("{}h", seconds / 3600),
            minutes => format!("{}h{minutes}m", seconds / 3600),
        },
        _ => match seconds % 86_400 / 3600 {
            0 => format!("{}d", seconds / 86_400),
            hours => format!("{}d{hours}h", seconds / 86_400),
        },
    };
    format!(" for {span}")
}

#[derive(Clone)]
pub struct Link {
    inner: Arc<Inner>,
}

/// What a call went out on, so the end of that connection ends only the
/// calls on it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CallOn {
    /// The control connection to the hub of this generation.
    Hub(u64),
    /// The direct link with that machine, of this generation.
    Peer(MachineName, u64),
}

/// Where a call another machine made is answered.
pub(crate) enum Replier {
    /// Through the hub, which numbered the call.
    Hub(outgoing::Outgoing, u64),
    /// Over the direct link it came on, numbered by its caller.
    Peer(Arc<direct::PeerConn>, u64),
}

pub(crate) struct Inner {
    declarations: declarations::Declarations,
    /// This link itself, for what it starts that outlives a call.
    this: Weak<Inner>,
    dir: NetDir,
    /// The hub this link is to, the certificate pinned for it, and what
    /// kind of member this is there: none of them changes.
    hub: crate::ids::HubId,
    cert: crate::ids::CertPin,
    kind: crate::directory::Kind,
    /// This machine's place on the hub as its membership file keeps it: its
    /// name there changes when the hub renames it (`Inner::follow_name`).
    membership: Mutex<Membership>,
    /// Explicit removal survives a disconnected restart until readmission.
    membership_ended: std::sync::atomic::AtomicBool,
    /// The membership file is written one write at a time, off the lock
    /// that holds the membership (`change_membership`).
    membership_writing: Mutex<()>,
    /// Where the hub is reached now (`addresses`): the membership's, until
    /// a hub that moved says otherwise.
    addresses: Mutex<Vec<SocketAddr>>,
    key: Arc<SecretKey>,
    node: Arc<dyn Node>,
    /// The node's own runtime: what the hub's frames mean is handled there,
    /// never on the lines' threads (`crate::threads`).
    node_runtime: tokio::runtime::Handle,
    counter: Counter,
    /// Held only to read or change the letters' state in memory.
    letters: Mutex<Letters>,
    /// What of the letters goes to disk, the letters file and the outbox, is
    /// written one write at a time under this, on a thread meant to block.
    letters_writing: Mutex<()>,
    /// How far the hub holds this machine's letters, as the heartbeat on the
    /// lines' thread reads it without a lock.
    held_now: AtomicU64,
    /// Replaced whole on each refresh, so a reader holds it as it was.
    view: Mutex<Arc<View>>,
    /// Publish a view and notify its readers before another view supersedes it.
    publishing_view: Mutex<view_changes::Publication>,
    /// Gaps in a session's deltas request a fresh view from its single reader.
    view_requested: Notify,
    /// One refresh of the view at a time, or one change to it; others wait,
    /// and one that waited takes what a refresh begun meanwhile found.
    refreshing: tokio::sync::Mutex<Refreshed>,
    /// How many refreshes of the view began.
    refreshes: AtomicU64,
    /// The connection on which the hub last gave the whole view, 0 before
    /// any (`Link::view_current`).
    view_synced: AtomicU64,
    /// Wakes editors waiting for a committed record to appear in a pushed view.
    view_updates: Notify,
    /// Whether a write of the view to disk is due, and when the last one
    /// began (`view_changes`).
    keeping: std::sync::atomic::AtomicBool,
    kept_at: Mutex<Option<std::time::Instant>>,
    status: watch::Sender<Status>,
    record_changes: tokio::sync::broadcast::Sender<Option<fastctx_types::account_records::Changed>>,
    history_catalogs: history_catalogs::Catalogs,
    connection: Mutex<Option<Connection>>,
    calls: Mutex<HashMap<u64, Waiter>>,
    watching: watching::Pools,
    /// The asset lines open to the hub (`asset_lines`).
    lines: Arc<asset_lines::Lines>,
    /// The calls of other machines this one is answering (`answers`).
    answers: answers::Answers,
    asks: questions::Questions,
    next_id: AtomicU64,
    /// Woken when a letter is put in the outbox.
    outbox_changed: Notify,
    /// Held while one of the hub's letters is taken (`session::take_letters`).
    taking: fastctx_platform::doing::Mutex<()>,
    /// What this session was last told of how each machine is connected,
    /// and when among the hub's changes (`presence`).
    presences: Mutex<HashMap<MachineName, presence::Latest>>,
    /// The hub's clock beside this machine's (`clock`).
    clock: Mutex<clock::Clock>,
    /// An application knows when its network changed or it returned to the foreground.
    reconnect: Notify,
    /// The session on now is to be asked at once whether the hub still
    /// hears it (`session::run`).
    check: Notify,
    /// When sessions were last dialled anew for stalling (`may_renew`).
    renewed: Mutex<std::collections::VecDeque<std::time::Instant>>,
    /// How many of those checks the hub answered.
    checks: watch::Sender<u64>,
    /// What this machine tells with its heartbeat changed: it is told at
    /// once (`Link::tell`).
    tell: Notify,
    /// Woken when the ways to the hub this machine should connect by changed.
    rerouted: Notify,
    /// The way to the hub that last opened a session: tried first next time,
    /// so a machine whose own line is closed does not wait it out on every
    /// return (`session::connect`).
    last_way: Mutex<Option<Upstream>>,
    /// Counts the changes of this machine's network the link noticed; the
    /// direct links dial again at once on each.
    network: watch::Sender<u64>,
    /// The round trip to the hub, as last measured.
    hub_ms: Mutex<Option<u32>>,
    /// How the line to the hub has held (`line`).
    line: Mutex<line::Line>,
    /// Each change to the line is kept on disk off the lines' thread; the
    /// writes go one at a time, and a write that a later change outdated is
    /// left to the later one (`line`).
    line_changes: AtomicU64,
    line_writing: Mutex<()>,
    /// The direct links (`direct`).
    direct: direct::Direct,
    /// What is afoot here and elsewhere (`afoot`).
    afoots: afoot::Afoots,
    /// The versions told and heard (`versions`).
    versions: versions::Versions,
    /// The task that keeps the connection.
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// The hub said, refusing this machine, that its network was dissolved.
    dissolved: std::sync::atomic::AtomicBool,
    /// The hub said, refusing this machine, what it is to do now.
    then: Mutex<Option<fastctx_types::uninstall::Then>>,
}

#[derive(Clone, Copy)]
struct Letters {
    file: LettersFile,
    /// The number the next letter gets.
    next: u64,
}

/// What the last refresh of the view found, by its number.
#[derive(Default)]
pub(crate) struct Refreshed {
    generation: Option<u64>,
    last: Option<(u64, Result<(), String>)>,
}

/// The current connection: where to put frames to send on it, and the way
/// to the hub it is on, which data connections take first.
#[derive(Clone)]
pub(crate) struct Connection {
    codex_budgets: bool,
    generation: u64,
    closed: watch::Receiver<Option<String>>,
    up: outgoing::Outgoing,
    upstream: Upstream,
    /// The address it was dialed at: one of the hub's, or a forwarder's.
    address: SocketAddr,
    /// The ways this machine tried, through the one it is on.
    tried: Vec<Upstream>,
}

/// A call waiting for what answers it.
pub(crate) struct Waiter {
    events: mpsc::UnboundedSender<CallEvent>,
    on: CallOn,
    reopenable: bool,
}

pub(crate) enum CallEvent {
    Status(CallStatus),
    /// The envelope the hub says answers the call, not yet checked.
    Answered(Envelope),
    /// The connection the call went out on ended.
    Disconnected(String),
}

impl Link {
    /// Starts the link of the machine `membership` describes, which says
    /// who it is with `key`.
    pub fn start(dir: NetDir, membership: Membership, key: SecretKey, node: Arc<dyn Node>) -> io::Result<Self> {
        Self::start_with_changes(dir, membership, key, node, true)
    }

    /// Starts a link whose network and resume notifications are supplied by
    /// its application through [`Link::reconnect`]. Heartbeats and automatic
    /// retries still run here. Mobile applications own their OS callbacks.
    pub fn start_managed(dir: NetDir, membership: Membership, key: SecretKey, node: Arc<dyn Node>) -> io::Result<Self> {
        Self::start_with_changes(dir, membership, key, node, false)
    }

    fn start_with_changes(
        mut dir: NetDir,
        membership: Membership,
        key: SecretKey,
        node: Arc<dyn Node>,
        watch_changes: bool,
    ) -> io::Result<Self> {
        dir.prepare()?;
        dir.open_database(&membership.id)?;
        let counter = Counter::open(dir.counter())?;
        let letters_file = match state::read::<LettersFile>(&dir.letters()) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let file = LettersFile { epoch: u64::from_le_bytes(crate::sign::random::<8>()?), held: 0, taken: None };
                state::write(&dir.letters(), &file)?;
                file
            }
            Err(error) => return Err(error),
        };
        let outbox = letters::Outbox::new(&dir);
        let numbers = outbox.numbers()?;
        // What the hub held when a stop came between keeping that and
        // deleting the letters is deleted now.
        for seq in numbers.iter().filter(|seq| **seq <= letters_file.held) {
            outbox.remove(*seq)?;
        }
        let highest = numbers.last().copied().unwrap_or(0);
        let next = letters_file.held.max(highest) + 1;
        let view = match state::read::<View>(&dir.view()) {
            Ok(view) if view.hub == membership.id && view.me == membership.name => view,
            Ok(_) => View::empty(membership.id.clone(), membership.hub_name.clone(), membership.name.clone()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                View::empty(membership.id.clone(), membership.hub_name.clone(), membership.name.clone())
            }
            Err(error) if error.kind() == io::ErrorKind::InvalidData && state::older_view(&dir.view()) => {
                node.log(format!(
                    "the view of the hub {} kept here was given by an older hub; the hub gives it again",
                    membership.hub_name
                ));
                View::empty(membership.id.clone(), membership.hub_name.clone(), membership.name.clone())
            }
            Err(error) => return Err(error),
        };
        let policy = update_policy::UpdatePolicy::read(dir.path())?;
        let membership_ended = fastctx_platform::disk::exists(dir.ended())?;
        let (status, _) = watch::channel(Status::Connecting { since: Timestamp::now(), last_error: None });
        let receiving = dir.path().display().to_string();
        let inner = Arc::new_cyclic(|this| Inner {
            declarations: declarations::Declarations::default(),
            this: this.clone(),
            dir,
            addresses: Mutex::new(membership.addresses.clone()),
            hub: membership.id.clone(),
            cert: membership.cert,
            kind: membership.kind,
            membership: Mutex::new(membership),
            membership_ended: std::sync::atomic::AtomicBool::new(membership_ended),
            membership_writing: Mutex::new(()),
            key: Arc::new(key),
            node,
            // A link started outside any runtime handles its frames on the
            // lines' thread; a node and an application start it on theirs.
            node_runtime: tokio::runtime::Handle::try_current().unwrap_or_else(|_| crate::threads::lines()),
            counter,
            held_now: AtomicU64::new(letters_file.held),
            letters: Mutex::new(Letters { file: letters_file, next }),
            letters_writing: Mutex::new(()),
            view: Mutex::new(Arc::new(view)),
            publishing_view: Mutex::new(view_changes::Publication::default()),
            view_requested: Notify::new(),
            refreshing: tokio::sync::Mutex::new(Refreshed::default()),
            refreshes: AtomicU64::new(0),
            view_synced: AtomicU64::new(0),
            view_updates: Notify::new(),
            keeping: std::sync::atomic::AtomicBool::new(false),
            kept_at: Mutex::new(None),
            status,
            record_changes: tokio::sync::broadcast::channel(1024).0,
            history_catalogs: history_catalogs::Catalogs::default(),
            connection: Mutex::new(None),
            calls: Mutex::new(HashMap::new()),
            watching: Mutex::new(HashMap::new()),
            lines: Arc::default(),
            answers: answers::Answers::default(),
            asks: questions::Questions::default(),
            next_id: AtomicU64::new(0),
            dissolved: std::sync::atomic::AtomicBool::new(false),
            then: Mutex::new(None),
            outbox_changed: Notify::new(),
            taking: fastctx_platform::doing::Mutex::new(
                fastctx_platform::doing::Rank::RECEIVING,
                "incoming letters",
                receiving,
                (),
            ),
            presences: Mutex::new(HashMap::new()),
            clock: Mutex::default(),
            reconnect: Notify::new(),
            check: Notify::new(),
            renewed: Mutex::new(std::collections::VecDeque::new()),
            tell: Notify::new(),
            checks: watch::channel(0).0,
            rerouted: Notify::new(),
            last_way: Mutex::new(None),
            network: watch::channel(0).0,
            hub_ms: Mutex::new(None),
            line: Mutex::default(),
            line_changes: AtomicU64::new(0),
            line_writing: Mutex::new(()),
            direct: direct::Direct::default(),
            afoots: afoot::Afoots::default(),
            versions: versions::Versions::with_policy(policy),
            task: Mutex::new(None),
        });
        letters::start(&inner);
        inner.line_started();
        // A machine that allows direct connections takes them from the
        // roster it last had, before it reaches the hub, and whether or not
        // it does.
        inner.follow_view();
        // The line is kept on the lines' thread, and so is the noticing of
        // this machine's network changing or waking, which only hastens a
        // reconnect: without it, heartbeats and retries still find the hub.
        let running = inner.clone();
        session::prepare();
        let task = fastctx_platform::task::spawn_on(&crate::threads::lines(), async move {
            let changes = match watch_changes {
                false => None,
                true => match changes::Changes::new(running.node.clone()) {
                    Ok(changes) => Some(changes),
                    Err(error) => {
                        running.node.log(format!("not watching this machine's network and sleep: {error}"));
                        None
                    }
                },
            };
            session::run(running, changes).await;
        });
        *inner.task.lock() = Some(task);
        Ok(Self { inner })
    }

    /// The application's network changed or it came back to the front: a
    /// session that is on is asked at once whether the hub still hears it,
    /// and kept when it does (`checks` counts the answers); otherwise this
    /// machine dials again at once, skipping the retry delay. A stopped or
    /// removed membership is never restarted by this signal.
    pub fn reconnect(&self) {
        self.inner.reconnect.notify_one();
    }

    /// What this machine tells the hub with its heartbeat changed
    /// (`Node::workbench`): it goes at once, not with the next heartbeat.
    pub fn tell(&self) {
        self.inner.tell.notify_one();
    }

    /// How many checks the hub has answered, as it changes. One asked after
    /// `reconnect` and answered means the session on held; one unanswered
    /// ends the session, and `subscribe` says so.
    pub fn checks(&self) -> watch::Receiver<u64> {
        self.inner.checks.subscribe()
    }

    /// Where this membership is kept.
    pub fn dir(&self) -> &std::path::Path {
        self.inner.dir.path()
    }

    /// Whether the hub said, ending this machine's place, that the whole
    /// network was dissolved.
    pub fn dissolved(&self) -> bool {
        self.inner.dissolved.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Connection changes, including removal. The initial value is the
    /// current state; use `changed` to wait for a later one.
    pub fn subscribe(&self) -> watch::Receiver<Status> {
        self.inner.status.subscribe()
    }

    /// Closes the connection and stops connecting.
    pub fn stop(&self) {
        if let Some(task) = self.inner.task.lock().take() {
            task.abort();
        }
        self.inner.direct.stop();
        *self.inner.connection.lock() = None;
        self.inner.status.send_replace(Status::Stopped { reason: "the link was stopped".to_string() });
        self.inner.ways_changed();
    }

    /// This machine's place on the hub. Its addresses are those it logged
    /// in with, or the hub gave since; where the hub is reached now is
    /// `hub_addresses`.
    pub fn membership(&self) -> Membership {
        self.inner.membership()
    }

    /// Whether this place on the hub remains valid, including while offline.
    /// Explicit removal is restored from disk and cleared only on readmission.
    pub fn membership_active(&self) -> bool {
        !self.inner.membership_ended.load(Ordering::Acquire)
    }

    /// The hub this link is to.
    pub fn hub(&self) -> &crate::ids::HubId {
        &self.inner.hub
    }

    /// This machine's name on the hub now.
    pub fn name(&self) -> MachineName {
        self.inner.me()
    }

    /// Where the hub is reached now, in the order to try: what this machine
    /// logged in with, or, once the hub moved, what the hub said since.
    pub fn hub_addresses(&self) -> Vec<SocketAddr> {
        self.inner.hub_addresses()
    }

    pub fn status(&self) -> Status {
        self.inner.status.borrow().clone()
    }

    /// Waits until the link is online, at most `within`: whether it is. A
    /// link stopped is not waited for.
    pub async fn online_within(&self, within: std::time::Duration) -> bool {
        let mut status = self.inner.status.subscribe();
        let deadline = tokio::time::Instant::now() + within;
        loop {
            match &*status.borrow_and_update() {
                Status::Online { .. } => return true,
                Status::Stopped { .. } => return false,
                Status::Connecting { .. } => {}
            }
            if !matches!(tokio::time::timeout_at(deadline, status.changed()).await, Ok(Ok(()))) {
                return matches!(&*status.borrow(), Status::Online { .. });
            }
        }
    }

    /// Whether the essential connection task ended unexpectedly. A removal
    /// or a local stop is a normal end.
    pub fn failed(&self) -> bool {
        let ended = self.inner.task.lock().as_ref().is_some_and(|task| task.is_finished());
        ended && !matches!(self.status(), Status::Stopped { .. })
    }

    /// This machine's view of the directory, as last given by the hub.
    pub fn view(&self) -> Arc<View> {
        self.inner.view()
    }

    /// Whether the view is the one the hub gave on the connection up now:
    /// not while there is none, nor on a new one until its directory came,
    /// the view then being what an earlier one left, which may lack a
    /// machine that came meanwhile. Only such a view decides for good that
    /// a machine is gone from it.
    pub fn view_current(&self) -> bool {
        self.inner
            .connection()
            .is_some_and(|connection| self.inner.view_synced.load(Ordering::Acquire) == connection.generation)
    }

    /// The view as last given, while this machine is a member of the hub:
    /// it stays while the line to the hub is down, and the machines in it
    /// are then not gone, only not heard from (`world-network.md`, 断开不是
    /// 结束). None once the hub removed this machine. What may be done on
    /// them is decided apart, on the view as it stands then.
    pub fn last_view(&self) -> Option<Arc<View>> {
        if matches!(self.status(), Status::Stopped { .. }) {
            return None;
        }
        let view = self.inner.view();
        view.me().is_some().then_some(view)
    }

    /// This machine's direct links with machines on this hub, as they stand.
    pub fn direct_links(&self) -> Vec<fastctx_types::accounts::LinkSeen> {
        self.inner.direct.seen()
    }

    /// Hold a phone's demand across a file's routing checks and transfer.
    pub(crate) fn file_demand(&self, peer: &MachineName) -> Option<Demand> {
        self.inner.demand(peer)
    }

    /// Whether this machine listens for direct connections now, and why not
    /// when it should; `None` when it does not allow them.
    pub fn listening(&self) -> Option<Result<(), String>> {
        self.inner.direct.listening()
    }

    /// The round trip to the hub, as last measured.
    pub fn hub_ms(&self) -> Option<u32> {
        *self.inner.hub_ms.lock()
    }

    /// Tells the hub that what is afoot on this machine is `afoot` now
    /// (`world-network.md`, 近况): the change from what it was told, as soon
    /// as a session to a hub that takes it is on, and all of it to each new
    /// session.
    pub fn tell_afoot(&self, afoot: fastctx_types::town::Afoot) {
        self.inner.tell_afoot(afoot);
    }

    /// What is afoot on each other machine of this hub as the hub last told
    /// it, as this machine may see it.
    pub fn afoot(&self) -> std::collections::BTreeMap<MachineName, Elsewhere> {
        self.inner.afoot_elsewhere()
    }

    /// What is afoot on the other machines the hub told of on the connection
    /// up now, as `afoot`: one it told of only before, and not since (its
    /// assets sealed, or no longer told whole), is left out, as what is
    /// kept of it may not hold. None while no connection is up.
    pub fn afoot_now(&self) -> std::collections::BTreeMap<MachineName, Elsewhere> {
        self.inner.afoot_told_now()
    }

    /// Whether `afoot` is what the session on now first told, or there is
    /// no session; false between a session's start and its first telling.
    pub fn afoot_ready(&self) -> bool {
        self.inner.afoot_ready()
    }

    /// How this machine's calls to `machine` go now: over a direct link, or
    /// through the hub, and then why there is no direct link when it allows
    /// direct connections.
    pub fn path_to(&self, machine: &MachineName) -> fastctx_types::world::Path {
        if let Some(conn) = self.inner.direct.link(machine) {
            return fastctx_types::world::Path::Direct { ms: conn.ms() };
        }
        let allows = self.inner.view().member(machine).is_some_and(|member| !member.direct.is_empty());
        let why = allows
            .then(|| self.inner.direct.seen().into_iter().find(|link| link.peer == *machine).and_then(|link| link.why))
            .flatten();
        fastctx_types::world::Path::Hub { why }
    }

    /// The hub's short name, as the hub last said it.
    pub fn hub_name(&self) -> fastctx_types::HubName {
        self.inner.view().hub_name.clone()
    }

    /// An offline maintenance step follows this read immediately. Do not
    /// use the coalesced disk cache from before a recent grant change.
    #[cfg(target_os = "linux")]
    pub async fn checkpoint_view(&self) -> Result<(), String> {
        self.refresh().await?;
        let inner = self.inner.clone();
        fastctx_platform::task::blocking(move || {
            if inner.connection().is_none_or(|c| inner.view_synced.load(Ordering::Acquire) != c.generation) {
                return Err("the directory connection changed".to_string());
            }
            state::write(&inner.dir.view(), &*inner.view()).map_err(|e| e.to_string())
        })
        .await
    }

    /// Asks the hub for this machine's view again.
    pub async fn refresh(&self) -> Result<(), String> {
        self.inner.refresh().await
    }

    /// Asks the hub for this machine's view again only where the view held is
    /// not of the connection up now (`view_current`): while it is, the hub
    /// tells each change of it as it happens, and asking again tells nothing
    /// new.
    pub async fn refresh_unless_current(&self) -> Result<(), String> {
        if self.view_current() { Ok(()) } else { self.refresh().await }
    }

    /// Proves this machine is on the connection whose TLS exporter is
    /// `binding`.
    pub fn prove(&self, binding: &[u8; 32]) -> crate::sign::Signature {
        self.inner.key.sign(Domain::Session, binding)
    }

    pub fn public(&self) -> PublicKey {
        self.inner.key.public()
    }

    /// Signs `statement` as this machine, in `domain`.
    pub fn sign(&self, domain: Domain, statement: &impl serde::Serialize) -> Signed {
        Signed::new(&self.inner.key, domain, statement)
    }

    /// Signs `bytes` as they are, as this machine, in `domain`.
    pub fn sign_bytes(&self, domain: Domain, bytes: Vec<u8>) -> Signed {
        Signed::of_bytes(&self.inner.key, domain, bytes)
    }

    /// What `signed` says, packed or not (`crate::history::unpack`), if the
    /// member `from` signed it in `domain`. It is unpacked off the runtime's
    /// threads: a long history's segments take seconds to unpack and read.
    pub async fn unseal_packed<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        from: &MachineName,
        domain: Domain,
        signed: &Signed,
    ) -> Result<T, String> {
        let key = self.inner.key_of(from).await.ok_or_else(|| format!("{from} is not a member of the hub"))?;
        let bytes = signed.verified(&key, domain).map_err(|error| format!("what came from {from}: {error}"))?.to_vec();
        fastctx_platform::task::spawn_blocking(move || crate::history::unpack(&bytes))
            .await
            .map_err(|error| format!("unpacking what came from {from}: {error}"))?
            .map_err(|error| format!("what came from {from}: {error}"))
    }

    /// What `signed` says, if the member `from` signed it in `domain`.
    pub async fn unseal<T: serde::de::DeserializeOwned>(
        &self,
        from: &MachineName,
        domain: Domain,
        signed: &Signed,
    ) -> Result<T, String> {
        let key = self.inner.key_of(from).await.ok_or_else(|| format!("{from} is not a member of the hub"))?;
        signed.open(&key, domain).map_err(|error| format!("what came from {from}: {error}"))
    }

    /// Calls `to` for `account`, asking `purpose` of it, and waits for its
    /// answer.
    pub async fn call(
        &self,
        to: &MachineName,
        account: &AccountName,
        purpose: Purpose,
        call: RemoteCall,
    ) -> Result<RemoteResult, CallFailure> {
        // A call's future is tens of kilobytes; on the heap it does not grow
        // every future that makes a call, which a build without
        // optimizations keeps whole on the stack, once for each. Its type is
        // erased too: proving a caller's future `Send` then stops here instead
        // of descending through every layer to the TLS stream, which passes
        // the compiler's recursion limit where a device calls a hub itself.
        let within = call.contract().within;
        let calling: Pin<Box<dyn Future<Output = Result<RemoteResult, CallFailure>> + Send + '_>> = Box::pin(async {
            let call = match Box::pin(self.login_call(to, account, call)).await {
                Ok(call) => call,
                Err(reason) => return Ok(Err(fastctx_types::ipc::Failure::not_run(reason))),
            };
            Box::pin(self.inner.call(to, account, purpose, call, None)).await
        });
        match within {
            Some(within) => {
                fastctx_platform::doing::outside(format!("{to}'s call including preparation"), within, calling)
                    .await
                    .map_err(|late| CallFailure::Unknown { name: to.clone(), reason: late.to_string() })?
            }
            None => calling.await,
        }
    }

    /// Calls `to` with a data connection, whose source end `feed` is given
    /// once the other end is there, while the call waits for its answer.
    pub async fn call_with_stream(
        &self,
        to: &MachineName,
        account: &AccountName,
        purpose: Purpose,
        call: RemoteCall,
        feed: Feed,
    ) -> Result<RemoteResult, CallFailure> {
        // Boxed and erased as in `call`.
        let within = call.contract().within;
        let calling: Pin<Box<dyn Future<Output = Result<RemoteResult, CallFailure>> + Send + '_>> = Box::pin(async {
            let call = match Box::pin(self.login_call(to, account, call)).await {
                Ok(call) => call,
                Err(reason) => return Ok(Err(fastctx_types::ipc::Failure::not_run(reason))),
            };
            Box::pin(self.inner.call(to, account, purpose, call, Some(feed))).await
        });
        match within {
            Some(within) => {
                fastctx_platform::doing::outside(format!("{to}'s call including preparation"), within, calling)
                    .await
                    .map_err(|late| CallFailure::Unknown { name: to.clone(), reason: late.to_string() })?
            }
            None => calling.await,
        }
    }

    /// Sends a letter to `to`, for `account`. It is on this machine's disk
    /// when this returns, and goes to the hub whenever the link is up.
    pub fn send_letter(
        &self,
        to: &MachineName,
        account: &AccountName,
        purpose: Purpose,
        id: LetterId,
        letter: Letter,
    ) -> io::Result<()> {
        self.post_letter(to, account, purpose, id, letter).map(|_| ())
    }

    /// Posts a letter and returns the durable reference used to observe hub custody.
    pub fn post_letter(
        &self,
        to: &MachineName,
        account: &AccountName,
        purpose: Purpose,
        id: LetterId,
        letter: Letter,
    ) -> io::Result<Posted> {
        self.inner.send_letter(to, account, purpose, id, letter)
    }

    /// The most a letter to `to` takes as a control message, with the
    /// longest id and count it could carry: it can be sent when this is at
    /// most `wire::MAX_CONTROL_FRAME`.
    pub fn letter_size(&self, to: &MachineName, account: &AccountName, letter: &Letter) -> usize {
        self.inner.letter_size(to, account, letter)
    }

    pub async fn receive_resident(
        &self,
        offer: Signed,
        appointment: Signed,
        streams: Vec<(String, fastctx_types::assets::Release)>,
    ) -> Result<(), String> {
        if !self.view_current() || !self.view().login_transfer {
            return Err("login handoff requires an updated hub".into());
        }
        let question =
            Question::ReceiveResident { offer: Box::new(offer), appointment: Box::new(appointment), streams };
        match self.inner.ask(question).await? {
            Told::Done => Ok(()),
            _ => Err("unexpected response to a conversation handoff".into()),
        }
    }

    /// A read-only pre-installation check against live account generations,
    /// guest residence and grant policy. No login files go through this call.
    pub async fn check_login(&self, offer: Signed, home: std::path::PathBuf, rooms: Vec<Signed>) -> Result<(), String> {
        if !self.view_current() || !self.view().login_transfer {
            return Err("connect to a hub that supports login transfers first".into());
        }
        match self.inner.ask(Question::CheckLogin { offer: Box::new(offer), home, rooms }).await? {
            Told::Done => Ok(()),
            _ => Err("the hub did not confirm the proposed handoff".into()),
        }
    }

    /// Move only the grants named by the signed export. Read back the
    /// directory even on retry: a previous answer may have been lost.
    pub async fn transfer_login(&self, offer: Signed, home: std::path::PathBuf) -> Result<(), String> {
        if !self.view_current() || !self.view().login_transfer {
            return Err("connect to a hub that supports login transfers first".into());
        }
        match self.inner.ask(Question::TransferLogin { offer: Box::new(offer), home }).await? {
            Told::Done => {
                self.inner.refresh().await?;
                Ok(())
            }
            _ => Err("the hub did not acknowledge the login transfer".into()),
        }
    }

    /// Makes `change` as `account`, which must be logged in here, and takes
    /// the view the change leaves. The change is made once the hub says so;
    /// a change to this machine's own ways to the hub ends the connection
    /// the view would have come by, and the next one takes it.
    pub async fn manage(&self, account: &AccountName, change: Change) -> Result<Told, String> {
        let expected = accounts::Expected::for_edit(&self.view(), account, &change);
        let told = self.inner.ask(Question::Manage { account: account.clone(), change }).await?;
        if let Some(expected) = expected
            && expected.arrived(self).await
        {
            return Ok(told);
        }
        if let Err(error) = self.inner.refresh().await {
            self.inner.node.log(format!("asking the hub for the view after a change: {error}"));
        }
        Ok(told)
    }

    /// Acknowledges a project deletion after this member finished its local work.
    pub async fn project_deleted(&self, town: &fastctx_types::access::TownId) -> Result<(), String> {
        match self.inner.ask(Question::ProjectDeleted { town: town.clone() }).await? {
            Told::Done => Ok(()),
            _ => Err("the hub did not acknowledge the project deletion".into()),
        }
    }

    /// The account of this member's logins the conversation of `resident`
    /// on `machine` works for, as the hub last told what is afoot there.
    pub fn account_of(
        &self,
        machine: &MachineName,
        resident: &fastctx_types::ResidentId,
    ) -> Result<AccountName, String> {
        self.account_of_among(machine, resident, None)
    }

    /// As `account_of`, of the accounts `among` alone where given: chosen
    /// among them, not chosen first and found not among them.
    pub fn account_of_among(
        &self,
        machine: &MachineName,
        resident: &fastctx_types::ResidentId,
        among: Option<&[AccountName]>,
    ) -> Result<AccountName, String> {
        use fastctx_types::access::Acting;
        let view = self.view();
        let mut mine = view.me().map(|me| me.logins.clone()).unwrap_or_default();
        if let Some(among) = among {
            mine.retain(|account| among.contains(account));
        }
        let afoot = self.afoot();
        let told = afoot
            .iter()
            .find(|(name, _)| view.directory.same(name, machine))
            .and_then(|(_, told)| told.seen.residents.get(resident))
            .ok_or_else(|| format!("{resident} on {machine} is not one this member is told of"))?;
        let theirs: Vec<AccountName> = match &told.about.acting {
            // One opened on its machine works for every login there.
            Acting::Here => {
                view.member(machine).map(|member| member.logins.iter().cloned().collect()).unwrap_or_default()
            }
            Acting::Accounts { accounts } => accounts
                .iter()
                .filter(|account| account.hub == self.membership().id)
                .map(|account| account.account.clone())
                .collect(),
        };
        theirs
            .into_iter()
            .find(|account| mine.contains(account))
            .or_else(|| mine.into_iter().find(|account| view.holds(account, machine)))
            .ok_or_else(|| format!("this member is logged in to no account that owns {resident}"))
    }

    /// Asks the hub to delete the conversation at `conversation`, which
    /// works for `account`, from every member keeping something of it
    /// (`Question::Forget`). `Ok(false)`: it could not be asked now, not
    /// being connected, or the connection ended before the hub answered,
    /// which leaves whether it took it unknown; asking again is safe, as the
    /// hub takes one deletion of a conversation for an account once.
    pub async fn forget(&self, account: &AccountName, conversation: &fastctx_types::Address) -> Result<bool, String> {
        let Some(connection) = self.inner.connection() else { return Ok(false) };
        if !self.view().forgets {
            return Err("the hub runs an earlier Fastctx, which does not delete conversations; update it first".into());
        }
        let question = Question::Forget { account: account.clone(), conversation: conversation.clone() };
        match self.inner.ask_on(connection, question).await? {
            Some(Told::Done) => Ok(true),
            Some(other) => Err(format!("the hub answered something other than taking the deletion: {other:?}")),
            None => Ok(false),
        }
    }
}

impl Inner {
    /// Whether the session on may be dialled anew for stalling now: three
    /// times an hour at most; past that it is left to its own endings.
    pub(super) fn may_renew(&self) -> bool {
        let mut renewed = self.renewed.lock();
        let hour = std::time::Duration::from_secs(60 * 60);
        while renewed.front().is_some_and(|at| at.elapsed() >= hour) {
            renewed.pop_front();
        }
        if renewed.len() >= 3 {
            return false;
        }
        renewed.push_back(std::time::Instant::now());
        true
    }

    fn view(&self) -> Arc<View> {
        self.view.lock().clone()
    }

    /// This machine's place on the hub, as kept now.
    pub(crate) fn membership(&self) -> Membership {
        self.membership.lock().clone()
    }

    /// Runs `work` on the node's runtime: what the hub's frames mean, and
    /// whatever calls into the node, is never done on the lines' thread.
    pub(crate) fn on_node<F>(&self, work: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        fastctx_platform::task::spawn_on(&self.node_runtime, work)
    }

    /// Runs `work`, which writes to disk or otherwise blocks, on a thread
    /// meant to block (`fastctx_platform::roles`).
    pub(crate) fn blocking<F, R>(&self, work: F) -> tokio::task::JoinHandle<R>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        fastctx_platform::task::spawn_blocking_on(&self.node_runtime, work)
    }

    /// Tells the node what `tell` says, on the node's runtime.
    pub(crate) fn tell_node(&self, tell: impl FnOnce(&dyn Node) + Send + 'static) {
        let node = self.node.clone();
        fastctx_platform::task::spawn_on(&self.node_runtime, async move { tell(&*node) });
    }

    /// This machine's name on the hub now.
    pub(crate) fn me(&self) -> MachineName {
        self.membership.lock().name.clone()
    }

    /// Changes the membership as `change` does, and keeps it in the
    /// membership file on a thread meant to block. The change holds while
    /// the node runs even when keeping it fails; after a restart the hub
    /// says it again.
    pub(crate) fn change_membership(&self, change: impl FnOnce(&mut Membership)) {
        change(&mut self.membership.lock());
        let Some(inner) = self.this.upgrade() else { return };
        self.blocking(move || {
            let _writing = inner.membership_writing.lock();
            // The membership as it is now: a change made meanwhile is kept
            // by this write or a later one, never undone by an earlier one.
            let membership = inner.membership.lock().clone();
            if let Err(error) = state::write(&inner.dir.membership(), &membership) {
                inner.node.log(format!("keeping the membership: {error}"));
            }
        });
    }

    /// Takes `name` as this machine's name on the hub, which renamed it
    /// (`world-network.md`, 机器的名字): what it is called there is the hub's
    /// to say, and the hub says it of this machine's key. Kept in the
    /// membership file, and told to the node: on the node's runtime, before
    /// what follows the view that says so.
    pub(crate) fn follow_name(&self, name: MachineName) {
        let before = self.me();
        if before == name {
            return;
        }
        self.change_membership(|kept| kept.name = name.clone());
        self.node.log(format!("the hub calls this machine {name} now, no longer {before}"));
        self.node.renamed(&before, &name);
        // Every direct link was made under the name it had: each other end
        // would refuse what this machine says now.
        self.close_direct(&format!("this machine is named {name} now, no longer {before}"));
    }

    fn connection(&self) -> Option<Connection> {
        self.connection.lock().clone()
    }

    /// How this machine's lines go, for the hub.
    fn paths(&self) -> crate::directory::Paths {
        crate::directory::Paths { hub_ms: *self.hub_ms.lock(), links: self.direct.seen() }
    }

    /// The ways to the hub, in order: this machine's own line, then through
    /// each machine that forwards for it, in the hub's order. Before its
    /// first view, a machine that joined through relays reaches the hub
    /// through those its code named.
    fn upstreams(&self) -> Vec<Upstream> {
        let view = self.view();
        let forwarders = view.forwarders.iter().filter(|forwarder| !view.is_me(&forwarder.name)).cloned();
        let mut ways: Vec<Upstream> =
            std::iter::once(Upstream::Hub(self.hub_addresses())).chain(forwarders.map(Upstream::Through)).collect();
        if view.me().is_none() {
            ways.extend(self.membership().relays.into_iter().map(|relay| {
                Upstream::Through(crate::dial::Forwarder { name: crate::dial::relay_name(), at: vec![relay] })
            }));
        }
        ways
    }

    /// Where a data connection through the hub goes: the way the control
    /// connection is on, then every other.
    fn data_endpoint(&self) -> Endpoint {
        let mut upstreams = Vec::new();
        if let Some(connection) = self.connection() {
            upstreams.push(connection.upstream);
        }
        for upstream in self.upstreams() {
            if !upstreams.contains(&upstream) {
                upstreams.push(upstream);
            }
        }
        Endpoint::Hub { upstreams, hub: self.hub.clone(), cert: self.cert }
    }

    /// Hands `event` to the call `id` made on `on`.
    fn call_event(&self, on: &CallOn, id: u64, event: CallEvent) {
        if let Some(waiter) = self.calls.lock().get(&id).filter(|waiter| waiter.on == *on) {
            let _ = waiter.events.send(event);
        }
    }

    /// Tells every call made on `on` that it ended, and why.
    fn fail_calls_on(&self, on: &CallOn, reason: &str) {
        for waiter in self.calls.lock().values().filter(|waiter| waiter.on == *on) {
            let _ = waiter.events.send(CallEvent::Disconnected(reason.to_string()));
        }
    }

    /// Ends the connection when the way it is on is no longer one to
    /// connect by, or one this machine never tried comes before it.
    fn reroute_if_changed(&self) {
        let Some(connection) = self.connection() else { return };
        let upstreams = self.upstreams();
        let Some(position) = upstreams.iter().position(|upstream| *upstream == connection.upstream) else {
            self.rerouted.notify_waiters();
            return;
        };
        if upstreams[..position].iter().any(|upstream| !connection.tried.contains(upstream)) {
            self.rerouted.notify_waiters();
        }
    }

    /// The current connection; while the link's first attempt to connect is
    /// still under way, as just after the node started, the outcome of that
    /// attempt.
    async fn connected(&self) -> Option<Connection> {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
        let _wait = fastctx_platform::doing::waiting_outside(
            "the first connection to the hub",
            std::time::Duration::from_secs(60),
        );
        let mut status = self.status.subscribe();
        loop {
            if let Some(connection) = self.connection() {
                return Some(connection);
            }
            if !matches!(*status.borrow_and_update(), Status::Connecting { last_error: None, .. }) {
                return self.connection();
            }
            if !matches!(tokio::time::timeout_at(deadline, status.changed()).await, Ok(Ok(()))) {
                return None;
            }
        }
    }

    fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Why a call found no connection, for whoever made the call, agents
    /// included: the dialing error names the hub's addresses, which stay in
    /// the node's log and the link's status for the people who look there.
    fn not_connected(&self) -> String {
        match &*self.status.borrow() {
            Status::Connecting { .. } => "it is reconnecting".to_string(),
            Status::Online { .. } => "the connection just ended".to_string(),
            Status::Stopped { reason } => reason.clone(),
        }
    }

    /// The key of the member `name`, asking the hub again when it is not
    /// in the view yet.
    async fn key_of(&self, name: &MachineName) -> Option<PublicKey> {
        if let Some(member) = self.view().member(name) {
            return Some(member.key);
        }
        if self.refresh().await.is_err() {
            return None;
        }
        self.view().member(name).map(|member| member.key)
    }

    /// A call to `name`, which is no member, refused.
    fn not_member(&self, name: &MachineName) -> CallFailure {
        CallFailure::NotMember { name: name.clone() }
    }

    /// Asks the hub for the view again. Of the many that may ask at once, as
    /// calls from a machine the view does not know yet do, those that waited
    /// for one begun after they asked take what it found, so that a hub slow
    /// to answer is waited for once, not once each.
    async fn refresh(&self) -> Result<(), String> {
        let asked = self.refreshes.load(Ordering::SeqCst);
        let mut one = self.refreshing.lock().await;
        let generation = self.connection.lock().as_ref().map(|connection| connection.generation);
        if let Some((began, found)) = &one.last
            && one.generation == generation
            && *began > asked
        {
            return found.clone();
        }
        let began = self.refreshes.fetch_add(1, Ordering::SeqCst) + 1;
        let found = self.refresh_now().await;
        one.generation = generation;
        one.last = Some((began, found.as_ref().map(|_| ()).map_err(Clone::clone)));
        // A requested snapshot can win the race with its pushed delta.
        // Notify at publication, not just in callers waiting for a push.
        drop(one);
        self.announce_view(found?);
        Ok(())
    }

    async fn refresh_now(&self) -> Result<view_changes::Notice, String> {
        let (generation, answer) = self.read_on_hub(Question::Directory).await?;
        let Told::Directory { mut view } = answer else {
            return Err("the hub answered something else".to_string());
        };
        // Its times by this machine's clock.
        self.localize(&mut view);
        self.adopt(generation, *view)
    }

    /// Checks that `envelope` is for this machine and that the view lets
    /// its sender say it, for the account it names, asking the hub for the
    /// view again once when it does not: a grant the hub just made may not
    /// be in the view yet.
    async fn admit(&self, envelope: &Envelope) -> Result<Caller, String> {
        match self.admits_now(envelope) {
            Ok(caller) => Ok(caller),
            Err(_) => {
                if let Err(error) = self.refresh().await {
                    self.node.log(format!("asking the hub for the view: {error}"));
                }
                self.admits_now(envelope)
            }
        }
    }

    /// Who said `envelope`, by the view as it is now: why not, when it does
    /// not let them, which a grant made just now may not be in yet.
    pub(super) fn admits_now(&self, envelope: &Envelope) -> Result<Caller, String> {
        if self
            .connection
            .lock()
            .as_ref()
            .is_some_and(|active| self.view_synced.load(Ordering::Acquire) != active.generation)
        {
            return Err("waiting for this connection's directory".into());
        }
        if envelope.hub != self.hub {
            return Err(format!("it is for {} on {}", envelope.to, envelope.hub));
        }
        let (account, purpose) = envelope.standing()?;
        let view = self.view();
        if !view.is_me(&envelope.to) {
            return Err(format!("it is for {} on {}", envelope.to, envelope.hub));
        }
        // A name this machine or the sender had before the hub renamed it
        // names it all the same, as in a letter kept since; the sender is
        // known by its name now.
        match (envelope.kind, purpose) {
            (Kind::Letter, Purpose::Echo) => view.admits_echo(&envelope.from, account, &view.me),
            _ => view.admits(&envelope.from, account, &view.me, purpose),
        }?;
        let member = view.member(&envelope.from).ok_or("the admitted sender has no directory identity")?;
        let machine = member.name.clone();
        let mut names = member.was.clone();
        names.push(machine.clone());
        names.push(envelope.from.clone());
        names.sort();
        names.dedup();
        Ok(Caller {
            machine,
            account: account.clone(),
            key: member.key,
            names,
            sent_as: envelope.from.clone(),
            received: None,
        })
    }

    async fn ask(&self, question: Question) -> Result<Told, String> {
        let within = within(&question);
        if self.names(&question) {
            // Its time is each asking's, not all of them together.
            let connection = fastctx_platform::doing::outside("the hub's first connection", within, self.connected())
                .await
                .map_err(|late| late.to_string())?
                .ok_or_else(|| format!("not connected to the hub: {}", self.not_connected()))?;
            return self.ask_on(connection, question).await?.ok_or_else(|| UNANSWERED.to_string());
        }
        self.read_on_hub(question).await.map(|(_, answer)| answer)
    }

    /// Include the connection which supplied a snapshot. Directory revision
    /// numbers are meaningful only within that connection.
    async fn read_on_hub(&self, question: Question) -> Result<(u64, Told), String> {
        fastctx_platform::doing::outside("the hub's answer, including its first connection", within(&question), async {
            let connection =
                self.connected().await.ok_or_else(|| format!("not connected to the hub: {}", self.not_connected()))?;
            let generation = connection.generation;
            let answer = self.asked_on(connection, question, None).await?.ok_or_else(|| UNANSWERED.to_string())?;
            Ok((generation, answer))
        })
        .await
        .map_err(|late| late.to_string())?
    }

    /// Whether `question` goes to the hub under a name: it asks for work,
    /// and the hub takes names.
    fn names(&self, question: &Question) -> bool {
        self.view().named_asks && submits(question)
    }

    /// Asks the hub on `connection`. A question that asks it for work goes
    /// under a name where the hub takes one, the name of the work this is
    /// part of or one of its own, and is asked again under it while the hub
    /// only says it accepted the work, for an hour at most. None means that
    /// the connection ended, distinct from a hub refusal.
    async fn ask_on(&self, connection: Connection, question: Question) -> Result<Option<Told>, String> {
        if !connection.codex_budgets
            && matches!(&question, Question::Manage{
            change:Change::Assist{agent,assisting:true,share:Some(_),..},..
        } if agent.as_str()=="codex")
        {
            return Err("update the hub before setting a Codex weekly share".into());
        }
        if !self.names(&question) {
            return self.asked_on(connection, question, None).await;
        }
        let named = match crate::submission::current() {
            Some(named) => named,
            None => crate::submission::fresh().map_err(|error| format!("naming the question: {error}"))?,
        };
        let began = tokio::time::Instant::now();
        loop {
            match self.asked_on(connection.clone(), question.clone(), Some(named.clone())).await? {
                Some(Told::Accepted) if began.elapsed() < ASKS_FOR => tokio::time::sleep(ASKS_AGAIN).await,
                Some(Told::Accepted) => {
                    return Err("the hub accepted this an hour ago and has not said what came of it; \
                                whether it takes effect is not known"
                        .into());
                }
                told => return Ok(told),
            }
        }
    }

    /// One asking. A hub that does not answer in time is said to (`within`):
    /// a caller may hold a lock over many conversations while it asks.
    async fn asked_on(
        &self,
        connection: Connection,
        question: Question,
        submission: Option<fastctx_types::submission::Submission>,
    ) -> Result<Option<Told>, String> {
        let within = within(&question);
        asked::note(&question);
        let operation = question_kind(&question);
        let id = self.next_id();
        let frames = crate::question_parts::frames(id, question, submission, self.view().ledger_parts)?;
        let multipart = frames.len() > 1;
        let (answer, answered) = oneshot::channel();
        self.asks.insert(id, connection.generation, answer, None, within > std::time::Duration::from_secs(60));
        struct Waiting<'a>(&'a Inner, u64, Option<outgoing::Outgoing>);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                self.0.asks.remove(self.1);
                if let Some(up) = &self.2 {
                    let _ = up.send(crate::wire::Up::CancelQuestion { id: self.1 });
                }
            }
        }
        let _waiting = Waiting(self, id, multipart.then(|| connection.up.clone()));
        for frame in frames {
            if connection.up.send(frame).is_err() {
                return Ok(None);
            }
        }
        // The answer, or the end of the connection, which drops the sender.
        match fastctx_platform::doing::outside("the hub's answer", within, answered).await {
            Ok(Ok(answer)) => {
                if answer.is_err() {
                    fastctx_platform::readings::counter_of("net.question_failed", operation).add(1);
                }
                answer.map(Some)
            }
            Ok(Err(_)) => Ok(None),
            Err(late) => {
                fastctx_platform::readings::counter_of("net.question_timeout", operation).add(1);
                Err(late.to_string())
            }
        }
    }

    fn letters(&self) -> MutexGuard<'_, Letters> {
        self.letters.lock()
    }
}

/// How long the hub may take to answer `question`: a package it may fetch
/// from elsewhere and a move of the hub take minutes; everything else it
/// answers from what it holds.
pub(crate) fn within(question: &Question) -> std::time::Duration {
    std::time::Duration::from_secs(match question {
        Question::Package { .. } | Question::PrepareUpdate { .. } => 45 * 60,
        Question::HubMove { .. } => 10 * 60,
        _ => 60,
    })
}

/// Whether `question` asks the hub for work, which it may answer as accepted:
/// such a question goes under a name.
fn submits(question: &Question) -> bool {
    use fastctx_types::{account_records, owned_records};
    // A record that keeps its versions: deleting it erases them all.
    let versioned = |request: &account_records::Request| {
        matches!(request, account_records::Request::Delete { kind, .. }
            if matches!(kind.as_str(), fastctx_types::plan::KIND | fastctx_types::history::RECORD_KIND))
    };
    match question {
        Question::Manage {
            change:
                crate::wire::Change::DeleteAccount { .. }
                | crate::wire::Change::DeleteProject { .. }
                | crate::wire::Change::RenameGroup { .. }
                | crate::wire::Change::SetRole { .. }
                | crate::wire::Change::Direct { .. }
                // Compared with the version read, written once under its name
                // (H10): asked again after a lost answer, it is not refused.
                | crate::wire::Change::Collab { .. },
            ..
        } | Question::Forget { .. }
        | Question::NetworkUpdates {
            request:
                fastctx_types::update::ViewCall::Schedule { .. }
                | fastctx_types::update::ViewCall::Repair { .. }
                | fastctx_types::update::ViewCall::CancelRepair { .. },
            ..
        } => true,
        Question::OwnedRecords { request: owned_records::Request::Delete { .. }, .. } => true,
        Question::OwnedRecords { request: owned_records::Request::Record { request, .. }, .. }
        | Question::AccountRecords { request, .. } => versioned(request),
        _ => false,
    }
}

/// How soon a question the hub accepted the work of is asked again, and for
/// how long: as a call between machines is.
/// What an asking says when its connection ended before the hub answered:
/// whether the hub did what was asked is not known from here.
pub const UNANSWERED: &str = "the connection to the hub ended before it answered";

const ASKS_AGAIN: std::time::Duration = std::time::Duration::from_secs(1);
const ASKS_FOR: std::time::Duration = std::time::Duration::from_secs(60 * 60);
