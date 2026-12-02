//! The work a sealed conversation set going stops for good (`agent-pause-
//! risk-control`, 强停): the commands it started here, its Claude Code
//! background process once its archive is whole, and every colleague it
//! asked, here and on other machines, and theirs in turn. A colleague so
//! stopped is marked in its own records and takes nothing new again, by the
//! gate a sealed conversation takes nothing by (`Residents::active`); it is
//! neither sealed nor archived, and may be deleted. What it would ask for of
//! this machine later, a colleague or a command, is refused as asked.
//!
//! Each conversation whose work stops, here or elsewhere, is kept by its
//! address, memory first, the sidecar and the ledger after, until all it
//! stops here was stopped and the other machines told: every machine of each
//! network, told by a durable letter that it left (`Letter::Left`, which every
//! release reads and which only puts its colleagues to sleep once their turns
//! end), and, unless it is known to be of a release before, that its work
//! stops (`Letter::SourceStopped`), which a release before sets aside. What
//! came of each is kept in the ledger.

use super::Risk;
use crate::Node;
use fastctx_types::access::Written;
use fastctx_types::ipc::Failure;
use fastctx_types::remote::Letter;
use fastctx_types::residents::Origin;
use fastctx_types::{Address, ResidentId};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

/// A conversation whose work stops for good, here or elsewhere.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Stopping {
    pub(crate) address: Address,
    /// The sealed conversation at the root of its askers.
    pub(crate) source: Address,
    pub(crate) at: jiff::Timestamp,
    /// Whether all it stops here was stopped, and the other machines told.
    #[serde(default)]
    pub(crate) done: bool,
}

/// What came of stopping one thing.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Outcome {
    /// What it was: commands, a turn, a process, a machine told.
    pub(crate) what: String,
    /// Which: a conversation, a machine.
    pub(crate) of: String,
    pub(crate) came: String,
    pub(crate) at: jiff::Timestamp,
}

impl Outcome {
    fn of(what: &str, of: impl std::fmt::Display, came: impl Into<String>) -> Self {
        Self { what: what.to_string(), of: of.to_string(), came: came.into(), at: jiff::Timestamp::now() }
    }
}

/// What a conversation's work is kept under.
pub(crate) fn key(address: &Address) -> String {
    format!("{}/{}", address.machine, address.resident)
}

/// How long stopping a sealed conversation's process waits for its archive.
const ARCHIVE_AWAITED: Duration = Duration::from_secs(120);

impl Risk {
    /// Whether the work of `address` stopped for good: what it asks for is
    /// not done.
    pub(crate) fn stopped_source(&self, address: &Address) -> bool {
        self.view().stopped.contains_key(&key(address))
    }

    /// Keeps that the work of `address` stops, for the sealed `source`: in
    /// memory, then the sidecar, then the ledger. How it stands.
    async fn stopping(&self, node: &Arc<Node>, address: &Address, source: &Address) -> Result<Stopping, Failure> {
        let _changing = self.changing.lock().await;
        if let Some(kept) = self.view().stopped.get(&key(address)) {
            return Ok(kept.clone());
        }
        let stopping =
            Stopping { address: address.clone(), source: source.clone(), at: jiff::Timestamp::now(), done: false };
        self.apply(|view| {
            view.stopped.insert(key(address), stopping.clone());
        });
        self.publish(&node.world).await?;
        let (world, kept) = (node.world.clone(), stopping.clone());
        fastctx_platform::task::blocking(move || super::ledger::stopping(&world, &kept))
            .await
            .map_err(|error| Failure::new(format!("keeping that {address}'s work stops: {error}")))?;
        Ok(stopping)
    }

    /// Keeps that all the work of `address` stops here was stopped and the
    /// other machines told, with what came of each.
    async fn stopped_all(&self, node: &Arc<Node>, address: &Address, outcomes: Vec<Outcome>) -> Result<(), Failure> {
        let _changing = self.changing.lock().await;
        let Some(mut stopping) = self.view().stopped.get(&key(address)).cloned() else { return Ok(()) };
        stopping.done = true;
        let (world, kept) = (node.world.clone(), stopping.clone());
        fastctx_platform::task::blocking(move || {
            super::ledger::stops(&world, &kept, &outcomes)?;
            super::ledger::stopping(&world, &kept)
        })
        .await
        .map_err(|error| Failure::new(format!("keeping what came of stopping {address}'s work: {error}")))?;
        self.apply(|view| {
            view.stopped.insert(key(address), stopping);
        });
        self.publish(&node.world).await
    }
}

/// The longest stopping work that could not all be stopped waits to try
/// again.
const AGAIN_AT_MOST: Duration = Duration::from_secs(300);

/// Stops the work the sealed conversation `resident` set going, here and
/// elsewhere.
pub(super) fn begin(node: &Arc<Node>, resident: &ResidentId) {
    let address = Address { machine: node.machine(), resident: resident.clone() };
    keep_stopping(node, address.clone(), address);
}

