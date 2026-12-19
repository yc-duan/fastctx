//! What each other machine said of itself (`RemoteCall::Facts`), kept here
//! for interfaces: asked once each time a machine connects anew, and again
//! a while after it could not answer, and kept on disk beside the hub's
//! records so an interface opened later shows it at once, without asking
//! (`world-network.md`, 近况).

use fastctx_platform::sync::Mutex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use fastctx_net::directory::Member;
use fastctx_net::link::{CallFailure, Link, Way};
use fastctx_net::sign::PublicKey;
use fastctx_types::access::{HubId, Purpose};
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::world::MachineFacts;
use fastctx_types::{AccountName, MachineName};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::Node;

const FILE: &str = "machine-facts.json";

/// How soon a machine that could not say what it is like is asked again.
const AGAIN: jiff::SignedDuration = jiff::SignedDuration::from_secs(30);

pub(crate) struct Facts {
    kept: Mutex<HashMap<HubId, BTreeMap<MachineName, Kept>>>,
    asking: Mutex<HashSet<(HubId, MachineName)>>,
    current: Mutex<HashMap<(HubId, MachineName), Declaration>>,
    /// The askings behind a listing that may go at once: a network of
    /// hundreds is asked a few dozen at a time (codex-580b4d87).
    turns: Arc<tokio::sync::Semaphore>,
}

impl Default for Facts {
    fn default() -> Self {
        Self {
            kept: Mutex::default(),
            asking: Mutex::default(),
            current: Mutex::default(),
            turns: Arc::new(tokio::sync::Semaphore::new(32)),
        }
    }
}

struct Declaration {
    key: PublicKey,
    way: Way,
    facts: MachineFacts,
}

fn connection(link: &Link, machine: &MachineName) -> Option<(PublicKey, Way)> {
    if !link.view_current() {
        return None;
    }
    let view = link.view();
    let member = view.member(machine)?;
    let way = link.way_to(&member.name)?;
    if matches!(way, Way::Hub { since: None, .. }) {
        return None;
    }
    Some((member.key, way))
}

fn remember(node: &Node, link: &Link, machine: &MachineName, before: Option<(PublicKey, Way)>, facts: &MachineFacts) {
    let Some((key, way)) = before.filter(|before| connection(link, machine).as_ref() == Some(before)) else {
        return;
    };
    let mut current = node.facts.current.lock();
    let index = (link.membership().id.clone(), machine.clone());
    if current.len() >= 4096
        && !current.contains_key(&index)
        && let Some(old) = current.keys().next().cloned()
    {
        current.remove(&old);
    }
    current.insert(index, Declaration { key, way, facts: facts.clone() });
}

/// Reuses capabilities heard on this connection; older cached display facts
/// do not decide which calls the peer can decode.
pub(crate) async fn declared(
    node: &Node,
    link: &Link,
    machine: &MachineName,
    account: &AccountName,
) -> Result<fastctx_types::remote::RemoteResult, CallFailure> {
    let before = connection(link, machine);
    if let Some((key, way)) = &before {
        let index = (link.membership().id.clone(), machine.clone());
        let current = node.facts.current.lock();
        if let Some(declaration) = current.get(&index)
            && declaration.key == *key
            && declaration.way == *way
        {
            return Ok(Ok(RemoteReply::Facts(declaration.facts.clone())));
        }
    }
    let answer = link.call(machine, account, Purpose::Look, RemoteCall::Facts).await?;
    if let Ok(RemoteReply::Facts(facts)) = &answer {
        remember(node, link, machine, before, facts);
    }
    Ok(answer)
}

/// What a machine said of itself, and when it had connected then.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    since: Option<Timestamp>,
    facts: Result<MachineFacts, String>,
    /// When asking it last failed: what it said before, or why it could
    /// not say, is not taken for what it says on this connection, and it
    /// is asked again a while after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failed: Option<Timestamp>,
}

/// What `member` of `link`'s hub said of itself, as kept here. When it is
/// online and has connected since, it is asked again for `account`, and
/// whoever shows the World is told once it answers.
pub(crate) fn of(
    node: &Arc<Node>,
    link: &Arc<Link>,
    member: &Member,
    account: Option<AccountName>,
) -> Result<MachineFacts, String> {
    let hub = link.membership().id.clone();
    let kept = {
        let mut kept = node.facts.kept.lock();
        let machines = kept.entry(hub.clone()).or_insert_with(|| read(node, &hub));
        machines.get(&member.name).cloned()
    };
    let current = kept.as_ref().is_some_and(|kept| kept.since == member.since && kept.failed.is_none());
    let resting = kept
        .as_ref()
        .and_then(|kept| kept.failed)
        .is_some_and(|failed| Timestamp::now().duration_since(failed) < AGAIN);
    if member.online
        && !current
        && !resting
        && let Some(account) = account
        && node.facts.asking.lock().insert((hub.clone(), member.name.clone()))
    {
        ask(node, link, hub, member.name.clone(), member.since, account, kept.as_ref().map(|kept| kept.facts.clone()));
    }
    match kept {
        Some(kept) => kept.facts,
        None if member.online => Err("it has not said yet".to_string()),
        None => Err("it is offline".to_string()),
    }
}

