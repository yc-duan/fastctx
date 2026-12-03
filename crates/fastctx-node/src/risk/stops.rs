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
use fastctx_types::access::{Acting, Written};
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
    /// How many times its stop was opened again once done, as a command of
    /// it started as it stopped: of two ways that keep it, the one opened
    /// again more often stands (`settle`, `ledger::stopping`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) again: u32,
    /// For whom a conversation of this machine worked, as its stop began:
    /// the other machines are told as they, though it is deleted since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) acting: Option<fastctx_types::access::Acting>,
    /// Whether it was done as a sealed conversation's: its own process
    /// stopped and what was handed to it settled. One stopped for another's
    /// seal and sealed itself since is stopped again for its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) sealed: bool,
}

impl Stopping {
    /// Of two ways' keeping of one conversation's stop, what stands: the
    /// source and time of `kept`; of the two, the one opened again more
    /// often, and of two opened again as often, one kept as done stays done;
    /// for whom it worked, kept by either, is kept.
    pub(crate) fn merged(kept: &Stopping, other: &Stopping) -> Stopping {
        let acting = kept.acting.clone().or_else(|| other.acting.clone());
        match other.again.cmp(&kept.again) {
            std::cmp::Ordering::Greater => {
                Stopping { done: other.done, again: other.again, sealed: other.sealed, acting, ..kept.clone() }
            }
            std::cmp::Ordering::Equal => {
                Stopping { done: kept.done || other.done, sealed: kept.sealed || other.sealed, acting, ..kept.clone() }
            }
            std::cmp::Ordering::Less => Stopping { acting, ..kept.clone() },
        }
    }
}

