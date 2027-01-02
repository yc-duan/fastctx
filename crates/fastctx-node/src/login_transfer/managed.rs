//! Endpoint control for an owner working from a third computer. Each
//! handoff has a durable, locally signed intent. It can survive a client
//! disconnect or a service restart. Only the source serves packet bytes.
mod control;
mod drain;
mod driver;
mod offline;
mod progress;
mod pull;
mod storage_roles;
use super::*;
use fastctx_net::{
    link::Link,
    login_transfer::direct::{Channel, Port},
};
use fastctx_platform::task::blocking;
use fastctx_types::{
    AccountName,
    access::HubId,
    login_migration::{Command, Progress, Selection as Choice, Stage},
};
use progress::Run;
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

pub(crate) use control::control;
pub(crate) use driver::{online, restart};
pub use offline::before_node;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Bound {
    login: Choice,
    hub: HubId,
    owner: AccountName,
    opened: jiff::Timestamp,
    source: Endpoint,
    target: Endpoint,
    version: String,
}

impl Bound {
    fn new(view: &View, mut login: Choice) -> Result<Self> {
        ensure!(
            view.login_transfer
                && view.shared_records
                && view.asset_sync >= fastctx_types::assets::DIRECT
                && view.assets_sealed.is_none(),
            "an online, updated and unsealed hub is required"
        );
        ensure!(
            valid_operation(&login.operation)
                && matches!(login.agent.as_str(), "claude" | "codex")
                && login.home.is_absolute()
                && login.home.as_os_str().len() <= 4096,
            "invalid migration request"
        );
        ensure!(view.me == login.source || view.me == login.destination, "wrong migration endpoint");
        let source = view.member(&login.source).context("source registration is missing")?;
        let target = view.member(&login.destination).context("destination registration is missing")?;
        ensure!(source.name == login.source && target.name == login.destination, "use the current registered names");
        let owner = source.home.clone().context("the source has no private owner")?;
        let opened = view.account(&owner).context("missing login owner")?.opened;
        let address = login
            .address
            .or_else(|| source.direct.first().copied())
            .context("the source needs a registered direct address; no relay will be used")?;
        ensure!(
            source.direct.contains(&address)
                && address.port() != 0
                && !address.ip().is_unspecified()
                && !address.ip().is_multicast(),
            "choose a registered direct address of the source"
        );
        login.address = Some(address);
        let spec = Self {
            login,
            hub: view.hub.clone(),
            owner,
            opened,
            source: Endpoint::from(source),
            target: Endpoint::from(target),
            version: env!("CARGO_PKG_VERSION").into(),
        };
        spec.check(view)?;
        Ok(spec)
    }

    fn check(&self, view: &View) -> Result<()> {
        let ticket = Ticket {
            operation: self.login.operation.clone(),
            version: self.version.clone(),
            hub: self.hub.clone(),
            owner: self.owner.clone(),
            opened: self.opened,
            source: self.source.clone(),
            target: self.target.clone(),
            agent: self.login.agent.clone(),
            homes: BTreeSet::from([Some(self.login.home.clone())]),
            grants: BTreeSet::new(),
            manifest: Digest([0; 32]),
        };
        ticket.check(&view.hub, &view.directory).map_err(anyhow::Error::msg)?;
        ensure!(
            view.login_transfer
                && view.shared_records
                && view.assets_sealed.is_none()
                && view.asset_sync >= fastctx_types::assets::DIRECT
                && self.version == env!("CARGO_PKG_VERSION")
                && view.member(&self.source.name).is_some_and(|m| m.direct.contains(&self.address())),
            "the transfer version or direct endpoint changed"
        );
        Ok(())
    }

    pub(super) fn check_ticket(&self, ticket: &Ticket) -> Result<()> {
        ensure!(
            self.login.operation == ticket.operation
                && self.source == ticket.source
                && self.target == ticket.target
                && self.hub == ticket.hub
                && self.owner == ticket.owner
                && self.opened == ticket.opened
                && self.login.agent == ticket.agent
                && ticket.homes.contains(&Some(self.login.home.clone()))
                && self.version == ticket.version,
            "the signed packet is not for the requested login"
        );
        Ok(())
    }
    fn registration(&self) -> Result<Digest> {
        Ok(Digest(sha256(&serde_json::to_vec(self)?)))
    }
    fn address(&self) -> SocketAddr {
        self.login.address.expect("bound by both endpoints")
    }
    fn operation(&self) -> &str {
        &self.login.operation
    }
    fn is_source(&self, local: &Local) -> Result<bool> {
        let key = local.key()?.public();
        ensure!(key == self.source.key || key == self.target.key, "the local computer is not a transfer endpoint");
        Ok(key == self.source.key)
    }
    fn connect(&self, local: &Local) -> Result<Channel> {
        ensure!(!self.is_source(local)?, "only the receiver dials the source");
        Ok(Channel::connect(self.address(), &local.key()?, &self.source.key, &self.registration()?)?)
    }
    pub(super) fn packet(&self, local: &Local) -> PathBuf {
        local.places.root.join("login-packets").join(self.operation())
    }
    fn selection(&self) -> Selection {
        Selection { agent: self.login.agent.clone(), home: self.login.home.clone(), to: self.target.name.clone() }
    }
}

/// Bind the online selection to the same physical directory after
/// maintenance. An unregistered legacy home only acquires an id on import.
fn identity(p: &Profile) -> Result<String> {
    let observed = sign_in::inspect(&p.agent, &p.real, native::global(p)?.is_some())?;
    let data = serde_json::to_vec(&(
        &p.agent,
        &p.dir,
        &p.real,
        files::file_id(&p.real)?,
        p.default,
        p.registered.then_some(&p.id),
        (observed.method, observed.email, observed.organization),
        &p.previous,
    ))?;
    Ok(Digest(sha256(&data)).to_string())
}

fn base(world: &WorldDir) -> PathBuf {
    world.path().join("login-maintenance")
}

fn active(world: &WorldDir) -> PathBuf {
    base(world).join("active.json")
}

fn prepare(local: &Local) -> Result<()> {
    files::directory(&base(&local.world))?;
    files::directory(&local.places.root.join("login-packets"))?;
    Ok(())
}

/// Local maintenance intent is not a remote command. The file cannot
/// name an executable, destination directory or an arbitrary TCP service.
fn current(local: &Local) -> Result<Option<Bound>> {
    let Some(signed) = files::optional::<Signed>(&active(&local.world))? else { return Ok(None) };
    let spec: Bound = signed.open(&local.key()?.public(), Domain::LoginIntent)?;
    ensure!(valid_operation(spec.operation()) && spec.login.address.is_some(), "invalid pending transfer");
    spec.is_source(local)?;
    Ok(Some(spec))
}