/// Stops the work of `address` for `source` until all of it was, trying
/// again a while after where some could not be, and made again should it
/// stop on a fault.
fn keep_stopping(node: &Arc<Node>, address: Address, source: Address) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (node, address, source) = (node.clone(), address.clone(), source.clone());
        async move {
            let mut wait = Duration::from_secs(10);
            while let Err(failure) = Box::pin(stop(&node, address.clone(), source.clone())).await {
                node.log.line(format_args!(
                    "stopping the work of {address}: {}; tried again in {} s",
                    failure.message,
                    wait.as_secs()
                ));
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(AGAIN_AT_MOST);
            }
        }
    });
}

/// Stops again, at start, what was being stopped when the node stopped: the
/// work of each sealed conversation here is stopped by its seal's own
/// following (`begin`).
pub(super) async fn resume(node: &Arc<Node>) {
    let undone: Vec<Stopping> = node
        .risk
        .view()
        .stopped
        .values()
        .filter(|stopping| {
            let sealed_here = node.is_me(&stopping.address.machine)
                && node.residents.sealed(&stopping.address.resident).is_some();
            !stopping.done && !sealed_here
        })
        .cloned()
        .collect();
    for stopping in undone {
        keep_stopping(node, stopping.address, stopping.source);
    }
}

/// The machine `from` told that the work of its resident `resident` stops
/// for good, for the sealed `source`: kept first, then stopped here.
pub(crate) async fn told(node: &Arc<Node>, address: Address, source: Address) -> Result<(), Failure> {
    let stopping = node.risk.stopping(node, &address, &source).await?;
    if !stopping.done {
        keep_stopping(node, address, source);
    }
    Ok(())
}

/// Stops the work of `address` here, for the sealed `source`: its commands,
/// the colleagues it asked here and theirs in turn, and, where it lives here,
/// its own process if it is the sealed one, and every other machine told.
async fn stop(node: &Arc<Node>, address: Address, source: Address) -> Result<(), Failure> {
    let stopping = node.risk.stopping(node, &address, &source).await?;
    if stopping.done {
        return Ok(());
    }
    let mut outcomes = Vec::new();
    let why = format!("the conversation {source} it works for was sealed");
    match crate::forget::stop_jobs_as(node, &address, &why).await {
        Ok(0) => {}
        Ok(stopped) => outcomes.push(Outcome::of("commands", &address, format!("{stopped} stopped"))),
        Err(error) => outcomes.push(Outcome::of("commands", &address, format!("not stopped: {error}"))),
    }
    let here = node.is_me(&address.machine);
    if here && node.residents.sealed(&address.resident).is_some() {
        outcomes.push(process(node, &address.resident).await);
    }
    for colleague in colleagues_here(node, &address) {
        let how = fastctx_types::risk::Stopped { at: jiff::Timestamp::now(), source: Some(source.clone()) };
        if node.residents.mark_stopped(&colleague, &how) {
            // Its hold is published for good with every other, what waits
            // for it is refused, and it says it stopped.
            node.risk.changed.send_modify(|count| *count += 1);
            node.risk.sweep_again(&colleague);
            crate::timeline::described(node, &colleague);
        }
        let (world, id) = (node.world.clone(), colleague.clone());
        let written =
            fastctx_platform::task::blocking(move || crate::residents::write_stopped(&world.conversation(&id), &how))
                .await;
        if let Err(error) = written {
            node.log.line(format_args!("keeping that {colleague}'s work stopped: {error}; it stands stopped"));
        }
        let came = match crate::talk::stop_here(node, &colleague).await {
            Ok(true) => "its turn stopped".to_string(),
            Ok(false) => "no turn ran".to_string(),
            Err(failure) => format!("its turn not stopped: {}", failure.message),
        };
        outcomes.push(Outcome::of("colleague", &colleague, came));
        let colleague = Address { machine: node.machine(), resident: colleague };
        // One whose own work could not all be stopped is taken up again at
        // the next start; the others go on.
        if let Err(failure) = Box::pin(stop(node, colleague.clone(), source.clone())).await {
            outcomes.push(Outcome::of("colleague's work", &colleague, format!("not all stopped: {}", failure.message)));
        }
    }
    if here {
        outcomes.extend(tell(node, &address, &source).await);
    }
    node.risk.stopped_all(node, &address, outcomes).await
}

/// The colleagues living here that `address` asked.
fn colleagues_here(node: &Node, address: &Address) -> Vec<ResidentId> {
    let here = node.is_me(&address.machine);
    node.residents
        .everyone()
        .filter_map(|record| match &record.about.origin {
            Origin::Colleague { asked_by, .. }
                if asked_by.resident == address.resident
                    && (asked_by.machine == address.machine
                        || (here && node.is_me(&asked_by.machine))
                        || node.links().iter().any(|link| link.view().same(&asked_by.machine, &address.machine))) =>
            {
                Some(record.id)
            }
            _ => None,
        })
        .collect()
}