pub(super) fn is_zero(count: &u32) -> bool {
    *count == 0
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
        // Kept under whatever name this machine had then: every one of them
        // done, and done as a sealed conversation's where it is sealed.
        let view = self.view();
        let sealed = node.residents.sealed(resident).is_some();
        let mut kept = view
            .stopped
            .values()
            .filter(|stopping| stopping.address.resident == *resident && node.is_me(&stopping.address.machine))
            .peekable();
        kept.peek().is_some() && kept.all(|stopping| stopping.done && (stopping.sealed || !sealed))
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
        // For whom one of this machine works, kept while it is known: as its
        // own record says, or, deleted since, as its seal kept it.
        let acting = match node.is_me(&address.machine) {
            false => None,
            true => match node.residents.about(&address.resident) {
                Some((about, _)) => Some(about.acting),
                None => {
                    let (world, id) = (node.world.clone(), address.resident.clone());
                    fastctx_platform::task::blocking(move || super::ledger::seal_of(&world, &id))
                        .await
                        .map_err(|error| Failure::new(format!("reading the seal of {address}: {error}")))?
                        .and_then(|seal| seal.acting)
                }
            },
        };
        let stopping = match self.view().stopped.get(&key(address)) {
            Some(kept) if kept.acting.is_some() || acting.is_none() => kept.clone(),
            Some(kept) => {
                let stopping = Stopping { acting, ..kept.clone() };
                self.apply(|view| {
                    view.stopped.insert(key(address), stopping.clone());
                });
                stopping
            }
            None => {
                let stopping = Stopping {
                    address: address.clone(),
                    source: source.clone(),
                    at: jiff::Timestamp::now(),
                    done: false,
                    again: 0,
                    acting,
                    sealed: false,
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
    /// writes it again. Whether it stands done.
    async fn stopped_all(
        &self,
        node: &Arc<Node>,
        address: &Address,
        outcomes: Vec<Outcome>,
        done: bool,
        generation: u32,
        sealed: bool,
    ) -> Result<bool, Failure> {
        let _changing = self.changing.lock().await;
        let Some(mut stopping) = self.view().stopped.get(&key(address)).cloned() else { return Ok(false) };
        // Opened again since this try began, as a command of it started: what
        // this try looked at is behind, and the stop stays not done.
        let done = done && stopping.again == generation;
        stopping.done = done;
        stopping.sealed = stopping.sealed || (done && sealed);
        let (world, kept) = (node.world.clone(), stopping.clone());
        fastctx_platform::task::blocking(move || {
            super::ledger::stops(&world, &kept, &outcomes)?;
            if kept.done { super::ledger::stopping(&world, &kept) } else { Ok(()) }
        })
        .await
        .map_err(|error| Failure::new(format!("keeping what came of stopping {address}'s work: {error}")))?;
        if !done {
            return Ok(false);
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
        Ok(true)
    }
}

/// The longest stopping work that could not all be stopped waits to try
/// again.
const AGAIN_AT_MOST: Duration = Duration::from_secs(300);

/// Stops the work the sealed conversation `resident` set going, here and
/// elsewhere: under each name of this machine its stop is kept under and not
/// done, as one begun before a rename is, so every record of it is done in
/// the end; under the name it has now where none is kept.
/// One done for another's seal before it was sealed itself is opened again,
/// as what only a sealed conversation's stop does was not done of it.
pub(super) fn begin(node: &Arc<Node>, resident: &ResidentId) {
    let view = node.risk.view();
    let kept: Vec<&Stopping> = view
        .stopped
        .values()
        .filter(|stopping| stopping.address.resident == *resident && node.is_me(&stopping.address.machine))
        .collect();
    if kept.is_empty() {
        let address = Address { machine: node.machine(), resident: resident.clone() };
        keep_stopping(node, address.clone(), address);
    }
    let sealed = node.residents.sealed(resident).is_some();
    for stopping in kept {
        if !stopping.done {
            keep_stopping(node, stopping.address.clone(), stopping.address.clone());
        } else if sealed && !stopping.sealed {
            let (node, address) = (node.clone(), stopping.address.clone());
            fastctx_platform::task::spawn(async move { stop_again(&node, &address).await });
        }
    }
}

/// Stops the work of `address` for `source` until all of it was, trying
/// again a while after where some could not be, and made again should it
/// stop on a fault: one at a time for each conversation, one running taking
/// in what a second would do.
fn keep_stopping(node: &Arc<Node>, address: Address, source: Address) {
    // One already running for it stops it once more when it is through:
    // what it looked at may be behind what asked now.
    {
        let mut running = node.risk.running_stops.lock();
        if let Some(again) = running.get_mut(&key(&address)) {
            *again = true;
            return;
        }
        running.insert(key(&address), false);
    }
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (node, address, source) = (node.clone(), address.clone(), source.clone());
        async move {
            loop {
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
                let again = {
                    let mut running = node.risk.running_stops.lock();
                    match running.get_mut(&key(&address)) {
                        Some(again) if *again => {
                            *again = false;
                            true
                        }
                        _ => {
                            running.remove(&key(&address));
                            false
                        }
                    }
                };
                // Asked again while it ran, its stop kept as not done then
                // (`stop_again`): gone through once more.
                if !again {
                    break;
                }
            }
        }
    });
}

/// Stops again, at start or once the ledger is read later, what was being
/// stopped when the node stopped: the work of each sealed conversation here
/// is stopped by its seal's own following (`begin`). A colleague kept here
/// for one whose work stopped, as the node stopped before its own stop was
/// kept (`born_for`), is stopped too.
pub(super) async fn resume(node: &Arc<Node>) {
    let view = node.risk.view();
    let undone: Vec<Stopping> = view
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
    for stopping in view.stopped.values() {
        for colleague in colleagues_here(node, &stopping.address) {
            let address = Address { machine: node.machine(), resident: colleague };
            if !view.stopped.contains_key(&key(&address)) {
                keep_stopping(node, address, stopping.source.clone());
            }
        }
    }
    // A command started as its owner's work stopped, the node stopped before
    // that was kept: its owner's stop is opened again.
    let done: Vec<Address> =
        view.stopped.values().filter(|stopping| stopping.done).map(|stopping| stopping.address.clone()).collect();
    let (looking, names) = (node.clone(), node.names());
    let running = fastctx_platform::task::blocking(move || {
        done.into_iter().filter(|address| runs_here(&looking.world, &names, address)).collect::<Vec<_>>()
    })
    .await;
    for address in running {
        stop_again(node, &address).await;
    }
}

/// Whether a command of `address` runs here, by the records of every room of
/// it: one whose directory cannot be read is taken to.
fn runs_here(world: &fastctx_types::layout::WorldDir, names: &fastctx_types::layout::Names, address: &Address) -> bool {
    let Ok(directories) = world.job_directories(names, address) else { return true };
    for jobs in directories {
        let entries = match fastctx_platform::disk::read_dir(&jobs) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return true,
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let Ok(record) = fastctx_hands::run::record::read(&path) else { continue };
            if record.end.is_none()
                && record.owner.resident().is_some_and(|recorded| names.same_address(recorded, address))
            {
                return true;
            }
        }
    }
    false
}

/// Stops the work of `address` again, though its stop was done: a command
/// of it was started as it stopped and could not be stopped at once. Kept as
/// not done in memory, the sidecar and the ledger, in that order, and
/// stopped until it is.
pub(crate) async fn stop_again(node: &Arc<Node>, address: &Address) {
    match node.risk.undone(node, address).await {
        Ok(Some((address, source))) => keep_stopping(node, address, source),
        Ok(None) => {}
        Err((failure, Some((address, source)))) => {
            node.log.line(format_args!("keeping that {address}'s work stops again: {}", failure.message));
            keep_stopping(node, address, source);
        }
        Err((failure, None)) => node.log.line(format_args!("stopping {address}'s work again: {}", failure.message)),
    }
}

impl Risk {
    /// Keeps the stop of the work of `address`, matched by any name a
    /// network knows its machine by, as not done: the address it is kept
    /// under and its source, where it stopped.
    async fn undone(
        &self,
        node: &Arc<Node>,
        address: &Address,
    ) -> Result<Option<(Address, Address)>, (Failure, Option<(Address, Address)>)> {
        let _changing = self.changing.lock().await;
        let view = self.view();
        let kept = view.stopped.get(&key(address)).cloned().or_else(|| {
            view.stopped
                .values()
                .find(|stopping| {
                    stopping.address.resident == address.resident
                        && node.links().iter().any(|link| link.view().same(&stopping.address.machine, &address.machine))
                })
                .cloned()
        });
        let Some(mut stopping) = kept else { return Ok(None) };
        let found = Some((stopping.address.clone(), stopping.source.clone()));
        // Opened again whether or not it was done: a try under way, which
        // looked at less than there is now, then does not count as done, and
        // the ledger keeps that more is to be stopped, across a start too.
        stopping.done = false;
        stopping.again += 1;
        self.apply(|view| {
            view.stopped.insert(key(&stopping.address), stopping.clone());
        });
        if let Err(failure) = self.publish(&node.world).await {
            return Err((failure, found));
        }
        let (world, kept) = (node.world.clone(), stopping.clone());
        fastctx_platform::task::blocking(move || super::ledger::stopping(&world, &kept))
            .await
            .map_err(|error| (Failure::new(format!("keeping that {address}'s work stops: {error}")), found.clone()))?;
        Ok(found)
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
    let here = node.is_me(&address.machine);
    let sealed = here && node.residents.sealed(&address.resident).is_some();
    // Done before it was sealed itself, as another's stop that saw it not
    // sealed yet: what only a sealed conversation's stop does is done now.
    if stopping.done && (stopping.sealed || !sealed) {
        return Ok(());
    }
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
            // A command whose record could not be read may run still: tried
            // again.
            if stopped.unread > 0 {
                outcomes.push(Outcome::of("commands", &address, format!("{} could not be read", stopped.unread)));
                undone.push(format!("{} of its commands could not be read", stopped.unread));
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
        let (told, all) = tell(node, &address, &source, stopping.acting.as_ref()).await;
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
    // Opened again as it was being stopped, it is not done, whatever this
    // try found: whoever asked of it hears so.
    if node.risk.stopped_all(node, &address, outcomes, undone.is_empty(), stopping.again, sealed).await? {
        return Ok(());
    }
    if undone.is_empty() {
        undone.push("its stop was opened again as it was being stopped".into());
    }
    Err(Failure::new(undone.join("; ")))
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
            // What its mod wrote back before it stopped is taken first, all
            // of it, or nothing it was handed is settled yet: a receipt not
            // taken now is taken by the next try.
            if !crate::claude::take_reports(node, &session).await {
                return Err(Outcome::of("process", resident, "stopped; what its mod wrote back is not all taken yet"));
            }
            match handed_settled(node, resident, &session).await {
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

/// Settles what the stopped process of the sealed conversation `resident`,
/// of the session `session`, was handed and its mod never said it took, nor
/// gave back: refused as not known to have been read, since a record the mod
/// left unread proves nothing of what Claude Code read; each only where it
/// stands handed as it was seen, one whose receipt came meanwhile left to
/// it. What was handed to another session, or kept before sessions were
/// named, is left as it is. How many.
async fn handed_settled(node: &Arc<Node>, resident: &ResidentId, session: &str) -> std::io::Result<usize> {
    let directory = node.world.conversation(resident);
    let session = session.to_string();
    let handed = fastctx_platform::task::blocking(move || {
        crate::inbox::those(&directory, |row| {
            row.state == fastctx_types::residents::PendingState::Handed
                && row.session.as_deref() == Some(session.as_str())
        })
    })
    .await?;
    let (mut settled, mut failed) = (0, None);
    for row in handed {
        let id = row.delivery.id.clone();
        let refusal = crate::residents::sealed_refusal(resident);
        match crate::lifecycle::refused::reject_handed(node, resident, &id, refusal, row.session, row.since).await {
            Ok(true) => settled += 1,
            Ok(false) => {}
            Err(failure) => failed = Some(std::io::Error::other(format!("settling {id}: {}", failure.message))),
        }
    }
    failed.map_or(Ok(settled), Err)
}

/// Tells every other machine of each network the work of `address`, which
/// lives here, worked on stops: that it left, and, unless the machine is
/// known to be of a release before, that its work stops. A network none of
/// the accounts it worked for is on holds none of its work, and is not told.
/// Each machine is told on its own network, by its key, two of one name on
/// two networks each. What came of each, and whether every letter was kept
/// to be sent: a network whose machines, or this machine's own place in it,
/// are not known yet is not told yet; one this machine was taken out of
/// holds none of its work. Each account of it there sends its own, as the
/// one the machine took its work from may be any of them.
async fn tell(
    node: &Arc<Node>,
    address: &Address,
    source: &Address,
    kept: Option<&fastctx_types::access::Acting>,
) -> (Vec<Outcome>, bool) {
    // For whom it worked: as its own record says, or, deleted since, as its
    // stop kept it.
    let Some(acting) = node.residents.about(&address.resident).map(|(about, _)| about.acting).or_else(|| kept.cloned())
    else {
        return (vec![Outcome::of("machines", address, "the conversation is gone; none told")], true);
    };
    let mut machines: Vec<(Written, String, Vec<fastctx_types::access::HubAccount>)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut all = true;
    let mut outcomes = Vec::new();
    for link in node.links() {
        if !link.membership_active() {
            continue;
        }
        let view = link.view();
        let members: Vec<_> = view.directory.machines().collect();
        // This machine's own logins are read from its place in the network,
        // which a directory not here yet does not give.
        let unknown = members.is_empty() || (matches!(acting, Acting::Here) && view.me().is_none());
        if unknown && (matches!(acting, Acting::Here) || !node.accounts_on(&link, &acting).is_empty()) {
            all = false;
            outcomes.push(Outcome::of("network", link.hub_name(), "its machines are not known yet"));
            continue;
        }
        let id = link.membership().id;
        let accounts: Vec<_> = node
            .accounts_on(&link, &acting)
            .into_iter()
            .map(|account| fastctx_types::access::HubAccount { hub: id.clone(), account })
            .collect();
        if accounts.is_empty() {
            continue;
        }
        let hub = id.to_string();
        let mine = link.public();
        for member in members {
            if member.key != mine && seen.insert((hub.clone(), member.key)) {
                machines.push((
                    Written { name: member.name.clone(), hub: Some(link.hub_name()) },
                    hub.clone(),
                    accounts.clone(),
                ));
            }
        }
    }
    for (to, hub, accounts) in machines {
        let machine = to.name.clone();
        let before = crate::facts::cached(node, &to).is_some_and(|facts| !facts.source_stops);
        let resident = address.resident.clone();
        let mut letters = vec![("left", Letter::Left { resident: resident.clone() })];
        if !before {
            letters.push(("stops", Letter::SourceStopped { resident: resident.clone(), source: source.clone() }));
        }
        let mut came = Vec::new();
        for (kind, letter) in letters {
            let mut kept = 0;
            let mut failed = Vec::new();
            for account in &accounts {
                // Of its source too: stopped for another's seal and then for
                // its own, it is told twice, neither taken for the other.
                let from = source.to_string();
                let id = crate::speech::fixed_id(
                    "source-stopped",
                    &[kind, resident.as_str(), machine.as_str(), &hub, account.account.as_str(), &from],
                );
                let one = Acting::Accounts { accounts: vec![account.clone()] };
                let (sending, to, letter) = (node.clone(), to.clone(), letter.clone());
                let sent =
                    fastctx_platform::task::blocking(move || crate::letters::send(&sending, &one, &to, id, letter))
                        .await;
                match sent {
                    Ok(()) => kept += 1,
                    Err(error) => failed.push(format!("{}: {error}", account.account)),
                }
            }
            came.push(if failed.is_empty() {
                format!("a letter that it {kind} kept to be sent for each of {kept} accounts")
            } else {
                all = false;
                format!("no letter that it {kind} for {}", failed.join(", "))
            });
        }
        if before {
            came.push("a release before, whose colleagues only sleep once their turns end".to_string());
        }
        let on = to.hub.as_ref().map_or_else(|| machine.to_string(), |name| format!("{machine}.{name}"));
        outcomes.push(Outcome::of("machine", on, came.join("; ")));
    }
    (outcomes, all)
}
