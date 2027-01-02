//! This computer among others: its key, its logins on hubs, and its link
//! to each (`world-network.md`).
//!
//! A computer logged in to no hub is a World of one: it has no link, and
//! everything else works the same. Logging in makes its key if it has none,
//! records the membership under `world/net/<hub id>/` and starts the link;
//! logging out of its last account on a hub ends that membership.

use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Weak};

use fastctx_net::directory::Kind;
use fastctx_net::ids::{CertPin, HubId};
use fastctx_net::link::{BoxFuture, Caller, Link, Membership, NetDir, Status};
use fastctx_net::login::{Device, Joined};
use fastctx_net::message::LetterId;
use fastctx_net::sign::SecretKey;
use fastctx_net::wire::Change;
use fastctx_types::access::{Acting, HubAccount, Purpose};
use fastctx_types::accounts::{AccountChange, AccountsReply};
use fastctx_types::ipc::Failure;
use fastctx_types::layout::WorldDir;
use fastctx_types::remote::{Letter, RemoteCall, RemoteReply, RemoteResult};
use fastctx_types::residents::{Delivery, Notice};
use fastctx_types::session::Speaker;
use fastctx_types::world::MachineFacts;
use fastctx_types::{AccountName, Address, HubName, MachineName, Reply};
use jiff::Timestamp;

use crate::Node;
use crate::speech::Owed;

/// Where the memberships of this computer are kept, one directory per hub.
fn hubs(world: &WorldDir) -> std::path::PathBuf {
    world.net()
}

/// The file in a hub's directory that says this computer is leaving it,
/// naming the account it logged out of.
const LEAVING: &str = "leaving";

fn net_dir(world: &WorldDir, hub: &HubId) -> NetDir {
    NetDir::new(hub_dir(world, hub))
}

/// Where this computer keeps what it has of the hub `hub`.
pub(crate) fn hub_dir(world: &WorldDir, hub: &HubId) -> std::path::PathBuf {
    hubs(world).join(hub.as_str())
}