/// Stops the Claude Code background process of the sealed conversation
/// `resident` once its archive is whole, or a while passed: only one
/// Claude Code's supervisor names as its own. A window of its own stays as
/// it is.
async fn process(node: &Arc<Node>, resident: &ResidentId) -> Outcome {
    let until = tokio::time::Instant::now() + ARCHIVE_AWAITED;
    while node.risk.keeps(&node.residents, resident).is_some() && tokio::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let Some((about, _)) = node.residents.about(resident) else {
        return Outcome::of("process", resident, "the conversation is gone");
    };
    let session = match (&about.session, about.host.agent.as_str(), about.world_started) {
        (Some(session), "claude", true) => session.clone(),
        (_, "claude", false) => return Outcome::of("process", resident, "a window of its own; it is left as it is"),
        _ => return Outcome::of("process", resident, "none of its own"),
    };
    match crate::claude::management::stop(node, about.home.as_deref(), resident, &session, false).await {
        Ok(()) => {
            let refused = unread_refused(node, resident, &session).await;
            Outcome::of("process", resident, format!("stopped; {refused} handed to it and never read refused"))
        }
        Err(failure) => Outcome::of("process", resident, format!("not stopped: {}", failure.message)),
    }
}

/// Words handed to the mod of the session `session` of `resident`, now
/// stopped, and still in its inbox unread never reached Claude Code: taken
/// back and refused, as what waits for the sealed conversation is. Words the
/// mod read are left to their own receipt. How many were refused.
async fn unread_refused(node: &Arc<Node>, resident: &ResidentId, session: &str) -> usize {
    let directory = node.world.conversation(resident);
    let handed = {
        let directory = directory.clone();
        fastctx_platform::task::blocking(move || {
            crate::inbox::those(&directory, |row| row.state == fastctx_types::residents::PendingState::Handed)
        })
        .await
    };
    let handed = match handed {
        Ok(handed) => handed,
        Err(error) => {
            node.log.line(format_args!("reading what was handed to sealed {resident}: {error}"));
            return 0;
        }
    };
    let exchange = fastctx_hosts::claude::exchange::sessions(node.world.path()).join(session);
    let mut refused = 0;
    for row in handed {
        let id = row.delivery.id.clone();
        let envelope = exchange.join("inbox").join(format!("{id}.json"));
        match fastctx_platform::disk::remove_file(&envelope) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                node.log.line(format_args!("taking back {id} from sealed {resident}: {error}"));
                continue;
            }
        }
        let parts = exchange.join("inbox-parts").join(id.as_str());
        if let Err(error) = fastctx_platform::disk::remove_dir_all(&parts)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            node.log.line(format_args!("taking back {id} from sealed {resident}: {error}"));
        }
        let refusal = crate::residents::sealed_refusal(resident);
        match crate::lifecycle::refused::reject(node, resident, &id, refusal).await {
            Err(failure) if crate::lifecycle::refused::reported(&failure) => refused += 1,
            Err(failure) => node.log.line(format_args!("refusing {id}, taken back from sealed {resident}: {}", failure.message)),
            Ok(_) => refused += 1,
        }
    }
    refused
}

/// Tells every other machine of each network the work of `address`, which
/// lives here, stops: that it left, and, unless the machine is known to be of
/// a release before, that its work stops. What came of each.
async fn tell(node: &Arc<Node>, address: &Address, source: &Address) -> Vec<Outcome> {
    let Some((about, _)) = node.residents.about(&address.resident) else { return Vec::new() };
    let mut machines = Vec::new();
    for link in node.links() {
        for member in link.view().directory.machines() {
            if !node.is_me(&member.name) && !machines.contains(&member.name) {
                machines.push(member.name.clone());
            }
        }
    }
    let mut outcomes = Vec::new();
    for machine in machines {
        let to = Written::from(&machine);
        let before = crate::facts::cached(node, &to).is_some_and(|facts| !facts.source_stops);
        let resident = address.resident.clone();
        let mut letters = vec![("left", Letter::Left { resident: resident.clone() })];
        if !before {
            letters.push(("stops", Letter::SourceStopped { resident: resident.clone(), source: source.clone() }));
        }
        let mut came = Vec::new();
        for (kind, letter) in letters {
            let id = crate::speech::fixed_id("source-stopped", &[kind, resident.as_str(), machine.as_str()]);
            let (sending, acting, to) = (node.clone(), about.acting.clone(), to.clone());
            let sent =
                fastctx_platform::task::blocking(move || crate::letters::send(&sending, &acting, &to, id, letter))
                    .await;
            came.push(match sent {
                Ok(()) => format!("told it {kind}"),
                Err(error) => format!("not told it {kind}: {error}"),
            });
        }
        if before {
            came.push("a release before, whose colleagues only sleep once their turns end".to_string());
        }
        outcomes.push(Outcome::of("machine", &machine, came.join("; ")));
    }
    outcomes
}
