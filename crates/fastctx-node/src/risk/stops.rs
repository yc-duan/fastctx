//! The work a sealed conversation set going stops for good (`agent-pause-
//! risk-control`, 强停): the commands it started here, every colleague it
//! asked, here and on other machines, and theirs in turn, and its Claude
//! Code background process once its archive is whole. A colleague so stopped
//! is marked in its own records and takes nothing new again, by the gate a
//! sealed conversation takes nothing by (`Residents::active`); it is neither
//! sealed nor archived, and may be deleted. What it would ask for of this
//! machine later, a colleague or a command, is refused as asked, and one
//! asked for just before its work stopped is stopped as soon as it is kept:
//! a stop keeps that the work stops before it looks for what to stop, and
//! what starts looks again once it is kept (`born_for`, `jobs::launch`).
//!
//! Each conversation whose work stops, here or elsewhere, is kept by its
//! address, memory first, the sidecar and the ledger after, written again on
//! each try until all of it stopped: every part that could not be stopped,
//! a command, a colleague, a machine that could not be told, the process,
//! keeps it undone and is tried again a while later, at the next start too.
//! Every machine of each network is told by a durable letter that it left
//! (`Letter::Left`, which every release reads and which only puts its
//! colleagues to sleep once their turns end), and, unless it is known to be
//! of a release before, that its work stops (`Letter::SourceStopped`), which
//! a release before sets aside. A letter kept to be sent is all a machine
//! here can know of it: whether it reached the other machine, and what that
//! stopped, is that machine's to keep. What came of each part is kept in the
//! ledger, as of the last try.

use super::Risk;
use crate::Node;
use fastctx_types::access::Written;
use fastctx_types::ipc::Failure;
use fastctx_types::remote::Letter;
use fastctx_types::residents::Origin;
use fastctx_types::turn_evidence::StopSource;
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

/// Who a command stopped for a seal says stopped it.
const STOPPED_BY: &str = "Fastctx";

/// How long stopping a sealed conversation's process waits for its archive.
const ARCHIVE_AWAITED: Duration = Duration::from_secs(120);

/// How long stopping one command waits for it to end.
const COMMAND_AWAITED: Duration = Duration::from_secs(30);

/// How long, once a sealed conversation's process stopped, what its mod said
/// of what it was handed is waited for before the rest is settled.
const RECEIPTS_AWAITED: Duration = Duration::from_secs(10);

impl Risk {
    /// Whether the work of `address` stopped for good: what it asks for is
    /// not done. Its machine is matched by any name a network knows it by.
    pub(crate) fn stopped_source(&self, node: &Node, address: &Address) -> bool {
        self.stopped_source_of(node, address).is_some()
    }

    /// Whether all the work of `resident`, which lives here, was stopped:
    /// its turn, its commands, its colleagues and, where it is sealed, its
    /// process.
    pub(crate) fn all_stopped(&self, node: &Node, resident: &ResidentId) -> bool {
        let address = Address { machine: node.machine(), resident: resident.clone() };
        self.view().stopped.get(&key(&address)).is_some_and(|stopping| stopping.done)
    }

    /// The sealed conversation the work of `address` stopped for, where it
    /// stopped for good.
    pub(crate) fn stopped_source_of(&self, node: &Node, address: &Address) -> Option<Address> {
        let view = self.view();
        if let Some(stopping) = view.stopped.get(&key(address)) {
            return Some(stopping.source.clone());
        }
        view.stopped
            .values()
            .find(|stopping| {
                stopping.address.resident == address.resident
                    && node.links().iter().any(|link| link.view().same(&stopping.address.machine, &address.machine))
            })
            .map(|stopping| stopping.source.clone())
    }

