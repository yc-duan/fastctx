//! Offline, single-login maintenance. The packet remains private to its
//! operator. A signed ticket fences the source until the named target has
//! either declined it durably or confirmed the entire handoff.
mod activation;
mod addresses;
pub(crate) use addresses::{Arrival, mark_hosts, previous};
mod inherited;
pub(crate) use inherited::{inherit, keep_readers, pin_parent};
mod arrival;
mod assignments;
mod capacity;
pub(crate) use capacity::Headroom;
mod courier;
mod documents;
mod files;
mod guests;
pub(crate) mod managed;
mod native;
mod originals;
mod outgoing;
mod quiescent;
mod retained;
mod retire;
mod rooms;
mod scope;
mod sign_in;
mod state;

use crate::{conversation_store::transfer as records, logins::transfer as profiles};
use anyhow::{Context as _, Result, bail, ensure};
use fastctx_install::apply::{self, Places};
use fastctx_net::{
    directory::View,
    login_transfer::{Endpoint, Ticket, valid_operation},
    sign::{Digest, Domain, SecretKey, Signed, sha256},
};
use fastctx_platform::FileLock;
use fastctx_platform::disk as fs;
use fastctx_types::{AgentName, MachineName, ResidentId, layout::WorldDir};
use profiles::Profile;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) use activation::{activate, fence};
pub use arrival::{decline, import, resume};
pub(crate) use guests::restore;
pub use managed::before_node;
pub use outgoing::{export, plan};
pub use retire::finish;
pub use state::status;

const FORMAT: u32 = 1;
const PENDING: &str = "login-transfer.pending";
const TRANSFERS: &str = "login-transfers";

/// An exact spelling of one of the login directories listed by the node.
pub struct Selection {
    pub agent: AgentName,
    pub home: PathBuf,
    pub to: MachineName,
}

/// Check that no process has the selected native home open. The process
/// inspector is shared with same-machine moves in the Linux CLI.
pub type Idle<'a> = &'a dyn Fn(&Path, &str, bool) -> Result<()>;

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: u32,
    profile: Profile,
    source_root: PathBuf,
    signed_in: fastctx_types::logins::Identity,
    assisted: Option<PathBuf>,
    global: Option<PathBuf>,
    rooms: Vec<Room>,
    projects: documents::Projects,
    held: Vec<originals::Claim>,
    #[serde(default)]
    retained: BTreeSet<ResidentId>,
    risk: Vec<crate::risk::transfer::Item>,
    // Each tree is hashed independently, so publication can resume after
    // the first rename without ever having to read a live host database.
    trees: BTreeMap<String, files::Tree>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Room {
    id: ResidentId,
    session: Option<String>,
    isolation: bool,
    archived: bool,
    records: String,
    original: Option<files::Tree>,
    streams: Vec<crate::assets::transfer::Stream>,
    appointment: Signed,
    guest: bool,
    history: Option<files::Tree>,
    // Every native Claude session known under this resident, not just
    // the session it most recently used.
    exchanges: BTreeMap<String, PathBuf>,
}

struct Local {
    places: Places,
    world: WorldDir,
}

impl Local {
    fn here() -> Result<Self> {
        let places = Places::here()?;
        let world = WorldDir::under(&places.root);
        crate::world_format::check(&world)?;
        files::owned(world.path())?;
        files::owned(&places.root)?;
        ensure!(
            places.root.is_absolute() && fs::canonicalize(&places.root)? == places.root,
            "use the physical Fastctx root, not a symlink"
        );
        ensure!(
            fs::is_file(world.machine_file()) && fs::is_file(world.device_key()),
            "join the network before moving a login"
        );
        Ok(Self { places, world })
    }

    /// One network only. An account or grant from another network must
    /// never be spliced into this handoff.
    fn view(&self) -> Result<View> {
        let mut views = vec![];
        for item in fs::read_dir(self.world.net())? {
            let item = item?;
            let path = item.path();
            if !item.file_type()?.is_dir()
                || !fs::exists(path.join("membership.json"))?
                || fs::exists(path.join("ended.json"))?
            {
                continue;
            }
            let view: View = files::read(&path.join("view.json"))?;
            ensure!(item.file_name() == view.hub.as_str(), "directory belongs to another network");
            let membership: fastctx_net::link::Membership = files::read(&path.join("membership.json"))?;
            ensure!(view.me == membership.name && membership.id == view.hub, "the machine registration changed");
            views.push(view);
        }
        ensure!(views.len() == 1, "login transfers require a single joined network");
        let view = views.remove(0);
        let machine: crate::machine::MachineFile = files::read(&self.world.machine_file())?;
        let local_key = self.key()?.public();
        ensure!(
            view.me == machine.name && view.me().is_some_and(|m| m.key == local_key),
            "the device does not match its registered identity"
        );
        ensure!(
            view.login_transfer && view.shared_records && view.asset_sync >= fastctx_types::assets::DIRECT,
            "connect both machines to an updated hub with login transfer support"
        );
        ensure!(view.assets_sealed.is_none(), "the network is recovering its assets; try again later");
        Ok(view)
    }

    fn key(&self) -> Result<SecretKey> {
        Ok(SecretKey::load(&self.world.device_key())?)
    }

    fn stopped(&self) -> Result<Stopped> {
        let take = |p: &Path, why: &'static str| FileLock::try_acquire(p)?.context(why);
        let node = take(&self.world.node_lock(), "stop the node before offline maintenance")?;
        let guard = take(&self.places.root.join("apply.lock"), "an integration is changing")?;
        ensure!(apply::moved::unfinished(&self.places.root)?.is_empty(), "finish earlier integration changes first");
        ensure!(
            !crate::login_moves::records(self.world.path())?.iter().any(|(_, r)| crate::login_moves::pending(r)),
            "finish the earlier disk move first"
        );
        Ok(Stopped { node, _apply: guard })
    }

    fn home(&self, ticket: &Ticket) -> PathBuf {
        self.places.root.join("local-homes").join(ticket.leaf())
    }
    fn operation(&self, id: &str) -> Result<PathBuf> {
        ensure!(valid_operation(id), "invalid operation identifier");
        Ok(self.world.path().join(TRANSFERS).join(id))
    }
    fn pending(&self) -> PathBuf {
        self.world.path().join(PENDING)
    }
    fn verify(&self, offer: &Signed, incoming: bool) -> Result<Ticket> {
        let view = self.view()?;
        let ticket = Ticket::verified(offer, &view.hub, &view.directory).map_err(anyhow::Error::msg)?;
        let here = if incoming { &ticket.target } else { &ticket.source };
        ensure!(here.name == view.me, "this transfer belongs to another computer");
        ensure!(ticket.version == env!("CARGO_PKG_VERSION"), "run the same Fastctx version at both ends");
        Ok(ticket)
    }
}

struct Stopped {
    node: FileLock,
    _apply: FileLock,
}

fn ledger(world: &WorldDir, agent: &AgentName, home: &Path) -> PathBuf {
    world.path().join("usage").join(format!("{}-{}", agent, crate::homes::key(home)))
}

fn manifest(root: &Path, ticket: &Ticket) -> Result<Manifest> {
    let bytes = fastctx_platform::durable_file::read_bounded(&root.join("manifest.json"), 64 << 20)?;
    ensure!(Digest(sha256(&bytes)) == ticket.manifest, "the login manifest does not match its signed ticket");
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    ensure!(
        manifest.format == FORMAT
            && manifest.profile.agent == ticket.agent
            && ticket.homes.contains(&Some(manifest.profile.dir.clone())),
        "the manifest is for another login"
    );
    Ok(manifest)
}