fn ask(
    node: &Arc<Node>,
    link: &Arc<Link>,
    hub: HubId,
    name: MachineName,
    since: Option<Timestamp>,
    account: AccountName,
    before: Option<Result<MachineFacts, String>>,
) {
    let (node, link, turns) = (node.clone(), link.clone(), node.facts.turns.clone());
    fastctx_platform::task::spawn(async move {
        let _turn = turns.acquire_owned().await;
        let answer = match declared(&node, &link, &name, &account).await {
            Ok(Ok(RemoteReply::Facts(facts))) => Ok(facts),
            Ok(Ok(_)) => Err("it answered something else".to_string()),
            Ok(Err(failure)) => Err(failure.message),
            Err(failure) => Err(failure.to_string()),
        };
        // What it said before stands when it could not say it again, until
        // it is asked again a while after.
        let failed = answer.is_err().then(Timestamp::now);
        let facts = match (answer, before) {
            (Err(_), Some(Ok(facts))) => Ok(facts),
            (answer, _) => answer,
        };
        {
            let mut kept = node.facts.kept.lock();
            let machines = kept.entry(hub.clone()).or_default();
            machines.insert(name.clone(), Kept { since, facts, failed });
            write(&node, &hub, machines);
        }
        node.facts.asking.lock().remove(&(hub, name));
        node.shown_changed();
    });
}

fn read(node: &Node, hub: &HubId) -> BTreeMap<MachineName, Kept> {
    let path = crate::world::hub_dir(&node.world, hub).join(FILE);
    match fastctx_platform::disk::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            node.log.line(format_args!("reading {}: {error}; the machines are asked again", path.display()));
            BTreeMap::new()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(error) => {
            node.log.line(format_args!("reading {}: {error}; the machines are asked again", path.display()));
            BTreeMap::new()
        }
    }
}

fn write(node: &Node, hub: &HubId, machines: &BTreeMap<MachineName, Kept>) {
    let path = crate::world::hub_dir(&node.world, hub).join(FILE);
    let written = serde_json::to_vec(machines)
        .map_err(std::io::Error::other)
        .and_then(|bytes| fastctx_platform::publish(&path, &bytes, fastctx_platform::Permissions::Private));
    if let Err(error) = written {
        node.log.line(format_args!("keeping what the machines said of themselves in {}: {error}", path.display()));
    }
}

/// Reads the last declaration without starting a network query.
pub(crate) fn cached(node: &Node, destination: &fastctx_types::access::Written) -> Option<MachineFacts> {
    for link in node.locate(destination).ok()? {
        let view = link.view();
        let name = view.member(&destination.name).map(|member| &member.name).unwrap_or(&destination.name);
        let hub = &link.membership().id;
        let mut kept = node.facts.kept.lock();
        let machines = kept.entry(hub.clone()).or_insert_with(|| read(node, hub));
        if let Some(Ok(facts)) = machines.get(name).map(|kept| &kept.facts) {
            return Some(facts.clone());
        }
    }
    None
}

/// A capability declaration wins over a version hint. Unknown peers use
/// their older call format; delivery never waits for a Facts preflight.
pub(crate) fn control_letters(node: &Node, destination: &fastctx_types::access::Written) -> bool {
    if let Some(facts) = cached(node, destination) {
        return facts.control_letters;
    }
    reported_at_least(node, destination, "1.0.1-beta.12")
}

pub(crate) fn run_stops(node: &Node, destination: &fastctx_types::access::Written) -> bool {
    if let Some(facts) = cached(node, destination) {
        return facts.run_stops;
    }
    reported_at_least(node, destination, "1.0.1-beta.12")
}

/// Absence of a declaration during startup is not a legacy declaration:
/// a consumption receipt may be the only proof that settles a remote job.
pub(crate) fn completion_receipts(node: &Node, destination: &fastctx_types::access::Written) -> Option<bool> {
    if let Some(facts) = cached(node, destination) {
        return Some(facts.completion_receipts);
    }
    version_hint(node, destination, "1.0.1-beta.11")
}

fn reported_at_least(node: &Node, destination: &fastctx_types::access::Written, minimum: &str) -> bool {
    version_hint(node, destination, minimum).unwrap_or(false)
}

fn version_hint(node: &Node, destination: &fastctx_types::access::Written, minimum: &str) -> Option<bool> {
    let minimum = fastctx_types::update::release(minimum).expect("release version");
    let mut legacy = None;
    for link in node.locate(destination).ok()? {
        let view = link.view();
        let name = view.member(&destination.name).map(|member| &member.name).unwrap_or(&destination.name);
        if let Some(version) = link
            .versions()
            .and_then(|versions| versions.machines.get(name).cloned())
            .and_then(|running| fastctx_types::update::release(&running.kernel))
        {
            if version >= minimum {
                return Some(true);
            }
            legacy = Some(false);
        }
    }
    legacy
}