    /// Keeps that the work of `address` stops, for the sealed `source`: in
    /// memory, then the sidecar, then the ledger, the two written again on
    /// each try until it is done. How it stands.
    async fn stopping(&self, node: &Arc<Node>, address: &Address, source: &Address) -> Result<Stopping, Failure> {
        let _changing = self.changing.lock().await;
        let stopping = match self.view().stopped.get(&key(address)) {
            Some(kept) => kept.clone(),
            None => {
                let stopping = Stopping {
                    address: address.clone(),
                    source: source.clone(),
                    at: jiff::Timestamp::now(),
                    done: false,
                };
                self.apply(|view| {
                    view.stopped.insert(key(address), stopping.clone());
                });
                stopping
            }
        };
        if stopping.done {
            return Ok(stopping);
        }
        self.publish(&node.world).await?;
        let (world, kept) = (node.world.clone(), stopping.clone());
        fastctx_platform::task::blocking(move || super::ledger::stopping(&world, &kept))
            .await
            .map_err(|error| Failure::new(format!("keeping that {address}'s work stops: {error}")))?;
        Ok(stopping)
    }

    /// Keeps what came of the last try at stopping the work of `address`,
    /// and, where all of it stopped, that it is done: in the ledger, then the
    /// sidecar, and memory last, so a try made after a write that failed
    /// writes it again.
    async fn stopped_all(
        &self,
        node: &Arc<Node>,
        address: &Address,
        outcomes: Vec<Outcome>,
        done: bool,
    ) -> Result<(), Failure> {
        let _changing = self.changing.lock().await;
        let Some(mut stopping) = self.view().stopped.get(&key(address)).cloned() else { return Ok(()) };
        stopping.done = done;
        let (world, kept) = (node.world.clone(), stopping.clone());
        fastctx_platform::task::blocking(move || {
            super::ledger::stops(&world, &kept, &outcomes)?;
            if kept.done { super::ledger::stopping(&world, &kept) } else { Ok(()) }
        })
        .await
        .map_err(|error| Failure::new(format!("keeping what came of stopping {address}'s work: {error}")))?;
        if !done {
            return Ok(());
        }
        let mut next = (*self.view()).clone();
        next.stopped.insert(key(address), stopping.clone());
        let writing = node.world.clone();
        fastctx_platform::task::blocking(move || super::sidecar::publish(&writing, &next))
            .await
            .map_err(|error| Failure::new(format!("keeping what is paused: {error}")))?;
        self.apply(|view| {
            view.stopped.insert(key(address), stopping);
        });
        // What a control left running holds back nothing more.
        if node.is_me(&address.machine) {
            crate::control_queue::schedule(node, &address.resident);
        }
        Ok(())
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
/// stop on a fault: one at a time for each conversation, one running taking
/// in what a second would do.
fn keep_stopping(node: &Arc<Node>, address: Address, source: Address) {
    if !node.risk.running_stops.lock().insert(key(&address)) {
        return;
    }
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
            node.risk.running_stops.lock().remove(&key(&address));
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
            let sealed_here =
                node.is_me(&stopping.address.machine) && node.residents.sealed(&stopping.address.resident).is_some();
            !stopping.done && !sealed_here
        })
        .cloned()
        .collect();
    for stopping in undone {
        keep_stopping(node, stopping.address, stopping.source);
    }
}

/// The machine `from` told that the work of its resident `resident` stops
/// for good, for the sealed `source`: kept in every way first, then stopped
/// here.
pub(crate) async fn told(node: &Arc<Node>, address: Address, source: Address) -> Result<(), Failure> {
    let stopping = node.risk.stopping(node, &address, &source).await?;
    if !stopping.done {
        keep_stopping(node, address, source);
    }
    Ok(())
}

/// A colleague just kept here for `asker`: where the asker's work stopped
/// meanwhile, the colleague's stops for good at once, and it is refused as
/// one asked of a stopped source is.
pub(crate) async fn born_for(node: &Arc<Node>, colleague: &ResidentId, asker: &Address) -> Result<(), Failure> {
    let Some(source) = node.risk.stopped_source_of(node, asker) else { return Ok(()) };
    let address = Address { machine: node.machine(), resident: colleague.clone() };
    if let Err(failure) = Box::pin(stop(node, address.clone(), source.clone())).await {
        node.log.line(format_args!("stopping {colleague}, asked as {asker}'s work stopped: {}", failure.message));
        keep_stopping(node, address, source);
    }
    Err(Failure::refused(format!("{asker} {}", super::STOPPED)))
}