/// The memberships this computer keeps, one per hub. The network's third
/// version kept one, in `world/net/` itself; it is moved under its hub's
/// id the first time this runs, its hub's name known once it connects.
pub fn load(world: &WorldDir) -> io::Result<Vec<Membership>> {
    migrate(world)?;
    let mut memberships = Vec::new();
    let entries = match fastctx_platform::disk::read_dir(hubs(world)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(memberships),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let path = entry?.path();
        let Some(id) =
            path.file_name().and_then(|name| name.to_str()).and_then(|name| HubId::try_from(name.to_string()).ok())
        else {
            continue;
        };
        // A computer that began to leave this network and stopped before
        // it was done leaves it now: what it told the hub was the last word
        // (`specs/world-concurrency.md`, 多步的事).
        if fastctx_platform::disk::is_there(path.join(LEAVING)) {
            let aside = world.path().join(format!("net-left-{}-{}", id, Timestamp::now().strftime("%Y%m%dT%H%M%SZ")));
            fastctx_platform::disk::rename(&path, &aside)?;
            continue;
        }
        match fastctx_net::link::state::read::<Membership>(&path.join("membership.json")) {
            Ok(membership) if membership.id == id => memberships.push(membership),
            Ok(membership) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} holds the membership of {}", path.display(), membership.id),
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(memberships)
}

/// The third version's membership, as it was written.
#[derive(serde::Deserialize)]
struct ThirdVersion {
    world: HubId,
    name: MachineName,
    hub: Vec<SocketAddr>,
    cert: CertPin,
}

/// Moves a third-version membership and its records under the hub's id.
fn migrate(world: &WorldDir) -> io::Result<()> {
    let net = hubs(world);
    let old = net.join("membership.json");
    let membership: ThirdVersion = match fastctx_net::link::state::read(&old) {
        Ok(membership) => membership,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let target = net.join(membership.world.as_str());
    fastctx_platform::ensure_private_dir(&target)?;
    for name in ["counter.json", "letters.json", "outbox", "received", "failures"] {
        let from = net.join(name);
        if fastctx_platform::disk::is_there(&from) {
            fastctx_platform::disk::rename(&from, target.join(name))?;
        }
    }
    // What the third version kept of the members, its calls taken and its
    // sealing, means nothing to the fourth.
    let aside = world.path().join("net-third-version");
    fastctx_platform::ensure_private_dir(&aside)?;
    for name in ["members.json", "calls.json"] {
        let from = net.join(name);
        if fastctx_platform::disk::is_there(&from) {
            fastctx_platform::disk::rename(&from, aside.join(name))?;
        }
    }
    let fourth = Membership {
        id: membership.world,
        // The hub says its name in its welcome, and the link records it.
        hub_name: HubName::try_from("hub").expect("a valid hub name"),
        name: membership.name,
        addresses: membership.hub,
        cert: membership.cert,
        kind: Kind::Computer,
        relays: Vec::new(),
    };
    fastctx_net::link::state::write(&target.join("membership.json"), &fourth)?;
    fastctx_platform::disk::rename(&old, aside.join("membership.json"))
}

/// This computer's key, made now if it has none.
pub fn key(world: &WorldDir) -> io::Result<SecretKey> {
    crate::ledger::own_key(world)
}

/// Held while a membership begins or ends here — its record on the disk,
/// its link, and the networks the asset library is on change together —
/// so one beginning and one ending never interleave.
pub(crate) fn memberships() -> &'static tokio::sync::Mutex<()> {
    static MEMBERSHIPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    &MEMBERSHIPS
}

/// Whether the membership of `hub` kept here stands: its hub has not ended
/// this machine's place on it.
pub(crate) fn standing(world: &WorldDir, hub: &HubId) -> bool {
    !fastctx_platform::disk::is_there(net_dir(world, hub).ended())
}

/// Starts the link of a membership.
pub fn start(node: &Arc<Node>, membership: Membership) -> io::Result<Arc<Link>> {
    let key = key(&node.world)?;
    let hub = membership.id.clone();
    let net = net_dir(&node.world, &hub).with_database(node.database.clone());
    // A network dissolved as this computer last ran, before it was left, is
    // left now: its hub may have retired since.
    let dissolved = fastctx_net::link::state::read_or::<Option<fastctx_net::link::state::Ended>>(&net.ended(), None)
        .ok()
        .flatten()
        .is_some_and(|ended| ended.dissolved);
    let handler = Arc::new(Handler { node: Arc::downgrade(node), hub: hub.clone(), changes: Arc::default() });
    let link = Arc::new(Link::start(net, membership, key, handler)?);
    let previous = node.links.write().insert(hub.clone(), link.clone());
    if let Some(old) = previous {
        old.stop();
    }
    // What the link said of its ways before it was among the links was not
    // seen in them.
    node.ways_changed();
    crate::updates::report(node);
    crate::assets::wake(node, &hub, "link_started");
    crate::memories::follow(node, &link);
    crate::background::follow(node, &link);
    if dissolved {
        let node = node.clone();
        fastctx_platform::lasting::spawn(move || {
            let (node, hub) = (node.clone(), hub.clone());
            async move {
                if let Err(failure) = left_dissolved(&node, &hub).await {
                    node.log.line(format_args!("leaving the dissolved network: {failure}"));
                }
            }
        });
    }
    Ok(link)
}

/// Logs this computer in to `account` on the hub at `hub` with `password`.
pub async fn login(
    node: &Arc<Node>,
    hub: Vec<SocketAddr>,
    account: AccountName,
    password: String,
    register: bool,
    name: Option<MachineName>,
) -> Result<Reply, Failure> {
    let key = own_key(node).await?;
    let name = asked_name(node, name)?;
    let device = Device { name, key: &key, kind: Kind::Computer, register };
    let joined = fastctx_net::login::with_password(&hub, &account, &password, device).await.map_err(Failure::new)?;
    logged_in(node, joined).await
}

/// Logs this computer in with an enrollment token. One for a managed
/// machine is used only by a World that may become one (`managed::unfit`).
pub async fn login_with_token(node: &Arc<Node>, token: &str, name: Option<MachineName>) -> Result<Reply, Failure> {
    let token = fastctx_net::token::Token::parse(token).map_err(Failure::new)?;
    let key = own_key(node).await?;
    // Asked as this computer, so a first try cut off is finished again.
    if let Some(peeked) = fastctx_net::login::peek(&token, Some(&key.public())).await.map_err(Failure::new)?
        && peeked.managed
        && let Some(why) = crate::managed::unfit(node, &peeked.hub)
    {
        return Err(Failure::not_run(why.to_string()));
    }
    let name = asked_name(node, name)?;
    // What the token is for, registering or not, a managed machine or not,
    // the hub keeps with it.
    let device = Device { name, key: &key, kind: Kind::Computer, register: true };
    let joined = fastctx_net::login::with_token(&token, device).await.map_err(Failure::new)?;
    logged_in(node, joined).await
}

/// What `token` lets this computer into, asked of its hub without using
/// it; none from a hub that says nothing of a token before it is used.
pub async fn peek_token(node: &Arc<Node>, token: &str) -> Result<Option<fastctx_types::accounts::TokenPeek>, Failure> {
    let token = fastctx_net::token::Token::parse(token.trim()).map_err(Failure::new)?;
    let key = own_key(node).await?;
    let Some(peeked) = fastctx_net::login::peek(&token, Some(&key.public())).await.map_err(Failure::new)? else {
        return Ok(None);
    };
    let refused = if peeked.managed { crate::managed::unfit(node, &peeked.hub) } else { None };
    Ok(Some(fastctx_types::accounts::TokenPeek {
        hub: peeked.hub_name,
        account: peeked.account,
        managed: peeked.managed,
        label: peeked.label,
        expires: peeked.expires,
        refused,
    }))
}

/// Opens `account` on a hub that lets anyone, then logs in to it.
pub async fn open_account(
    node: &Arc<Node>,
    hub: Vec<SocketAddr>,
    account: AccountName,
    password: String,
    register: bool,
    name: Option<MachineName>,
) -> Result<Reply, Failure> {
    fastctx_net::login::open_account(&hub, &account, &password).await.map_err(Failure::new)?;
    login(node, hub, account, password, register, name).await
}

async fn own_key(node: &Node) -> Result<SecretKey, Failure> {
    let world = node.world.clone();
    fastctx_platform::task::spawn_blocking(move || key(&world))
        .await
        .map_err(|error| Failure::new(format!("making this computer's key: {error}")))?
        .map_err(|error| Failure::new(format!("making this computer's key: {error}")))
}

/// The name this computer logs in under: its own, as it writes it. Another
/// is taken only while it is on no hub, and becomes its own.
fn asked_name(node: &Node, name: Option<MachineName>) -> Result<MachineName, Failure> {
    let here = node.machine();
    match name {
        Some(name) if name != here && node.connected_anywhere() => Err(Failure::new(format!(
            "this computer is {here} on the hubs it is on, and takes the same name on every hub; log in as {here}"
        ))),
        Some(_) if node.connected_anywhere() => Ok(here),
        Some(name) => Ok(name),
        None => Ok(here),
    }
}

/// Records the membership `joined` gives, renames this computer to the
/// name it got when it was on no hub, and starts or refreshes the link.
async fn logged_in(node: &Arc<Node>, joined: Joined) -> Result<Reply, Failure> {
    let Joined { hub, hub_name, name, account, addresses, cert, relays } = joined;
    // A computer on no hub yet takes the name as the hub writes it; one on
    // other hubs keeps its own spelling of the same name.
    if name.as_str() != node.machine().as_str() && !(name == node.machine() && node.connected_anywhere()) {
        if node.connected_anywhere() {
            return Err(Failure::new(format!(
                "the hub {hub_name} knows this computer as {name}, and the other hubs it is on as {}; it logged in, but cannot be both",
                node.machine()
            )));
        }
        let names = crate::machine::rename(&node.world, &name)
            .map_err(|error| Failure::new(format!("renaming this computer to {name}: {error}")))?;
        node.set_names(names);
    }
    // A link the hub stopped, as when it removed this computer, is not asked
    // again: the new membership starts one in its place. One begins while
    // no other begins or ends.
    let one = memberships().lock().await;
    match node.link_of(&hub).filter(|link| !matches!(link.status(), Status::Stopped { .. })) {
        // Logged in again where the hub is reached now, as after a move this
        // computer did not follow: the link connects there from now on.
        // Refreshed while no logout of this computer goes on: one that
        // began before sees this login among those left (HH01).
        Some(link) if !addresses.is_empty() && link.hub_addresses() != addresses => {
            link.reach_hub_at(addresses);
            if let Err(error) = link.refresh().await {
                node.log.line(format_args!("logged in again; the link connects to the hub anew: {error}"));
            }
            drop(one);
        }
        Some(link) => {
            let refreshed = link.refresh().await;
            drop(one);
            refreshed.map_err(|error| Failure::new(format!("logged in, but asking the hub: {error}")))?;
        }
        None => {
            let membership = Membership {
                id: hub.clone(),
                hub_name: hub_name.clone(),
                name: name.clone(),
                addresses,
                cert,
                kind: Kind::Computer,
                relays,
            };
            let net = net_dir(&node.world, &hub);
            // What an earlier membership of this hub left is not this one's:
            // a logout that wrote down it was leaving and stopped (AJ03),
            // and the hub's end of that membership, which would hold the new
            // link inactive until it connects (GG04). The hub admitted this
            // login.
            let stale = [net.path().join(LEAVING), net.ended()];
            // Marked new before it is written: a stop or a failure before
            // its network is joined anew still joins it anew (AK02).
            let mark = net.path().join(crate::assets::membership::JOINING);
            // The mark first: what an earlier membership left is cleared only
            // once a stop after it still joins anew (AL02).
            net.prepare()
                .and_then(|()| fastctx_platform::publish(&mark, b"", fastctx_platform::Permissions::Private))
                .and_then(|()| {
                    stale.iter().try_for_each(|path| match fastctx_platform::disk::remove_file(path) {
                        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                        _ => Ok(()),
                    })
                })
                .and_then(|()| fastctx_net::link::state::write(&net.membership(), &membership))
                .map_err(|error| Failure::new(format!("logged in, but recording the membership failed: {error}")))?;
            // The asset library is on the network before anything is
            // written for it, under a new term: whatever an earlier
            // membership left ends here. A join that fails is tried again by
            // the network's asset driver.
            if let Err(why) = crate::assets::membership::joined(node, &hub, true).await {
                node.log.line(format_args!("joining {hub}'s assets here: {why}; tried again"));
            }
            start(node, membership).map_err(|error| Failure::new(format!("starting the link to the hub: {error}")))?;
            drop(one);
            crate::ledger::joined(node, &hub);
            crate::history::import::schedule(node);
            let (carrying, at) = (node.clone(), hub.clone());
            fastctx_platform::task::spawn(async move {
                crate::own_collab::carry(&carrying, &at).await;
                crate::history::own_switch::carry(&carrying, &at).await;
            });
        }
    }
    node.log.line(format_args!("logged in to {account} on {hub_name} as {name}"));
    Ok(Reply::LoggedIn { hub: hub_name, name, account })
}

/// The hub `hub` calls this computer `to` now, no longer `from`
/// (`world-network.md`, 机器的名字). It takes the name, keeping the one it had
/// among those that still name it, and asks its other hubs to call it so
/// too: a computer has one name on every hub it is on.
pub(crate) fn follow_rename(node: &Arc<Node>, hub: &HubId, from: &MachineName, to: &MachineName) {
    if node.machine().as_str() != to.as_str() {
        let names = crate::machine::renamed(&node.machine_names(), to);
        if let Err(error) = crate::machine::keep(&node.world, &names) {
            node.log.line(format_args!("recording that this computer is {to} now: {error}"));
        }
        node.set_names(names);
        node.log.line(format_args!("this computer is {to} now, no longer {from}"));
    }
    // Every session's tools say where its shell is.
    node.tools_changed(None);
    node.ways_changed();
    for link in node.links().into_iter().filter(|link| link.hub() != hub) {
        let node = node.clone();
        fastctx_platform::task::spawn(async move { same_name(&node, &link).await });
    }
}

/// Asks the hub of `link` to call this computer by its name now, when it
/// calls it otherwise, as the account it is registered under there, which
/// may rename its own machine.
async fn same_name(node: &Arc<Node>, link: &Link) {
    let (here, there) = (node.machine(), link.name());
    if here.as_str() == there.as_str() {
        return;
    }
    let view = link.view();
    let hub = view.hub_name.clone();
    let Some(account) = view.me().and_then(|me| me.home.clone()) else {
        node.log.line(format_args!("the hub {hub} calls this computer {there}, and it is no machine there to rename"));
        return;
    };
    if !view.renames {
        node.log.line(format_args!(
            "the hub {hub} calls this computer {there}, not {here}, and renames no machine until it is updated"
        ));
        return;
    }
    match link.manage(&account, Change::Rename { machine: there.clone(), to: here.clone() }).await {
        Ok(_) => node.log.line(format_args!("the hub {hub} calls this computer {here} now too")),
        Err(error) => node
            .log
            .line(format_args!("the hub {hub} calls this computer {there}, and did not rename it {here}: {error}")),
    }
}

/// The link of the hub named `hub`, or of the one hub when none is named.
pub fn hub_link(node: &Node, hub: Option<&HubName>) -> Result<Arc<Link>, Failure> {
    let links = node.links();
    match hub {
        Some(hub) => links
            .into_iter()
            .find(|link| link.hub_name() == *hub)
            .ok_or_else(|| Failure::new(format!("this computer is not logged in to a hub named {hub}"))),
        None => match links.len() {
            0 => Err(Failure::new("this computer is logged in to no hub")),
            1 => Ok(links.into_iter().next().expect("one")),
            _ => Err(Failure::new(format!(
                "this computer is on more than one hub; name one of {}",
                links.iter().map(|link| link.hub_name().to_string()).collect::<Vec<_>>().join(", ")
            ))),
        },
    }
}

/// Makes `change` as `account` on the hub named `hub`. Returns a token when
/// it made one.
pub async fn change(
    node: &Arc<Node>,
    hub: Option<&HubName>,
    account: &AccountName,
    change: AccountChange,
) -> Result<Option<String>, Failure> {
    let link = hub_link(node, hub)?;
    change_on(node, &link, account, change).await
}

/// Changes through the hub selected when the request was accepted.
pub(crate) async fn change_on(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    change: AccountChange,
) -> Result<Option<String>, Failure> {
    match change {
        AccountChange::Logout => log_out(node, link, account).await.map(|()| None),
        // Kept here only: the interfaces watching the World are told, as no
        // hub's view changes with it.
        AccountChange::Seen { name } => crate::admitted::shown(node, &link.membership().id, account, &name)
            .map(|()| {
                node.shown_changed();
                None
            })
            .map_err(|error| Failure::new(format!("recording what was seen: {error}"))),
        AccountChange::Rename { machine, to } if link.view().is_me(&machine) => {
            rename_on(node, link, account, machine, &to).await.map(|()| None)
        }
        change => link.account_change(account, change).await.map_err(Failure::new),
    }
}

/// Renames this computer `to` (`world-network.md`, 机器的名字). On no hub it
/// is its own to name. On hubs, the first where it is a registered machine
/// renames it, and the others follow: one asks, so that a refusal there, a
/// name taken, is the answer.
pub async fn rename_here(node: &Arc<Node>, to: MachineName) -> Result<(), Failure> {
    let from = node.machine();
    if from.as_str() == to.as_str() {
        return Ok(());
    }
    let links = node.links();
    if links.is_empty() {
        let names = crate::machine::renamed(&node.machine_names(), &to);
        {
            let (world, kept) = (node.world.clone(), names.clone());
            fastctx_platform::task::blocking(move || crate::machine::keep(&world, &kept))
                .await
                .map_err(|error| Failure::new(format!("renaming this computer to {to}: {error}")))?;
        }
        node.set_names(names);
        node.log.line(format_args!("this computer is {to} now, no longer {from}"));
        node.tools_changed(None);
        return Ok(());
    }
    let Some((link, account)) = links.iter().find_map(|link| {
        let view = link.view();
        view.me().and_then(|me| me.home.clone()).map(|account| (link.clone(), account))
    }) else {
        return Err(Failure::new("this computer is a machine of no hub it is on, so no hub renames it"));
    };
    let machine = link.name();
    rename_on(node, &link, &account, machine, &to).await
}

/// Asks the hub of `link` to rename this computer `to`, and follows it:
/// this computer is `to` from then on, before its next connection is
/// welcomed under that name. The hub may take the name and the connection
/// end before its answer comes; then the name the hub calls it says how it
/// went.
async fn rename_on(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    machine: MachineName,
    to: &MachineName,
) -> Result<(), Failure> {
    let from = link.name();
    if let Err(error) = link.account_change(account, AccountChange::Rename { machine, to: to.clone() }).await {
        if !error.contains(fastctx_net::link::UNANSWERED) || !named(node, link, to).await {
            return Err(Failure::new(error));
        }
        node.log.line(format_args!("the hub calls this computer {to}; its answer was lost as the connection ended"));
    }
    follow_rename(node, link.hub(), &from, to);
    Ok(())
}

/// Whether the hub of `link` calls this computer `to`, now or within ten
/// seconds, as its connection comes back.
async fn named(node: &Arc<Node>, link: &Link, to: &MachineName) -> bool {
    for _ in 0..40 {
        if node.machine().as_str() == to.as_str() || link.view().me().is_some_and(|me| me.name == *to) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    false
}

/// Logs this computer out of `account`; with no login left on that hub,
/// its membership is put aside and the link stops. A managed machine leaves
/// only once its owner took it off.
async fn log_out(node: &Arc<Node>, link: &Arc<Link>, account: &AccountName) -> Result<(), Failure> {
    if link.view().me().is_some_and(|me| me.managed) {
        crate::managed::stays(node)?;
    }
    // One logout or login of this computer at a time, the logout through to
    // its end: whether this is the last login stays so while it goes on
    // (HH01).
    let _one = memberships().lock().await;
    let last = link.view().me().is_none_or(|me| me.logins.iter().all(|login| login == account));
    // Leaving for good is written down before the hub is told: a computer
    // stopped in between finishes leaving when it starts (`load`). Only
    // while this link is the membership: one begun since by another login
    // is not this logout's to leave (AJ03).
    if last {
        let hub = link.membership().id.clone();
        if node.link_of(&hub).is_some_and(|current| Arc::ptr_eq(&current, link)) {
            let (leaving, account) = (hub_dir(&node.world, &hub).join(LEAVING), account.clone());
            fastctx_platform::task::blocking(move || {
                fastctx_platform::publish(&leaving, account.as_str().as_bytes(), fastctx_platform::Permissions::Private)
            })
            .await
            .map_err(|error| Failure::new(format!("recording that this computer leaves: {error}")))?;
        }
    }
    let answer = link.manage(account, Change::Logout).await;
    if !last {
        return answer.map(|_| ()).map_err(Failure::new);
    }
    // The hub ends the session of a member with no login left, and may do
    // so before its answer is out: being stopped is the answer then. A hub
    // that cannot be reached is not told, and the computer leaves it all
    // the same: there it stays a machine away until it is removed.
    if answer.is_err() && matches!(link.status(), Status::Online { .. }) {
        let hub = link.membership().id.clone();
        if node.link_of(&hub).is_some_and(|current| Arc::ptr_eq(&current, link)) {
            let leaving = hub_dir(&node.world, &hub).join(LEAVING);
            let _ = fastctx_platform::task::blocking(move || fastctx_platform::disk::remove_file(leaving)).await;
        }
        answer.map_err(Failure::new)?;
    }
    let aside = put_aside_in(node, link).await?;
    node.log.line(format_args!("logged out of the hub {}; its records are in {}", link.hub_name(), aside.display()));
    Ok(())
}

/// Leaves a network whose administrator dissolved it: its membership is put
/// aside as a logout puts it, and the user is told once. The notice is kept
/// first, so no interface sees the network gone without it.
async fn left_dissolved(node: &Arc<Node>, hub: &fastctx_types::access::HubId) -> Result<(), Failure> {
    static NOTICES: fastctx_platform::sync::Mutex<()> = fastctx_platform::sync::Mutex::new(());
    let Some(link) = node.link_of(hub) else { return Ok(()) };
    let name = link.hub_name();
    {
        let _one = NOTICES.lock();
        let path = node.world.dissolved();
        let mut seen: Vec<fastctx_types::accounts::Dissolution> =
            fastctx_net::link::state::read_or(&path, Vec::new()).map_err(|error| Failure::new(error.to_string()))?;
        seen.retain(|said| said.hub != name);
        seen.push(fastctx_types::accounts::Dissolution { hub: name.clone(), at: Timestamp::now() });
        fastctx_net::link::state::write(&path, &seen).map_err(|error| Failure::new(error.to_string()))?;
    }
    let aside = put_aside(node, &link).await?;
    node.log.line(format_args!("the network {name} was dissolved; its records are in {}", aside.display()));
    Ok(())
}

/// The networks said dissolved were seen: no interface says so again.
pub fn seen_dissolved(node: &Node) -> Result<(), Failure> {
    match fastctx_platform::disk::remove_file(node.world.dissolved()) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(Failure::new(error.to_string())),
        _ => {}
    }
    node.shown_changed();
    Ok(())
}

/// Stops the link of a network this computer leaves and puts its records
/// aside; where they are put.
async fn put_aside(node: &Arc<Node>, link: &Arc<Link>) -> Result<std::path::PathBuf, Failure> {
    let _one = memberships().lock().await;
    put_aside_in(node, link).await
}

/// `put_aside`, `world::memberships` held.
async fn put_aside_in(node: &Arc<Node>, link: &Arc<Link>) -> Result<std::path::PathBuf, Failure> {
    let hub = link.membership().id.clone();
    // A membership begun since, by a login after this one ended, is the
    // computer's now: only this link goes.
    if !node.link_of(&hub).is_some_and(|current| Arc::ptr_eq(&current, link)) {
        link.stop();
        node.log.line(format_args!("left {hub} as it was; a membership begun since stands"));
        return Ok(net_dir(&node.world, &hub).path().to_path_buf());
    }
    // Leaving its last network, the computer keeps the model collaboration
    // that named it as its own (`own_collab`).
    if node.links().iter().all(|other| other.membership().id == hub) {
        crate::own_collab::take_back(node, link);
        crate::history::own_switch::take_back(node, link);
    }
    link.stop();
    crate::replicas::cleanup::schedule(node);
    crate::mcp::store::leave(node, &hub).map_err(Failure::new)?;
    node.links.write().remove(&hub);
    node.ways_changed();
    // What the network had here goes with it (the user, 2026-11-12), before
    // its records are put aside: a stop in between leaves again at start.
    crate::assets::membership::left(node, &hub, Some(link.as_ref())).await;
    // Its view is gone, and every interface shows the World without it.
    node.views_changed();
    // The machines each session may use, and who may ask for colleagues,
    // are in its tools.
    node.tools_changed(None);
    // What the firewall let in for direct connections on that hub goes with
    // the membership.
    let closing = hub.clone();
    match fastctx_platform::task::spawn_blocking(move || crate::firewall::open(&closing, &Default::default())).await {
        Ok(Ok(_)) => {}
        Ok(Err(why)) => node.log.line(format_args!("closing the firewall for direct connections: {why}")),
        Err(error) => node.log.line(format_args!("closing the firewall for direct connections: {error}")),
    }
    let net = net_dir(&node.world, &hub);
    let aside = node.world.path().join(format!("net-left-{}-{}", hub, Timestamp::now().strftime("%Y%m%dT%H%M%SZ")));
    {
        let (from, to) = (net.path().to_path_buf(), aside.clone());
        fastctx_platform::task::blocking(move || fastctx_platform::disk::rename(&from, &to))
            .await
            .map_err(|error| Failure::new(format!("putting {} aside: {error}", net.path().display())))?;
    }
    Ok(aside)
}

/// Every hub this computer is on, as its views show them.
pub fn accounts(node: &Node) -> AccountsReply {
    let dissolved = fastctx_net::link::state::read_or(&node.world.dissolved(), Vec::new()).unwrap_or_default();
    let hubs = node
        .links()
        .iter()
        .map(|link| {
            let mut accounts = link.accounts();
            accounts.arrivals = crate::admitted::fresh(node, &accounts.hub);
            accounts
        })
        .collect();
    let names = node.machine_names();
    AccountsReply {
        machine: names.name,
        was: names.was,
        hubs,
        dissolved,
        history: !node.connected_anywhere() && crate::history::own_switch::read(node).is_ok_and(|setting| setting.on),
    }
}

/// What this machine is like.
pub fn facts(node: &Node) -> MachineFacts {
    let known = |path: std::io::Result<std::path::PathBuf>| {
        path.map(|path| native(&path)).unwrap_or_else(|error| format!("(not known: {error})"))
    };
    MachineFacts {
        turn_debts: true,
        goal_runtime: node.goals.available(),
        goal_colleagues: true,
        colleague_presets: true,
        goal_waits: true,
        goal_questions: true,
        goal_question_words: true,
        goal_commands: true,
        goal_set: true,
        goal_reports: true,
        name: node.machine(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        home: known(fastctx_platform::user_home()),
        temp: known(fastctx_platform::temp_dir()),
        path_separator: if cfg!(windows) { ';' } else { ':' },
        case_sensitive: !cfg!(any(windows, target_os = "macos")),
        version: env!("CARGO_PKG_VERSION").to_string(),
        sentinels: false,
        inspects: false,
        completion_receipts: true,
        control_letters: true,
        source_stops: true,
        run_stops: true,
        job_fact_deltas: true,
        collect_output: true,
        upload_resumes: true,
        attachment_references: true,
        stats: true,
        checks: true,
        private_chats: true,
        mcp: true,
        mcp_import: true,
        mcp_bridge: true,
        attachment_places: true,
        managed_files: true,
        device_history: true,
        read_media: true,
        attachment_runs: true,
        memory_folders: false,
        plan_copies: true,
        replicated_records: true,
        described: true,
        collaboration_tree: true,
        collaboration_watch: true,
        timeline_reads: true,
        control_reads: true,
        compact_jobs: true,
        file_changes: true,
        timeline_usage: true,
        computer_use: true,
        topics: true,
        watch_live: true,
        shell: shell(),
        form: Some(form()),
        node_lifetime: Some(Box::new(node.lifetime.clone())),
        hooks_skipped: crate::claude::hooks::skipped().map(Box::new),
    }
}

/// What kind of device this is, asked once: it does not change while the
/// node runs.
fn form() -> fastctx_types::world::Form {
    static FORM: std::sync::OnceLock<fastctx_types::world::Form> = std::sync::OnceLock::new();
    *FORM.get_or_init(fastctx_platform::form::form)
}

/// The bash `run` starts here and its version. Once found it is kept for the
/// node's life; until then it is looked for each time it is asked, since a
/// managed computer often has Git installed after the node that keeps
/// running.
fn shell() -> String {
    static SHELL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if let Some(shell) = SHELL.get() {
        return shell.clone();
    }
    let bash = match fastctx_hands::run::shell::bash() {
        Ok(bash) => bash,
        Err(error) => return format!("no bash: {error}"),
    };
    let mut asking = std::process::Command::new(&bash);
    asking.arg("--version").stdin(std::process::Stdio::null());
    let version = fastctx_platform::bounded::output(asking, "bash --version", std::time::Duration::from_secs(10))
        .ok()
        .and_then(|output| {
            // "GNU bash, version 5.2.37(1)-release (x86_64-pc-msys)"
            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            let rest = text.lines().next()?.split("version ").nth(1)?.to_string();
            Some(rest.split(['(', ' ']).next()?.to_string())
        });
    let version = version.map(|version| format!("bash {version}")).unwrap_or_else(|| "bash".to_string());
    let shell = if cfg!(windows) { format!("{version} (Git for Windows, MSYS)") } else { version };
    SHELL.get_or_init(|| shell).clone()
}

/// What a call that is submitted before calls are dispatched is answered
/// with, should it come to be dispatched all the same.
fn submitted_before() -> Failure {
    Failure::not_run("this call is submitted as work before it is dispatched, and came to be dispatched")
}

/// A path as the World writes it: in full, with no trailing slash, and on
/// Windows with forward slashes. Windows hands out some paths, such as the
/// temporary directory, in their short 8.3 form, which resolving undoes.
pub(crate) fn native(path: &std::path::Path) -> String {
    written(&fastctx_platform::disk::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// `path` as the World writes it, links and all, unlike `native`: of a file
/// a session is to name as the World's own path names it.
pub(crate) fn written(path: &std::path::Path) -> String {
    let mut text = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            text = format!(r"\\{rest}");
        } else if let Some(rest) = text.strip_prefix(r"\\?\") {
            // A volume named by its id, not by a letter, keeps its prefix:
            // without it, it is no path.
            let lettered = rest.as_bytes().get(1) == Some(&b':') && rest.as_bytes()[0].is_ascii_alphabetic();
            if !lettered {
                return text;
            }
            text = rest.to_string();
        }
        text = text.replace('\\', "/");
    }
    while text.len() > 1 && text.ends_with('/') && !text.ends_with(":/") {
        text.pop();
    }
    text
}

/// What one hub's link hands this node.
struct Handler {
    node: Weak<Node>,
    hub: HubId,
    changes: Arc<crate::directory_changes::Changes>,
}

impl fastctx_net::link::Node for Handler {
    fn codex_budget(&self, home: Option<std::path::PathBuf>) -> BoxFuture<Result<bool, String>> {
        let owner = self.node.clone();
        Box::pin(async move {
            let node = owner.upgrade().ok_or("the node is stopping")?;
            let logins = crate::logins::here(&node).await.map_err(|e| e.message)?;
            Ok(logins.codex.listed.iter().any(|login| {
                login.codex_budget()
                    && home.as_ref().map_or(login.default, |dir| crate::homes::same_dir(&login.dir, dir))
            }))
        })
    }
    fn login_homes(&self, agent: &fastctx_types::AgentName) -> Result<Vec<(std::path::PathBuf, bool)>, String> {
        let node = self.node.upgrade().ok_or("the node is stopping")?;
        crate::logins::identities(&node, agent).map_err(|error| error.message)
    }
    fn workbench(&self) -> Option<bool> {
        self.node.upgrade().and_then(|node| crate::logins::workbench::told(&node))
    }
    fn numbers(&self) -> Option<fastctx_types::numbers::Numbers> {
        self.node.upgrade().map(|node| crate::elsewhere::told_numbers(&node))
    }
    fn acquire(
        &self,
        request: fastctx_net::link::admission::Request,
    ) -> BoxFuture<Result<fastctx_net::link::admission::Admitted, Failure>> {
        let node = self.node.upgrade();
        let hub = self.hub.clone();
        Box::pin(async move {
            let node = node.ok_or_else(|| Failure::not_run("the node is stopping"))?;
            crate::intake::take(&node, hub, request).await
        })
    }

    fn answering(&self, call: &RemoteCall) -> Result<Option<Box<dyn Send>>, Failure> {
        // A stream, such as a watch or an `on`, goes on for as long as it
        // goes on: a node handing the World on does not wait for it. A copy
        // asked of this machine holds it back only while it moves bytes
        // (`copy`).
        if !call.contract().held {
            return Ok(None);
        }
        let node = self.node.upgrade().ok_or_else(|| Failure::not_run("the node is stopping"))?;
        node.handoff.call().map(|guard| Some(Box::new(guard) as Box<dyn Send>)).ok_or_else(|| {
            Failure::not_run(format!(
                "the node on {} is handing over to its successor; ask again in a moment",
                node.machine()
            ))
        })
    }

    fn call(
        &self,
        caller: Caller,
        call: RemoteCall,
        stream: Option<fastctx_net::data::Stream>,
    ) -> BoxFuture<RemoteResult> {
        let node = self.node.upgrade();
        let hub = self.hub.clone();
        let doing = format!("{} from {}", crate::labels::call_of(&call), caller.machine);
        // What answering it costs, under its kind and the machine that asked.
        let account =
            fastctx_platform::cost::account(&format!("{} from {}", crate::labels::kind_of(&call), caller.machine));
        Box::pin(fastctx_platform::cost::charged(
            account,
            crate::gate_waits::asked(Box::pin(async move {
                let _doing = fastctx_platform::doing::doing(doing);
                // What turns a call away before it is admitted did nothing.
                let Some(node) = node else {
                    return Err(Failure::not_run("the node is stopping"));
                };
                let link =
                    node.link_of(&hub).ok_or_else(|| Failure::not_run("the link that brought the call is gone"))?;
                if crate::record_changes::handles_remote(&call) {
                    let scope = HubAccount { hub: hub.clone(), account: caller.account.clone() };
                    return crate::record_changes::remote(&node, scope, &caller, call).await;
                }
                if let Some(town) = crate::admission::town_of(&call)
                    && link.view().project_named(&caller.account, town).is_none()
                {
                    link.refresh().await.map_err(Failure::not_run)?;
                }
                let (call, admission) = crate::admission::incoming(&node, &link, &caller, call).await?;
                let asker = match admission {
                    Ok(asker) => asker,
                    Err(refused) => {
                        // Its data connection is closed, not dropped: the other
                        // end then waits for this answer, which says why.
                        if let Some(stream) = stream {
                            stream.close().await;
                        }
                        return Err(refused);
                    }
                };
                let from = caller.machine.clone();
                let acting = Acting::one(hub.clone(), caller.account.clone());
                let machine = node.machine();
                // Older callers use a disposable stream for cancellation.
                // Current viewers cancel these bounded reads on the call itself.
                if (stream.is_some()
                    && matches!(&call, RemoteCall::Thumbnail { .. } | RemoteCall::AttachmentThumbnail { .. }))
                    || matches!(
                        &call,
                        RemoteCall::Lines {
                            request: fastctx_types::lines::Request::Find { .. }
                                | fastctx_types::lines::Request::Changed { .. }
                                | fastctx_types::lines::Request::Close { .. }
                        }
                    )
                {
                    let mut stream =
                        stream.ok_or_else(|| Failure::new("a cancellable read requires its data connection"))?;
                    let reading = async {
                        match call {
                            RemoteCall::Thumbnail { request } => {
                                crate::thumbnail::call(&node, None, request).await.map(RemoteReply::Thumbnail)
                            }
                            RemoteCall::AttachmentThumbnail { attachment, max } => {
                                crate::thumbnail::attachment(&node, attachment, max).await.map(RemoteReply::Thumbnail)
                            }
                            RemoteCall::Lines { request } => {
                                crate::lines::call(&node, from, None, request).await.map(RemoteReply::Lines)
                            }
                            _ => unreachable!("cancellable reads"),
                        }
                    };
                    return tokio::select! { result = reading => result, () = stream.closed() => Err(Failure::new("the read's caller disconnected")) };
                }
                match call {
                    RemoteCall::Mcp { mcp } => crate::mcp::answer(&node, &hub, &caller.account, mcp)
                        .await
                        .map(|result| RemoteReply::Mcp { result }),
                    RemoteCall::BackgroundTask { execution } => {
                        let stream =
                            stream.ok_or_else(|| Failure::new("a background task requires a data connection"))?;
                        crate::background::serve(&node, &link, &caller, *execution, stream)
                            .await
                            .map(|()| RemoteReply::Set)
                    }
                    RemoteCall::McpServe { name } => {
                        let stream = stream.ok_or_else(|| Failure::new("MCP requires a data connection"))?;
                        crate::mcp::serve(&node, &hub, &caller.account, &name, stream).await.map(|()| RemoteReply::Set)
                    }
                    RemoteCall::Assets => {
                        let stream =
                            stream.ok_or_else(|| Failure::new("what is kept here is given over a data connection"))?;
                        crate::assets::served::serve(&node, &hub, &caller, stream).await.map(|()| RemoteReply::Set)
                    }
                    RemoteCall::Relay { made } => crate::devices::relay(&node, &asker, made).await,
                    // A resident of the calling machine works here (`world-run.md`,
                    // 这里).
                    RemoteCall::Run { resident, town, request, answer_receipts, dispatch, words_waiting } => {
                        // One whose work stopped for good starts no command here.
                        let owner = Address { machine: from.clone(), resident: resident.clone() };
                        if node.risk.stopped_source(&node, &owner) {
                            return Err(Failure::refused(format!("{owner} {}", crate::risk::STOPPED)));
                        }
                        let account = HubAccount { hub: hub.clone(), account: caller.account.clone() };
                        let listening = if words_waiting {
                            crate::signals::Listening::Waiting
                        } else {
                            crate::signals::Listening::FromNow
                        };
                        let served = crate::here::Served { answer_receipts, dispatch, listening };
                        crate::here::serve(&node, from, account, resident, town, request, served).await
                    }
                    RemoteCall::WordsCame { resident } => Ok(crate::here::words_came(&node, from, resident)),
                    RemoteCall::TurnInterrupted { resident, dispatch } => match dispatch {
                        Some(dispatch) => crate::run_stops::serve(
                            &node,
                            &Address { machine: from, resident },
                            &dispatch,
                            &HubAccount { hub: hub.clone(), account: caller.account.clone() },
                        )
                        .await
                        .map(|()| RemoteReply::Set),
                        None => Ok(crate::here::turn_interrupted(&node, from, resident)),
                    },
                    RemoteCall::Forget { resident, town, job, delivery, mut origin, through_exit } => {
                        if let Some(delivery) = delivery {
                            if job != delivery.job {
                                return Err(Failure::new("the end receipt names another job"));
                            }
                            let owner = match origin.as_mut() {
                                Some(origin) => {
                                    origin.account =
                                        Some(HubAccount { hub: hub.clone(), account: caller.account.clone() });
                                    origin.resident.clone()
                                }
                                None => Address { machine: from, resident },
                            };
                            let account = HubAccount { hub: hub.clone(), account: caller.account.clone() };
                            let receiving = node.clone();
                            fastctx_platform::task::blocking(move || {
                                crate::retention::received_from(
                                    &receiving,
                                    &owner,
                                    &delivery,
                                    origin.as_ref(),
                                    through_exit,
                                    Some(&account),
                                )
                            })
                            .await
                            .map_err(|error| Failure::new(format!("recording job delivery: {error}")))?;
                            Ok(RemoteReply::Set)
                        } else {
                            Ok(crate::here::forget_here(&node, from, resident, town, job).await)
                        }
                    }
                    // What an older fastctx sends: files go to another machine only
                    // as `on` now (`world-run.md`).
                    RemoteCall::Write { .. } => Err(Failure::new(format!(
                        "{machine} takes files from other machines only through `on`; the fastctx on {from} is older and needs updating"
                    ))),
                    RemoteCall::On { mut origin, sizes, writes_off, piped, source, attachments } => {
                        let stream = stream.ok_or_else(|| Failure::new("an on comes with a data connection"))?;
                        origin.follower = Some(from.clone());
                        origin.account = Some(HubAccount { hub: hub.clone(), account: caller.account.clone() });
                        let how = crate::on::Sent { writes_off, piped, source, attachments };
                        crate::on::serve_on(&node, origin, sizes, how, stream).await
                    }
                    RemoteCall::PipeOut { mut origin, job } => {
                        let stream =
                            stream.ok_or_else(|| Failure::new("an on's output goes over a data connection"))?;
                        // The account is the one this machine was called for.
                        origin.account = Some(HubAccount { hub: hub.clone(), account: caller.account.clone() });
                        crate::on::serve_pipe(&node, origin, job, stream).await
                    }
                    RemoteCall::OnReceipt { owner, machine, job, request } => {
                        if owner.machine != from {
                            return Err(Failure::new("only the completion's resident machine asks for its receipt"));
                        }
                        crate::on_delivery::status(&node, &owner, &machine, &job, request.as_ref())
                            .map(|(taken, following)| RemoteReply::OnReceipt { taken, following })
                            .map_err(|error| Failure::new(format!("reading the on receipt: {error}")))
                    }
                    RemoteCall::CollectOutput { capture, step } => {
                        if let Some(step) = step {
                            if stream.is_some() {
                                return Err(Failure::not_run("a compact output request cannot carry a stream"));
                            }
                            return crate::job_assets::remote::serve_compact(&node, &asker, &caller, *capture, step)
                                .await;
                        }
                        let stream = stream.ok_or_else(|| Failure::not_run("job output needs a data connection"))?;
                        crate::job_assets::remote::serve(&node, &asker, &caller, *capture, stream).await?;
                        Ok(RemoteReply::Set)
                    }
                    RemoteCall::Follow { origin, job, out_from, err_from } => {
                        let stream = stream.ok_or_else(|| Failure::new("following an on needs a data connection"))?;
                        crate::on::serve_follow(&node, origin, job, out_from, err_from, stream).await
                    }
                    RemoteCall::StopOn { origin, job } => crate::on_stop::serve(&node, origin, job).await,
                    RemoteCall::StopJob { job, by } => {
                        // The user is the user on whichever of their machines they
                        // asked; an agent is named with where it lives.
                        let by = if by == fastctx_types::residents::STOPPED_BY_USER {
                            by
                        } else {
                            format!("{by} on {from}, for {}", caller.account)
                        };
                        crate::stop::here_(&node, &job, &by)
                            .await
                            .map(|record| RemoteReply::JobStopped { record: record.map(Box::new) })
                    }
                    RemoteCall::Ask { asker: resident, requester_turn, town, label, prompt, started } => {
                        let acting = Acting::one(hub.clone(), caller.account.clone());
                        let born = asker.born.clone();
                        let asker = Address { machine: from, resident };
                        let (colleague, waiting) = crate::talk::submission::ask_here(
                            &node,
                            crate::colleagues::Requester { address: asker, turn: requester_turn },
                            acting,
                            town,
                            label,
                            prompt,
                            started,
                            born,
                        )
                        .await?;
                        Ok(RemoteReply::Asked { colleague, waiting })
                    }
                    RemoteCall::Talk { to, text, attachments, files_on, id } => crate::talk::talk_here(
                        &node,
                        Some(&hub),
                        &from,
                        &to,
                        text,
                        attachments,
                        files_on.as_ref(),
                        id.as_deref(),
                    )
                    .await
                    .map(|landed| RemoteReply::Said { landed }),
                    RemoteCall::Watch {
                        resident,
                        watch,
                        composer,
                        documents,
                        held,
                        now,
                        live_only,
                        goal,
                        collaboration,
                        multiplex,
                    } => {
                        let stream = stream.ok_or_else(|| {
                            Failure::new("a watch comes with a data connection, and this one had none")
                        })?;
                        if multiplex {
                            crate::talk::multiplex::serve(
                                node.clone(),
                                link.clone(),
                                caller.clone(),
                                fastctx_types::watching::Subscription {
                                    resident,
                                    composer,
                                    documents,
                                    held,
                                    now,
                                    live_only,
                                    goal,
                                    collaboration,
                                },
                                watch,
                                stream,
                            )
                            .await
                        } else if let Some(follow) = collaboration {
                            crate::colleagues::live::serve(&node, &asker, &link, &from, resident, watch, follow, stream)
                                .await
                        } else {
                            crate::talk::serve_watch(
                                &node, &asker, &link, &from, resident, watch, composer, held, now, live_only, goal,
                                stream,
                            )
                            .await
                        }
                    }
                    RemoteCall::ReviewGoal { judgment } => {
                        crate::goals::review::serve(&node, &link, &caller.account, &from, *judgment)
                            .await
                            .map(|receipt| RemoteReply::GoalReviewed { receipt: Box::new(receipt) })
                    }
                    RemoteCall::MemorySource { request } => {
                        crate::memories::served(&node, &link, &caller.account, &from, *request)
                            .await
                            .map(|answer| RemoteReply::MemorySource { answer: Box::new(answer) })
                    }
                    RemoteCall::Timeline { request } => {
                        let admitted = RemoteCall::Timeline { request: request.clone() };
                        let reading =
                            crate::timeline::api::checked(&node, crate::timeline::api::served(&node, request), || {
                                crate::admission::admit(&node, &link, &caller, &admitted).map(|_| ())
                            });
                        if let Some(mut stream) = stream {
                            tokio::select! {
                                result = reading => result.map(RemoteReply::Timeline),
                                () = stream.closed() => Err(Failure::new("the timeline reader disconnected")),
                            }
                        } else {
                            reading.await.map(RemoteReply::Timeline)
                        }
                    }
                    RemoteCall::Agents => crate::agents::here(&node)
                        .await
                        .map(|reply| RemoteReply::Agents(crate::admission::seen::agents(&link.view(), &asker, reply))),
                    RemoteCall::ClaudeConsent { accept, home } => {
                        crate::consent::here(&node, accept, home, format!("the account {} from {from}", caller.account))
                            .await
                            .map(|(accepted, changed)| RemoteReply::ClaudeConsent { accepted, changed })
                    }
                    RemoteCall::Homes { change } => {
                        crate::homes::change(&node, change).await.map(|()| RemoteReply::Set)
                    }
                    RemoteCall::RiskPause { agent, dir, ask } => {
                        crate::risk::answer(&node, &asker, agent, dir, ask).await
                    }
                    RemoteCall::RiskAuto { agent, dir, off } => {
                        crate::risk::answer_auto(&node, &asker, agent, dir, off).await
                    }
                    RemoteCall::RiskArchive { resident } => crate::risk::answer_archive(&node, &asker, resident).await,
                    RemoteCall::RiskEvents { agent, dir } => {
                        crate::risk::answer_events(&node, &asker, agent, dir).await
                    }
                    RemoteCall::MigrateLogin { request } => {
                        crate::migration_control::receive(&node, &link, &asker, *request)
                            .await
                            .map(RemoteReply::LoginMigration)
                    }
                    call @ (RemoteCall::AgentLogins
                    | RemoteCall::ScanAgents { .. }
                    | RemoteCall::AddAgentLogin { .. }
                    | RemoteCall::AgentFolder { .. }
                    | RemoteCall::SetAgentTitle { .. }
                    | RemoteCall::SetAgentResetInPlace { .. }
                    | RemoteCall::SetAgentWeek { .. }
                    | RemoteCall::ResetAgentUsage { .. }
                    | RemoteCall::ChangeAgentModels { .. }
                    | RemoteCall::SetIdleCompaction { .. }
                    | RemoteCall::PreviewAgentChange { .. }
                    | RemoteCall::ChangeAgentLogin { .. }
                    | RemoteCall::SignInAgentLogin { .. }
                    | RemoteCall::ReadAgentLimits { .. }
                    | RemoteCall::AgentUsage { .. }
                    | RemoteCall::AgentCalls { .. }) => {
                        crate::logins::remote::answer(&node, &link.view(), &asker, call).await
                    }
                    RemoteCall::Folders { path, cursor, include_files } => {
                        crate::focus::folders_here(node.machine(), path, cursor, include_files)
                            .await
                            .map(RemoteReply::Folders)
                    }
                    RemoteCall::Outline { folders, within_ms, cursors } => {
                        let within = std::time::Duration::from_millis(within_ms);
                        Ok(RemoteReply::Outlined {
                            outlines: crate::focus::outline_page(folders, within, cursors).await?,
                        })
                    }
                    RemoteCall::FindFiles { request } => {
                        if let fastctx_types::file_search::FileSearchRequest::Open { scope } = request {
                            let stream = stream
                                .ok_or_else(|| Failure::new("a file search requires its owner's data connection"))?;
                            crate::file_search::serve(&node, &link, from, scope, stream).await
                        } else {
                            crate::file_search::here(&node, from, request).await.map(RemoteReply::FilesFound)
                        }
                    }
                    RemoteCall::ReadMedia { input, selection, accepts_audio } => {
                        crate::media::decode(&node, input, *selection, accepts_audio).await.map(RemoteReply::Media)
                    }
                    RemoteCall::ReadFile { request, read } => {
                        let stream = stream.ok_or_else(|| Failure::new("a file read requires a data connection"))?;
                        crate::file_read::serve(&node, &link, request, read, stream).await
                    }
                    RemoteCall::ReadAttachment { attachment, read, range } => {
                        let stream =
                            stream.ok_or_else(|| Failure::new("an attachment read requires a data connection"))?;
                        crate::file_read::serve_attachment(&node, &link, acting, attachment, range, read, stream).await
                    }
                    RemoteCall::Thumbnail { request } => {
                        crate::thumbnail::call(&node, None, request).await.map(RemoteReply::Thumbnail)
                    }
                    RemoteCall::AttachmentThumbnail { attachment, max } => {
                        crate::thumbnail::attachment(&node, attachment, max).await.map(RemoteReply::Thumbnail)
                    }
                    RemoteCall::Lines { request } => {
                        if let fastctx_types::lines::Request::Open { path, decoding } = request {
                            let stream = stream
                                .ok_or_else(|| Failure::new("a line source requires its owning data connection"))?;
                            let admitted = RemoteCall::Lines {
                                request: fastctx_types::lines::Request::Open {
                                    path: path.clone(),
                                    decoding: decoding.clone(),
                                },
                            };
                            crate::timeline::api::checked(
                                &node,
                                crate::lines::serve(&node, &link, from, path, decoding, stream),
                                || crate::admission::admit(&node, &link, &caller, &admitted).map(|_| ()),
                            )
                            .await
                        } else {
                            crate::lines::call(&node, from, None, request).await.map(RemoteReply::Lines)
                        }
                    }
                    RemoteCall::ReadLines { request, read } => {
                        let stream = stream.ok_or_else(|| Failure::new("logical rows require a data connection"))?;
                        crate::lines::reading::remote(&node, &link, from, request, false, read, stream).await
                    }
                    RemoteCall::ReadLineNotes { request, read } => {
                        let stream = stream.ok_or_else(|| Failure::new("logical rows require a data connection"))?;
                        crate::lines::reading::remote(&node, &link, from, request, true, read, stream).await
                    }
                    RemoteCall::Open {
                        agent,
                        town,
                        text,
                        model,
                        reasoning_effort,
                        attachments,
                        focus,
                        home,
                        files_on,
                        mcp_off,
                        private_chat,
                    } => {
                        let options =
                            fastctx_types::agents::SessionOptions { model, reasoning_effort, ..Default::default() };
                        let choices = fastctx_types::agents::Choices {
                            account: None,
                            focus,
                            home,
                            files_on,
                            mcp_off,
                            private_chat,
                        };
                        let (resident, landed) = crate::talk::submission::open_here(
                            &node,
                            &from,
                            acting,
                            agent,
                            town,
                            text,
                            options,
                            attachments,
                            choices,
                            asker.born.clone(),
                        )
                        .await?;
                        Ok(RemoteReply::Opened { resident, landed })
                    }
                    RemoteCall::Stop { resident, turn, words } => {
                        crate::talk::stop_seen(&node, &resident, turn.as_deref(), words.as_deref())
                            .await
                            .map(|stopped| RemoteReply::Stopped { stopped })
                    }
                    RemoteCall::Manage { resident, action } => {
                        crate::management::here(&node, &resident, action).await.map(RemoteReply::Managed)
                    }
                    RemoteCall::Control { resident, control, reply_envelope } => {
                        if !reply_envelope
                            && matches!(&control, fastctx_types::session::control::Control::Command { name, .. } if name == "btw")
                        {
                            Err(Failure::not_run(
                                "This client's control reply format is too old for /btw; update the requesting Fastctx before running it.",
                            ))
                        } else {
                            crate::control::control_here(&node, &resident, control).await.map(|controlled| {
                                if reply_envelope {
                                    RemoteReply::ControlResult { controlled }
                                } else {
                                    RemoteReply::Controlled(controlled)
                                }
                            })
                        }
                    }
                    RemoteCall::Composer { resident, request } => {
                        crate::composer::here(&node, &from, &resident, request)
                            .await
                            .map(|updated| RemoteReply::Composer(Box::new(updated)))
                    }
                    RemoteCall::ItemDetail { resident, turn, item } => {
                        crate::held_history::item_detail_here(&node, &resident, turn.as_deref(), &item)
                            .await
                            .map(|detail| RemoteReply::ItemDetail { detail })
                    }
                    RemoteCall::AgentActivity { resident, agent, window } => {
                        crate::agent_activity::here(&node, &resident, &agent, window)
                            .await
                            .map(|activity| RemoteReply::AgentActivity { activity: Box::new(activity) })
                    }
                    RemoteCall::Offers { resident } => crate::control::offers_here(&node, &resident)
                        .await
                        .map(|offers| RemoteReply::Offers(Box::new(crate::admission::seen::offers(&asker, offers)))),
                    RemoteCall::WaitingJobs { owner } => {
                        crate::turn_evidence::waiting::jobs_here(&node, &owner, Some(&asker))
                            .map(|jobs| RemoteReply::WaitingJobs { jobs })
                            .map_err(|error| Failure::new(error.to_string()))
                    }
                    RemoteCall::ConversationDebt { resident, requester } => {
                        crate::turn_evidence::debts::here(&node, &acting, &resident, &requester)
                            .await
                            .map(|debt| RemoteReply::ConversationDebt { debt })
                    }
                    RemoteCall::Look { id } => {
                        let (looked, mut jobs) = crate::look::look_here(&node, &id).await?;
                        jobs.retain(|job| crate::admission::seen::job(&node, &asker, job));
                        Ok(RemoteReply::Looked {
                            looked: crate::admission::seen::looked(&node, &asker, looked),
                            jobs,
                            read_at: Some(jiff::Timestamp::now()),
                        })
                    }
                    RemoteCall::Find { resident } => {
                        let lives_here = crate::admission::seen::resident(
                            &node,
                            crate::admission::seen::Looker::Asker(&asker),
                            &resident,
                        );
                        Ok(RemoteReply::Found { lives_here })
                    }
                    RemoteCall::Who { all, town, since } => crate::server::who_here(&node, all, town, since)
                        .await
                        .map(|reply| RemoteReply::Who(crate::admission::seen::who(&node, &asker, reply))),
                    RemoteCall::Since { since, town } => crate::since::here(&node, since, town).await.map(|reply| {
                        RemoteReply::Since(crate::admission::seen::since(
                            &node,
                            crate::admission::seen::Looker::Asker(&asker),
                            reply,
                        ))
                    }),
                    RemoteCall::Canon { .. } => Err(Failure::not_run(fastctx_types::memory::LEGACY)),
                    RemoteCall::WorkingCopy { .. } => Err(submitted_before()),
                    RemoteCall::MemoryFolders { .. } => {
                        Err(Failure::not_run("project memory was replaced by history; update the requesting computer"))
                    }
                    RemoteCall::Plan { resident, operation, of } => {
                        let account = HubAccount { hub: hub.clone(), account: caller.account.clone() };
                        crate::plan::here(&node, &resident, None, None, Some(&account), operation, of)
                            .await
                            .map(|result| RemoteReply::Plan { result })
                    }
                    RemoteCall::EnterProject { .. } => Err(submitted_before()),
                    RemoteCall::GoalCommand { actor, turn, request } => {
                        let account =
                            fastctx_types::access::HubAccount { hub: hub.clone(), account: caller.account.clone() };
                        crate::goals::commands::here(&node, actor, account, turn, request)
                            .await
                            .map(|updated| RemoteReply::Goal { updated: Box::new(updated) })
                    }
                    RemoteCall::Desktop { resident, request } => {
                        let scope =
                            fastctx_types::access::HubAccount { hub: hub.clone(), account: caller.account.clone() };
                        crate::desktop::control(&node, resident, scope, from, request)
                            .await
                            .map(|reply| RemoteReply::Desktop(Box::new(reply)))
                    }
                    RemoteCall::DesktopWork { resident, operation } => {
                        let scope =
                            fastctx_types::access::HubAccount { hub: hub.clone(), account: caller.account.clone() };
                        crate::desktop::execute(&node, resident, scope, from, operation)
                            .await
                            .map(|reply| RemoteReply::Desktop(Box::new(reply)))
                    }
                    RemoteCall::Goal { resident, request } => {
                        let account =
                            fastctx_types::access::HubAccount { hub: hub.clone(), account: caller.account.clone() };
                        crate::goals::calls::user_here(&node, resident, account, from, request)
                            .await
                            .map(|updated| RemoteReply::Goal { updated: Box::new(updated) })
                    }
                    RemoteCall::Scratch { owner } => {
                        Ok(RemoteReply::Scratch { path: crate::scratch::here(&node, &owner) })
                    }
                    RemoteCall::SentinelControl { .. }
                    | RemoteCall::SentinelHome { .. }
                    | RemoteCall::SentinelSettings { .. }
                    | RemoteCall::SentinelKey { .. }
                    | RemoteCall::SentinelTry
                    | RemoteCall::SentinelKeys => Err(Failure::not_run(crate::retired::CLOSED)),
                    RemoteCall::Facts => {
                        let telling = node.clone();
                        Ok(RemoteReply::Facts(fastctx_platform::task::blocking(move || facts(&telling)).await))
                    }
                    RemoteCall::Collaboration { resident, colleagues } => {
                        let acting = Acting::one(asker.hub.clone(), asker.account.clone());
                        crate::colleagues::tree::here_shared(&node, resident, acting, colleagues)
                            .await
                            .map(|tree| RemoteReply::Collaboration(Box::new(tree)))
                    }
                    RemoteCall::AttachmentReferences { conversation, attachments } => {
                        if !node.is_me(&conversation.machine)
                            || attachments.iter().any(|file| file.conversation().resident != conversation.resident)
                        {
                            return Err(Failure::not_run("the attachments name another conversation home"));
                        }
                        fastctx_platform::task::spawn_blocking(move || {
                            crate::attachments::lifetime::referenced(&node, &attachments)
                        })
                        .await
                        .map_err(|error| Failure::new(error.to_string()))?
                        .map(|used| RemoteReply::AttachmentReferences { used })
                    }
                    RemoteCall::ConversationRetention { ask } => {
                        let (asking, through, account, view) =
                            (node.clone(), hub.clone(), caller.account.clone(), link.view().directory.clone());
                        fastctx_platform::task::spawn_blocking(move || {
                            crate::conversation_retention::remote(&asking, &view, &through, &account, ask)
                        })
                        .await
                        .map_err(|error| Failure::new(error.to_string()))?
                        .map(RemoteReply::ConversationRetention)
                    }
                    RemoteCall::Copies { ask } => {
                        // Answered for the network it came over alone, its
                        // owner asking, so still as it is done.
                        let (asking, through, owner) = (node.clone(), hub.clone(), caller.account.clone());
                        fastctx_platform::task::spawn_blocking(move || {
                            crate::assets::copies::asked(&asking, ask, Some((&through, &owner)))
                        })
                        .await
                        .map_err(|error| Failure::new(error.to_string()))?
                        .map(RemoteReply::Copies)
                        .map_err(Failure::not_run)
                    }
                    RemoteCall::UpdateWorld | RemoteCall::Updates { .. } => {
                        let update = match call {
                            RemoteCall::Updates { update } => Some(update),
                            _ => None,
                        };
                        let asker =
                            crate::updates::Asker { by: caller.account.clone(), hub: hub.clone(), scheduled_at: None };
                        Box::pin(crate::updates::submission::remote(&node, asker, update))
                            .await
                            .map(|state| RemoteReply::Update(Box::new(state)))
                    }
                    RemoteCall::Book { query } => crate::activity_book::answer_here(&node, Some(&acting), query)
                        .await
                        .map(|answer| RemoteReply::Book(Box::new(answer))),
                    RemoteCall::Checks => crate::checks::local(&node)
                        .await
                        .map(|checks| RemoteReply::Checks(Box::new(crate::checks::for_others(checks)))),
                    RemoteCall::Stats { after, seen } => {
                        // Where this machine's cards are reached is not told
                        // to a machine kept from linking with it directly.
                        let apart = kept_apart(&node, &hub, &caller.machine);
                        crate::stats::here(&node, after, seen).await.map(|mut stats| {
                            if apart {
                                for card in &mut stats.cards {
                                    card.addresses.clear();
                                }
                            }
                            RemoteReply::Stats(Box::new(stats))
                        })
                    }
                    RemoteCall::Inspect { .. } => Err(Failure::not_run(crate::retired::CLOSED)),
                    RemoteCall::MemoryRoom { bytes } => {
                        crate::memory_room::answer(&node, bytes).map(|bytes| RemoteReply::MemoryRoom { bytes })
                    }
                    RemoteCall::Topics { request } => match request.validate() {
                        Ok(()) => Ok(RemoteReply::Topics(node.topics.told(&request, crate::topics::WAITS).await)),
                        Err(reason) => Err(Failure::not_run(reason)),
                    },
                    RemoteCall::Interfaces if kept_apart(&node, &hub, &caller.machine) => Err(Failure::new(
                        "this machine's addresses are not told to a machine it does not link with directly",
                    )),
                    RemoteCall::Interfaces => {
                        crate::hub_arrival::interfaces().map(|addresses| RemoteReply::Interfaces { addresses })
                    }
                    RemoteCall::CopySend { from: path, to } => {
                        let accepted = crate::copy::accept(stream).await?;
                        let from = fastctx_types::copy::Place { machine: None, hub: None, path };
                        let result =
                            Box::pin(crate::copy::copy(&node, &acting, from, to)).await.map(RemoteReply::Copied);
                        drop(accepted);
                        result
                    }
                    RemoteCall::CopyFetch { from: path } => {
                        let stream = stream.ok_or_else(|| {
                            Failure::new("a copy comes with a data connection, and this one had none")
                        })?;
                        crate::copy::give(&node, &path, stream).await.map(RemoteReply::Copied)
                    }
                    RemoteCall::CopyReceive { to, manifest_bytes, manifest_sha256, resumes } => {
                        let stream = stream.ok_or_else(|| {
                            Failure::new("a copy comes with a data connection, and this one had none")
                        })?;
                        crate::copy::receive(&node, to, manifest_bytes, manifest_sha256, resumes, stream)
                            .await
                            .map(RemoteReply::Copied)
                    }
                    RemoteCall::AttachmentPlaces { target, preferred } => {
                        crate::attachments::destinations::places(&node, &from, &target, &acting, preferred.as_ref())
                            .map(RemoteReply::AttachmentPlaces)
                    }
                    RemoteCall::GivenAttachment { resident, id } => {
                        crate::attachments::requested::given(&node, &resident, &id).await.map(RemoteReply::Uploaded)
                    }
                    RemoteCall::TransferFile { transfer, opened } => {
                        let answer =
                            crate::attachments::transfers::run(&node, &link, &from, &asker.account, opened, *transfer)
                                .await?;
                        Ok(RemoteReply::Storage { answer: Box::new(answer) })
                    }
                    RemoteCall::StoreUpload { upload } => {
                        let stream = stream.ok_or_else(|| Failure::new("the upload has no data connection"))?;
                        crate::attachments::routing::receive(&node, &asker, *upload, stream)
                            .await
                            .map(crate::attachments::remote_reply)
                    }
                    RemoteCall::ReserveAttachment { origin, target, file, operation, composer } => {
                        let (sender, original) = match origin {
                            Some(origin) => {
                                crate::attachments::routing::storage(&node, &asker, &origin.original)?;
                                (origin.sender, Some(Box::new(origin.original)))
                            }
                            None => (from.clone(), None),
                        };
                        crate::attachments::check_project(&node, &acting, &target, &file).await?;
                        crate::attachments::sent::reserve(
                            &node, &sender, &from, &acting, target, file, operation, composer, original,
                        )
                        .await
                        .map(RemoteReply::Uploaded)
                    }
                    RemoteCall::CommitAttachment { attachment, preview, sender } => {
                        if let Some(key) = &attachment.original {
                            crate::attachments::routing::storage(&node, &asker, key)?;
                            if !link.view().same(&attachment.owner.machine, &from) {
                                return Err(Failure::refused("only the original holder can confirm a file"));
                            }
                        } else if sender.is_some() {
                            return Err(Failure::refused("this upload has no separate storage computer"));
                        }
                        crate::attachments::sent::commit(
                            &node,
                            sender.as_ref().unwrap_or(&from),
                            &acting,
                            attachment,
                            preview,
                        )
                        .await
                        .map(crate::attachments::remote_reply)
                    }
                    RemoteCall::Place { resident, attachment } => {
                        let stream = stream.ok_or_else(|| {
                            Failure::new("a file comes with a data connection, and this one had none")
                        })?;
                        crate::attachments::take_placed(&node, &from, resident, attachment, stream)
                            .await
                            .map(RemoteReply::Uploaded)
                    }
                    RemoteCall::Upload { target, file, composer, resumes } => {
                        crate::attachments::check_project(&node, &acting, &target, &file).await?;
                        let stream = stream.ok_or_else(|| Failure::new("an upload requires its data connection"))?;
                        crate::attachments::receive(&node, &from, &acting, target, file, composer, resumes, stream)
                            .await
                            .map(crate::attachments::remote_reply)
                    }
                }
            })),
        ))
    }

    fn letter(
        &self,
        caller: Caller,
        purpose: Purpose,
        id: LetterId,
        letter: Letter,
    ) -> BoxFuture<io::Result<Result<(), String>>> {
        let from = caller.machine.clone();
        let received = caller.received.clone();
        let node = self.node.upgrade();
        let hub = self.hub.clone();
        let taking = async move {
            let Some(node) = node else {
                return Err(io::Error::other("the node is stopping"));
            };
            let _answering = node.handoff.call().ok_or_else(|| io::Error::other("the node is handing over"))?;
            let original = match &letter {
                Letter::Fragment { id, .. } => id.as_str(),
                _ => id.as_str(),
            };
            let identity = crate::letters::Identity::new(&node, caller.key, original, &caller.names);
            let handoff = crate::letters::Handoff::begin(&node, &identity).await;
            let finished = handoff.finished().await?;
            let (letter, completion) = match letter {
                Letter::Fragment { index, total, text, .. } => {
                    match crate::letters::receive(&node, &identity, index, total, &text)? {
                        Ok(Some((letter, completion))) => (letter, Some(completion)),
                        Ok(None) => return Ok(Ok(())),
                        Err(reason) => return Ok(Err(reason)),
                    }
                }
                letter => (letter, None),
            };
            if finished {
                if let Some(completion) = completion {
                    completion.finish()?;
                }
                return Ok(Ok(()));
            }
            if let Err(refused) = crate::admission::letters::admit(&node, &hub, &caller, purpose, &letter) {
                if let Letter::Control { command } = &letter {
                    let failure = crate::control_letters::admit(&node, &hub, &caller, command)
                        .err()
                        .unwrap_or_else(|| Failure::refused(refused.clone()));
                    if !crate::obligations::permanent(&failure) {
                        return Err(io::Error::other(failure.message));
                    }
                    crate::control_letters::keep(&node, &hub, &caller, &identity, *command.clone(), Some(failure))?;
                    handoff.finish(received.as_ref()).await?;
                    if let Some(completion) = completion {
                        completion.finish()?;
                    }
                    return Ok(Ok(()));
                }
                return Ok(Err(refused));
            }
            let delivery_id = match &letter {
                Letter::Speak { to, .. } | Letter::Notice { to, .. } => {
                    identity.delivery(&node.world.conversation(to))?
                }
                _ => identity.id.clone(),
            };
            let mut recorded = false;
            let result = async {
                match letter {
                    Letter::ControlResult { request, result } => {
                        crate::control_posts::receive(&node, &hub, &caller, &request, result)
                    }
                    Letter::Control { command } => {
                        crate::control_letters::keep(&node, &hub, &caller, &identity, *command, None)?;
                        Ok(Ok(()))
                    }
                    Letter::Fragment { .. } => unreachable!("nested fragments are rejected"),
                    Letter::JobFacts { to, update } => {
                        let sender = crate::job_assets::remote::Sender::of(&node, &hub, &caller);
                        let stamp = handoff.stamp(received.as_ref());
                        crate::run_facts::receive(&node, to, *update, sender, stamp).await?;
                        recorded = true;
                        Ok(Ok(()))
                    }
                    Letter::Notice { to, notice } => {
                        let mut notice = *notice;
                        if matches!(notice, Notice::JobEnded { .. }) {
                            let (working, resident, hub, from) = (node.clone(), to.clone(), hub.clone(), from.clone());
                            let computer = identity.with_id(&node, "").id;
                            notice = fastctx_platform::task::spawn_blocking(move || -> io::Result<_> {
                                if let Notice::JobEnded { job, machine, scratch, .. } = &notice {
                                    if !scratch.is_empty() {
                                        let link = working.link_of(&hub).ok_or_else(|| {
                                            io::Error::other("the sending hub is no longer connected")
                                        })?;
                                        crate::scratch::observed(
                                            &working,
                                            &resident,
                                            &working.written(&link, &from),
                                            scratch,
                                        )?;
                                    }
                                    crate::here::ended_elsewhere(&working, &resident, machine, job, &computer)?;
                                }
                                Ok(notice)
                            })
                            .await
                            .map_err(io::Error::other)??;
                        }
                        let owed = if notice.owes_no_answer() { Owed::Nobody } else { Owed::Working };
                        let delivery = Delivery { id: delivery_id, at: Timestamp::now(), notice };
                        if crate::on_delivery::park_from(&node, &to, &delivery, Some(&identity))? {
                            return Ok(Ok(()));
                        }
                        crate::received::keep(&node, &to, delivery, owed)?;
                        Ok(Ok(()))
                    }
                    Letter::Speak { to, from: speaker, text, .. } => {
                        let address = Address { machine: from, resident: speaker };
                        node.residents.set_departed(&node.world, &address, false, Some((hub.as_str(), &identity)))?;
                        let notice = Notice::Words {
                            from: Speaker::Resident { address: address.clone() },
                            text,
                            goal_report: None,
                            goal_question: None,
                            told: None,
                        };
                        let delivery = Delivery { id: delivery_id, at: Timestamp::now(), notice };
                        crate::received::keep(&node, &to, delivery, Owed::Speaker(address))?;
                        Ok(Ok(()))
                    }
                    Letter::Left { resident } => {
                        crate::colleagues::departed(
                            &node,
                            Address { machine: from, resident },
                            (hub.as_str(), &identity),
                        )?;
                        Ok(Ok(()))
                    }
                    // Its resident's work stops for good: kept before the
                    // letter is taken, stopped here after.
                    Letter::SourceStopped { resident, source } => {
                        match crate::risk::source_stopped(&node, Address { machine: from, resident }, source).await {
                            Ok(()) => Ok(Ok(())),
                            Err(failure) => Err(io::Error::other(failure.message)),
                        }
                    }
                }
            }
            .await;
            if matches!(result, Ok(Ok(()))) {
                if !recorded {
                    handoff.finish(received.as_ref()).await?;
                }
                if let Some(completion) = completion {
                    completion.finish()?;
                }
            }
            result
        };
        // Taking a letter reaches records that may still be moving in, which
        // only a blocking thread may wait for; its asynchronous parts run there too.
        Box::pin(async move {
            let runtime = tokio::runtime::Handle::current();
            fastctx_platform::task::spawn_blocking(move || runtime.block_on(Box::pin(taking)))
                .await
                .map_err(io::Error::other)?
        })
    }

    fn history_changed(&self, town: fastctx_types::access::TownId, name: String, version: u64) {
        if let Some(node) = self.node.upgrade() {
            crate::replicas::updates::schedule(
                &node,
                &self.hub,
                crate::replicas::updates::Change::History { town: town.clone(), name, version },
            );
            crate::context::invalidations::history_at(&node, &self.hub, &town);
            node.memory_changed();
        }
    }
    fn replicas_changed(&self) {
        if let Some(node) = self.node.upgrade() {
            crate::replicas::updates::schedule(
                &node,
                &self.hub,
                crate::replicas::updates::Change::All("replicas_changed"),
            );
            crate::context::invalidations::hub(&node, &self.hub);
            node.memory_changed();
        }
    }

    fn ledger_changed(&self, town: Option<fastctx_types::access::TownId>) {
        let Some(node) = self.node.upgrade() else { return };
        crate::ledger::syncing::changed(&node, &self.hub, town.clone());
        crate::replicas::updates::schedule(
            &node,
            &self.hub,
            town.map_or(
                crate::replicas::updates::Change::All("ledger_changed"),
                crate::replicas::updates::Change::Project,
            ),
        );
    }

    fn renamed(&self, from: &MachineName, to: &MachineName) {
        if let Some(node) = self.node.upgrade() {
            follow_rename(&node, &self.hub, from, to);
        }
    }

    /// A network dissolved is left here as well: the computer is on it no
    /// more, whoever made it (`world-network.md`, 解散网络).
    fn place_ended(&self, dissolved: bool, then: Option<fastctx_types::uninstall::Then>) {
        let Some(node) = self.node.upgrade() else { return };
        crate::replicas::cleanup::schedule(&node);
        let hub = self.hub.clone();
        if let Err(error) = crate::mcp::store::leave(&node, &hub) {
            node.log.line(format_args!("removing MCP commands after leaving the network: {error}"));
        }
        node.views_changed();
        if dissolved {
            fastctx_platform::task::spawn(async move {
                if let Err(failure) = left_dissolved(&node, &hub).await {
                    node.log.line(format_args!("leaving the dissolved network: {failure}"));
                }
            });
            return;
        }
        // Removed from the network: what it had here goes as on leaving it
        // (the user, 2026-11-12); the membership stays until a new login
        // takes this place again.
        fastctx_platform::task::spawn(async move {
            {
                let _one = memberships().lock().await;
                if !node.link_of(&hub).is_some_and(|link| link.membership_active()) {
                    crate::assets::membership::left(&node, &hub, node.link_of(&hub).as_deref()).await;
                }
            }
            let Some(then) = then else { return };
            let Some(membership) = node.link_of(&hub).map(|link| link.dir().to_path_buf()) else { return };
            crate::removed::uninstall(&node, &membership, then).await
        });
    }

    /// Connected again: a hub that calls this computer otherwise than the
    /// others, as one away when another renamed it, is asked to follow.
    fn assets_pushed(&self, push: fastctx_types::assets::Push) {
        if let Some(node) = self.node.upgrade() {
            crate::assets::pushed(&node, &self.hub, push);
        }
    }

    fn connected(&self) {
        let Some(node) = self.node.upgrade() else { return };
        node.views_changed();
        crate::history::import::schedule(&node);
        crate::context::invalidations::reconnected(&node, &self.hub);
        node.skill_index.invalidate(&self.hub, None);
        crate::placement::copies::refresh(&node, &self.hub);
        crate::skills::copies::refresh(&node, &self.hub);
        crate::assets::wake(&node, &self.hub, "connected");
        crate::attachments::releases::wake();
        crate::attachments::cleanup::reconnect();
        let Some(link) = node.link_of(&self.hub) else { return };
        // A previous cleanup may have failed after consuming this same view.
        crate::directory_changes::cleanup(&node, &link);
        fastctx_platform::task::spawn(async move { same_name(&node, &link).await });
    }

    /// Someone may have logged in to an account this computer is logged in
    /// to: its user is told who, from the views before and after.
    fn account_record_changed(&self, change: &fastctx_types::account_records::Changed) {
        crate::timeline::records_known::saw(&change.metadata.kind, &change.metadata.key, change.metadata.version);
        if let Some(node) = self.node.upgrade() {
            match change.metadata.kind.as_str() {
                fastctx_types::storage::KIND => crate::assets::wake(&node, &self.hub, "storage_preferences"),
                fastctx_types::storage::FILE_KIND => crate::attachments::cleanup::changed(&node, &self.hub, change),
                fastctx_types::owned_records::KIND => crate::replicas::updates::schedule(
                    &node,
                    &self.hub,
                    if change.metadata.deleted {
                        crate::replicas::updates::Change::All("conversation_record")
                    } else {
                        crate::replicas::updates::Change::Record(change.clone())
                    },
                ),
                fastctx_types::history::RECORD_KIND | fastctx_types::plan::KIND => crate::replicas::updates::schedule(
                    &node,
                    &self.hub,
                    crate::replicas::updates::Change::Record(change.clone()),
                ),
                _ => {}
            }

            if matches!(
                change.metadata.kind.as_str(),
                fastctx_types::history::RECORD_KIND | fastctx_types::owned_records::KIND
            ) {
                node.memory_changed();
            }
            // A folder named as a source is looked at once it is named.
            if change.metadata.kind == fastctx_types::skill_sources::SETTINGS_KIND {
                crate::skills::sources::poke(&node);
            }
            crate::context::invalidations::record(&node, &self.hub, change);
            crate::placement::copies::changed(&node, &self.hub, change);
        }
        if let Some(node) = self.node.upgrade() {
            crate::plan_reads::changed(&node, &self.hub, change);
            crate::skills::copies::changed(&node, &self.hub, change);
        }
    }

    fn presence_changed(&self) {
        if let Some(node) = self.node.upgrade() {
            node.tools_changed(None);
            node.shown_changed();
            if let Some(link) = node.link_of(&self.hub) {
                node.desktop.directory(&node, &self.hub, &link);
                crate::elsewhere::view_changed(&node, &link);
            }
        }
    }

    /// A machine's numbers alone moved: the answers kept of it hear it, and
    /// so does an interface showing it; no way, tool or right moved.
    fn numbers_changed(&self) {
        if let Some(node) = self.node.upgrade() {
            if let Some(link) = node.link_of(&self.hub) {
                crate::elsewhere::view_changed(&node, &link);
            }
            node.shown_changed();
        }
    }

    fn directory_changed(&self) {
        let Some(node) = self.node.upgrade() else { return };
        let Some(link) = node.link_of(&self.hub) else { return };
        node.desktop.directory(&node, &self.hub, &link);
        crate::elsewhere::directory_changed(&node, &link);
        // An account made again is seen so before anything is asked here
        // for it (`incarnations`).
        node.incarnations.saw(&node, &self.hub, &link.view().directory);
        // Who came in, and the MCP commands given up, are kept on disk.
        let effects = self.changes.changed(link.view());
        let swept = effects.records;
        if effects.holdings {
            crate::assets::directory_changed(&node, &self.hub, effects.sharing_changed);
        }
        let (keeping, hub) = (node.clone(), self.hub.clone());
        fastctx_platform::task::spawn_blocking(move || {
            // Who came in is written after the World was told the directory
            // changed: it is told again where anyone did.
            if crate::admitted::notice(&keeping, &hub) {
                keeping.shown_changed();
            }
            if swept && let Err(error) = crate::timeline::last_page::prune(&keeping, &hub) {
                keeping.log.line(format_args!("pruning cached timeline pages: {error}"));
            }
            if swept && let Err(error) = crate::mcp::store::sweep(&keeping, &hub) {
                keeping.log.line(format_args!("collecting removed MCP commands: {error}"));
            }
        });
        node.tools_changed(None);
        node.shown_changed();
        // The account's profile comes with the view: its files follow.
        crate::profile::files::poke(&node);
        if !swept {
            return;
        }
        crate::hub_arrival::check(&node, &self.hub);
        node.views_changed();
        self.changes.reconcile(&node, link);
    }

    fn ways_changed(&self) {
        if let Some(node) = self.node.upgrade() {
            node.ways_changed();
            node.shown_changed();
        }
    }

    fn afoot_changed(&self) {
        if let Some(node) = self.node.upgrade() {
            node.shown_changed();
        }
    }

    fn versions_changed(&self) {
        if let Some(node) = self.node.upgrade() {
            crate::updates::heard(&node);
        }
    }

    fn retain_package(&self, version: &str) -> Box<dyn Send + Sync> {
        match self.node.upgrade() {
            Some(node) => Box::new(crate::updates::retain_package(&node, version)),
            None => Box::new(()),
        }
    }

    fn relay(
        &self,
        fetch: fastctx_types::update::Fetch,
        progress: tokio::sync::watch::Sender<fastctx_types::update::PackageProgress>,
    ) -> fastctx_net::link::BoxFuture<Result<std::path::PathBuf, String>> {
        let node = self.node.upgrade();
        Box::pin(async move {
            match node {
                Some(node) => crate::updates::relay(&node, fetch, progress).await,
                None => Err("the node is stopping".to_string()),
            }
        })
    }

    fn forget(
        &self,
        forgetting: fastctx_net::wire::Forgetting,
    ) -> fastctx_net::link::BoxFuture<fastctx_net::wire::Forgot> {
        let (node, hub) = (self.node.upgrade(), self.hub.clone());
        Box::pin(async move {
            match node {
                Some(node) => crate::forget::told(&node, &hub, forgetting).await,
                None => fastctx_net::wire::Forgot::Failed { reason: "the node is stopping".to_string() },
            }
        })
    }

    fn forget_account(
        &self,
        forgetting: fastctx_net::wire::AccountForgetting,
    ) -> fastctx_net::link::BoxFuture<fastctx_net::wire::Forgot> {
        let (node, hub) = (self.node.upgrade(), self.hub.clone());
        Box::pin(async move {
            let Some(node) = node else {
                return fastctx_net::wire::Forgot::Failed { reason: "the node is stopping".to_string() };
            };
            let sealing = node.clone();
            let sealed = fastctx_platform::task::spawn_blocking(move || {
                crate::activity_book::seal_account(&sealing, &hub, &forgetting.account, forgetting.at)
            })
            .await;
            match sealed {
                Ok(Ok(())) => fastctx_net::wire::Forgot::Done,
                Ok(Err(error)) => fastctx_net::wire::Forgot::Failed { reason: error.to_string() },
                Err(error) => fastctx_net::wire::Forgot::Failed { reason: error.to_string() },
            }
        })
    }

    fn purges(&self) -> bool {
        true
    }

    fn purge(&self, purging: fastctx_net::wire::Purging) -> fastctx_net::link::BoxFuture<fastctx_net::wire::Purged> {
        let (node, hub) = (self.node.upgrade(), self.hub.clone());
        Box::pin(async move {
            match node {
                Some(node) => crate::purges::told(&node, &hub, purging).await,
                None => fastctx_net::wire::Purged::Failed { reason: "the node is stopping".to_string() },
            }
        })
    }

    fn open_ports(&self, ports: &std::collections::BTreeSet<u16>) -> Result<fastctx_net::wire::Firewall, String> {
        crate::firewall::open(&self.hub, ports)
    }

    fn log(&self, line: String) {
        if let Some(node) = self.node.upgrade() {
            node.log.line(line);
        }
    }
}

/// The machines a session working for `acting` may work on, each as it is
/// written here: its name, or `name.hub` where another hub this computer is
/// on has a different computer of that name. A computer on several hubs is
/// one machine. One whose agents alone assist it is not among them. With
/// them, those their owners put in groups, group by group, this machine
/// among them where the session works on it: a group of an owner the session
/// does not work for is named with the owner (`bo's lab A`), so two owners'
/// groups of one name stay apart.
pub fn grouped_machines(
    node: &Node,
    acting: &Acting,
    here_too: bool,
) -> (MachineName, Vec<String>, Vec<fastctx_types::world::MachineGroup>) {
    let here = node.machine();
    let mut others: Vec<String> = Vec::new();
    let mut groups: Vec<fastctx_types::world::MachineGroup> = Vec::new();
    let mut keys = Vec::new();
    for link in node.links() {
        let Some(view) = link.last_view() else { continue };
        let accounts = node.accounts_on(&link, acting);
        let mut put = |machine: &fastctx_net::directory::Member, written: &str| {
            if let (Some(group), Some(owner)) = (&machine.group, &machine.home) {
                let name = if accounts.contains(owner) { group.clone() } else { format!("{owner}'s {group}") };
                match groups.iter_mut().find(|known| known.name == name) {
                    Some(known) => known.machines.push(written.to_string()),
                    None => {
                        groups.push(fastctx_types::world::MachineGroup { name, machines: vec![written.to_string()] })
                    }
                }
            }
        };
        for machine in view.machines() {
            if keys.contains(&machine.key) {
                continue;
            }
            // This machine is in its group too, where the session's shell
            // is on it.
            if view.is_me(&machine.name) {
                if here_too {
                    keys.push(machine.key);
                    put(machine, here.as_str());
                }
                continue;
            }
            if view.account_for(&accounts, &view.me, &machine.name, Purpose::Hands).is_some() {
                keys.push(machine.key);
                let written = node.written(&link, &machine.name).to_string();
                put(machine, &written);
                others.push(written);
            }
        }
    }
    others.sort();
    groups.sort_by(|a, b| a.name.cmp(&b.name));
    for group in &mut groups {
        group.machines.sort();
    }
    (here, others, groups)
}

/// Whether `caller` is a machine kept from linking with this one directly on
/// `hub` (`Assist::direct`): it is not told where this machine is reached.
fn kept_apart(node: &Node, hub: &HubId, caller: &MachineName) -> bool {
    node.link_of(hub).is_some_and(|link| {
        let view = link.view();
        view.me()
            .zip(view.member(caller))
            .is_some_and(|(mine, theirs)| view.directory.direct_withheld(mine, theirs, jiff::Timestamp::now()))
    })
}