/// Stops the work of `address` here, for the sealed `source`: where it is a
/// colleague here, itself and its turn; its commands; the colleagues it asked
/// here, and theirs in turn; where it lives here, every other machine told;
/// and, where it is the sealed one, its own process last, as that waits for
/// its archive. Done only where every part was.
async fn stop(node: &Arc<Node>, address: Address, source: Address) -> Result<(), Failure> {
    let stopping = node.risk.stopping(node, &address, &source).await?;
    if stopping.done {
        return Ok(());
    }
    let here = node.is_me(&address.machine);
    let sealed = here && node.residents.sealed(&address.resident).is_some();
    let mut outcomes = Vec::new();
    let mut undone: Vec<String> = Vec::new();
    if here && !sealed && node.residents.knows(&address.resident) {
        match mark_here(node, &address.resident, &source).await {
            Ok(()) => {}
            Err(failure) => undone.push(failure.message),
        }
        match crate::talk::stop_here_as(node, &address.resident, StopSource::Lifecycle).await {
            Ok(true) => outcomes.push(Outcome::of("turn", &address, "asked to stop")),
            Ok(false) => {}
            Err(failure) => {
                outcomes.push(Outcome::of("turn", &address, format!("not stopped: {}", failure.message)));
                undone.push(format!("its turn: {}", failure.message));
            }
        }
    }
    let why = format!("the conversation {source} it works for was sealed");
    match crate::forget::stop_jobs_as(node, &address, STOPPED_BY, &why, Some(COMMAND_AWAITED)).await {
        Ok(stopped) => {
            if stopped.stopped > 0 {
                outcomes.push(Outcome::of("commands", &address, format!("{} stopped", stopped.stopped)));
            }
            if stopped.unread > 0 {
                outcomes.push(Outcome::of("commands", &address, format!("{} could not be read", stopped.unread)));
            }
        }
        Err(error) => {
            outcomes.push(Outcome::of("commands", &address, format!("not all stopped: {error}")));
            undone.push(format!("its commands: {error}"));
        }
    }
    for colleague in colleagues_here(node, &address) {
        let asked = Address { machine: node.machine(), resident: colleague.clone() };
        match Box::pin(stop(node, asked, source.clone())).await {
            Ok(()) => outcomes.push(Outcome::of("colleague", &colleague, "stopped for good")),
            Err(failure) => {
                outcomes.push(Outcome::of("colleague", &colleague, format!("not all stopped: {}", failure.message)));
                undone.push(format!("its colleague {colleague}: {}", failure.message));
            }
        }
    }
    if here {
        let (told, all) = tell(node, &address, &source).await;
        outcomes.extend(told);
        if !all {
            undone.push("not every machine could be told".into());
        }
    }
    if sealed {
        match process(node, &address.resident).await {
            Ok(outcome) => outcomes.push(outcome),
            Err(outcome) => {
                undone.push(format!("its process: {}", outcome.came));
                outcomes.push(outcome);
            }
        }
    }
    let done = undone.is_empty();
    node.risk.stopped_all(node, &address, outcomes, done).await?;
    if done { Ok(()) } else { Err(Failure::new(undone.join("; "))) }
}

/// Marks the colleague `colleague` here as stopped for good, for the sealed
/// `source`: in memory, where from now on it takes nothing new, and in its own
/// records. One gone meanwhile is left as it is.
async fn mark_here(node: &Arc<Node>, colleague: &ResidentId, source: &Address) -> Result<(), Failure> {
    let how = fastctx_types::risk::Stopped { at: jiff::Timestamp::now(), source: Some(source.clone()) };
    if node.residents.mark_stopped(colleague, &how) {
        // Its hold is published for good with every other, what waits for
        // it is refused, and it says it stopped.
        node.risk.changed.send_modify(|count| *count += 1);
        node.risk.sweep_again(colleague);
        crate::timeline::described(node, colleague);
        node.shown_changed();
    }
    let (world, id) = (node.world.clone(), colleague.clone());
    let written =
        fastctx_platform::task::blocking(move || crate::residents::write_stopped(&world.conversation(&id), &how)).await;
    match written {
        Ok(()) => Ok(()),
        Err(_) if !node.residents.knows(colleague) => Ok(()),
        Err(error) => Err(Failure::new(format!("keeping that {colleague}'s work stopped: {error}"))),
    }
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
/// `resident` once its archive is whole, or a while passed: only one Claude
/// Code's supervisor names as its own, for its current session. A window of
/// its own stays as it is. Stopping it takes nothing from its records, which
/// stay until its archive is whole. What came of it; an error where it could
/// not be stopped.
async fn process(node: &Arc<Node>, resident: &ResidentId) -> Result<Outcome, Outcome> {
    let until = tokio::time::Instant::now() + ARCHIVE_AWAITED;
    while node.risk.keeps(&node.residents, resident).is_some() && tokio::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let Some((about, _)) = node.residents.about(resident) else {
        return Ok(Outcome::of("process", resident, "the conversation is gone"));
    };
    let session = match (&about.session, about.host.agent.as_str(), about.world_started) {
        (Some(session), "claude", true) => session.clone(),
        (_, "claude", false) => {
            return Ok(Outcome::of("process", resident, "a window of its own; it is left as it is"));
        }
        _ => return Ok(Outcome::of("process", resident, "none of its own")),
    };
    match crate::claude::management::stop(node, about.home.as_deref(), resident, &session, false).await {
        Ok(()) => {
            tokio::time::sleep(RECEIPTS_AWAITED).await;
            match handed_settled(node, resident).await {
                Ok(0) => Ok(Outcome::of("process", resident, "stopped")),
                Ok(settled) => Ok(Outcome::of(
                    "process",
                    resident,
                    format!("stopped; {settled} handed to it with no word back settled as not known to have been read"),
                )),
                Err(error) => Err(Outcome::of("process", resident, format!("stopped; what it was handed: {error}"))),
            }
        }
        Err(failure) => Err(Outcome::of("process", resident, format!("not stopped: {}", failure.message))),
    }
}

/// Settles what the stopped process of the sealed conversation `resident`
/// was handed and its mod never said it took, nor gave back: refused as not
/// known to have been read, since a record the mod left unread proves
/// nothing of what Claude Code read. How many.
async fn handed_settled(node: &Arc<Node>, resident: &ResidentId) -> std::io::Result<usize> {
    let directory = node.world.conversation(resident);
    let handed = fastctx_platform::task::blocking(move || {
        crate::inbox::those(&directory, |row| row.state == fastctx_types::residents::PendingState::Handed)
    })
    .await?;
    let (mut settled, mut failed) = (0, None);
    for row in handed {
        let id = row.delivery.id.clone();
        let refusal = crate::residents::sealed_refusal(resident);
        match crate::lifecycle::refused::reject_handed(node, resident, &id, refusal).await {
            Ok(true) => settled += 1,
            Ok(false) => {}
            Err(failure) => failed = Some(std::io::Error::other(format!("settling {id}: {}", failure.message))),
        }
    }
    failed.map_or(Ok(settled), Err)
}

/// Tells every other machine of each network the work of `address`, which
/// lives here, stops: that it left, and, unless the machine is known to be of
/// a release before, that its work stops. What came of each, and whether
/// every letter was kept to be sent: a network whose machines are not known
/// yet is not told yet.
async fn tell(node: &Arc<Node>, address: &Address, source: &Address) -> (Vec<Outcome>, bool) {
    let Some((about, _)) = node.residents.about(&address.resident) else {
        return (vec![Outcome::of("machines", address, "the conversation is gone; none told")], true);
    };
    let mut machines = Vec::new();
    let mut all = true;
    let mut outcomes = Vec::new();
    for link in node.links() {
        let view = link.view();
        let members: Vec<_> = view.directory.machines().collect();
        if members.is_empty() {
            all = false;
            outcomes.push(Outcome::of("network", "", "its machines are not known yet"));
            continue;
        }
        for member in members {
            if !node.is_me(&member.name) && !machines.contains(&member.name) {
                machines.push(member.name.clone());
            }
        }
    }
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
                Ok(()) => format!("a letter that it {kind} kept to be sent"),
                Err(error) => {
                    all = false;
                    format!("no letter that it {kind}: {error}")
                }
            });
        }
        if before {
            came.push("a release before, whose colleagues only sleep once their turns end".to_string());
        }
        outcomes.push(Outcome::of("machine", &machine, came.join("; ")));
    }
    (outcomes, all)
}
