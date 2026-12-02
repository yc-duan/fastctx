//! Pauses of a subject's use of a login (`agent-pause-risk-control`): an
//! account's use of an agent's login on this machine, or this machine's own
//! use of it. A pause holds as a usage hold holds (`usage::hold`,
//! `assists`): the subject's turns on the login are not let in and what is
//! for them waits, the hold file keeps a running one from asking the model
//! again, and a running turn is stopped.
//!
//! What is paused is kept three ways: in memory, as one view every check
//! reads without waiting and every change is made to in place; in a sidecar
//! file the node reads before it recovers anything (`sidecar`); and in the
//! node's ledger (`ledger`), which keeps each subject's pause once let go
//! too, and every asking made. Each pause carries the asking that made it
//! in every way. Pausing tightens them in that order and letting go loosens
//! them the other way, so a running node never holds less than its ledger
//! says, and one that starts holds at least what it held when it stopped.
//! Where the ways part, as a write that failed or a node that stopped
//! between two of them leaves them, whichever keeps a subject's newer
//! standing is written to the others, with its asking: for every subject
//! once the ledger can be read at start, and for one subject before any
//! asking of it is judged. An asking found done in any way is not done
//! again; it is answered as things stand.
//!
//! A conversation Claude's safety classifier stopped is sealed for good
//! (`seal`): it takes nothing new again, as one archived takes nothing, and
//! it is never brought back. The seal is kept the same ways, tightened in
//! the same order, and last in the conversation's own records; what waited
//! for it is refused, and its records are archived (`archive`), its
//! originals kept from going until the archive is whole. The work it set
//! going stops for good, here and on other machines (`stops`).

mod archive;
mod hands;
mod ledger;
mod observe;
mod sidecar;
mod stops;
mod subjects;

pub(crate) use hands::{answer, ask};
pub(crate) use observe::{refused as observed_refusal, watch as observe};
pub(crate) use stops::told as source_stopped;
pub(crate) use subjects::{born_refusal, holding, refusal, said, subjects_of};

use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::access::HubAccount;
use fastctx_types::ipc::Failure;
use fastctx_types::logins::LoginId;
use fastctx_types::risk::{Cause, PauseAsk, PauseState, Subject};
use fastctx_types::{AgentName, ResidentId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What every sealed conversation says of itself, after its id.
pub(crate) const SEALED: &str = "is sealed: Claude's safety classifier stopped it, and it takes nothing new again; \
     it is archived on its machine, where a holder of the machine may read it";

/// What every conversation whose work stopped for good says of itself,
/// after its id.
pub(crate) const STOPPED: &str = "worked for a conversation that was sealed, as Claude's safety classifier stopped \
     it: what it was asked to do stops there, and it takes nothing new again";

/// What is paused, as one whole: every pause in force, by `key`, and every
/// conversation sealed, by its id. A pause let go, and a seal whose
/// conversation is gone, are kept in the ledger alone.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct View {
    pub(crate) pauses: BTreeMap<String, Pause>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) sealed: BTreeMap<String, Seal>,
    /// Every conversation whose work stops for good, here or elsewhere, by
    /// its address (`stops`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) stopped: BTreeMap<String, stops::Stopping>,
}

/// A conversation sealed for good.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Seal {
    pub(crate) resident: ResidentId,
    pub(crate) login: LoginId,
    pub(crate) event: String,
    pub(crate) at: jiff::Timestamp,
    /// Its archive was made whole: its originals may go from then on.
    #[serde(default)]
    pub(crate) archived: bool,
}

impl Seal {
    fn how(&self) -> fastctx_types::risk::Sealed {
        fastctx_types::risk::Sealed { at: self.at, event: self.event.clone() }
    }
}

/// A subject's pause on a login, as it last stood.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pause {
    pub(crate) login: LoginId,
    pub(crate) agent: AgentName,
    /// The login's directory: what a conversation that knows not its login
    /// is held against, followed where the login moves (`Risk::follow`).
    pub(crate) dir: PathBuf,
    pub(crate) state: PauseState,
    /// The asking that made it stand so, kept with it in every way: one
    /// found in memory or the sidecar alone is written to the ledger with
    /// its asking, so that asking made again is known as done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) asked: Option<Asking>,
}

/// An asking, a holder's or an event's, as it was asked: the same name asked
/// again with the same is done once; with anything else, or by anyone else,
/// it is refused.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Asking {
    pub(crate) name: String,
    /// The holder who asked; none for an event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) by: Option<HubAccount>,
    pub(crate) login: LoginId,
    pub(crate) subject: Subject,
    pub(crate) pause: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) version: Option<u64>,
}

/// What a pause is kept under: its login and its subject.
pub(crate) fn key(login: &LoginId, subject: &Subject) -> String {
    format!("{}/{}", String::from(login.clone()), serde_json::to_string(subject).unwrap_or_default())
}

impl View {
    /// Whether any subject is paused anywhere: nothing else is read where
    /// none is.
    pub(crate) fn any(&self) -> bool {
        self.pauses.values().any(|pause| pause.state.paused)
    }

    /// The pause holding `subject` in the login of `agent` named `login`.
    pub(crate) fn holds_login(
        &self,
        agent: &AgentName,
        login: &LoginId,
        subject: &Subject,
    ) -> Option<(&String, &Pause)> {
        let prefix = format!("{}/", String::from(login.clone()));
        self.pauses
            .range(prefix.clone()..)
            .take_while(|(key, _)| key.starts_with(&prefix))
            .find(|(_, pause)| pause.state.paused && pause.agent == *agent && pause.state.subject.covers(subject))
    }

    /// The pause holding `subject` in `agent`'s login in `dir`: what holds a
    /// conversation that knows not the name of its login.
    pub(crate) fn holds_dir(&self, agent: &AgentName, dir: &Path, subject: &Subject) -> Option<(&String, &Pause)> {
        self.pauses.iter().find(|(_, pause)| {
            pause.state.paused
                && pause.agent == *agent
                && crate::homes::same_dir(&pause.dir, dir)
                && pause.state.subject.covers(subject)
        })
    }

    /// The pauses in force on `login`.
    pub(crate) fn of(&self, login: &LoginId) -> Vec<PauseState> {
        self.pauses
            .values()
            .filter(|pause| &pause.login == login && pause.state.paused)
            .map(|pause| pause.state.clone())
            .collect()
    }
}

/// The turns a pause stopped, at most this many kept.
const STOPPED_KEPT: usize = 4096;

/// The pauses here, as the three ways keep them.
pub(crate) struct Risk {
    view: Mutex<Arc<View>>,
    /// One pausing or letting go at a time, through all three ways.
    changing: tokio::sync::Mutex<()>,
    /// Counts the changes made, for what publishes the holds to look again.
    changed: tokio::sync::watch::Sender<u64>,
    /// A write the ledger answered with an error, which may be made all the
    /// same: what the ledger was asked before is waited for before it is
    /// read again.
    unsure: AtomicBool,
    /// Whether the ledger was taken in since the node started.
    settled: AtomicBool,
    /// The turns a pause stopped, by conversation: what was queued behind
    /// one goes on once the pause is let go (`composer`).
    stopped: Mutex<HashSet<(ResidentId, String)>>,
    /// The events lately told one way, by login and session, to be joined
    /// by the other way of telling them (`observe`).
    pub(crate) reported: Mutex<HashMap<(LoginId, String), observe::Lately>>,
    /// The events the host's word could not do all for, taken up again by
    /// the observer.
    pub(crate) redo: Mutex<BTreeSet<String>>,
    /// The conversations whose archive is being made.
    archiving: Mutex<HashSet<ResidentId>>,
}

impl Risk {
    /// The pauses as the sidecar keeps them, read before anything is
    /// recovered: a node that starts holds at least what it held.
    pub(crate) fn load(world: &fastctx_types::layout::WorldDir, log: &crate::log::Log) -> Self {
        let view = sidecar::read(world).unwrap_or_else(|error| {
            log.line(format_args!("reading what is paused here: {error}; the ledger is read for it"));
            View::default()
        });
        Self {
            view: Mutex::new(Arc::new(view)),
            changing: tokio::sync::Mutex::new(()),
            changed: tokio::sync::watch::Sender::new(0),
            unsure: AtomicBool::new(false),
            settled: AtomicBool::new(false),
            stopped: Mutex::new(HashSet::new()),
            reported: Mutex::new(HashMap::new()),
            redo: Mutex::new(BTreeSet::new()),
            archiving: Mutex::new(HashSet::new()),
        }
    }

    /// Seals in memory every conversation the sidecar keeps sealed, among
    /// those read at start: called once they are, before any is recovered.
    pub(crate) fn seal_loaded(&self, residents: &crate::residents::Residents) {
        for seal in self.view().sealed.values() {
            residents.mark_sealed(&seal.resident, &seal.how());
        }
    }

    /// Takes in what the ledger holds against what the sidecar did, subject
    /// by subject, by version: a letting go or a later pause the ledger kept
    /// stands, and a pause the sidecar kept that never reached the ledger is
    /// written to it with its asking. Called at start, once the node's
    /// records can be read and before any conversation is recovered; where
    /// the ledger could not be read then, again later (`settle_late`).
    pub(crate) fn settle(
        &self,
        world: &fastctx_types::layout::WorldDir,
        log: &crate::log::Log,
        residents: &crate::residents::Residents,
    ) {
        let read = ledger::pauses(world)
            .and_then(|kept| Ok((kept, ledger::seals(world)?)))
            .and_then(|(kept, seals)| Ok((kept, seals, ledger::stopped(world)?)));
        let (kept, seals, stopped) = match read {
            Ok(read) => read,
            Err(error) => {
                log.line(format_args!("reading the pauses' ledger: {error}; what the sidecar holds stands"));
                return;
            }
        };
        let view = self.view();
        let mut next = (*view).clone();
        let mut whole = self.settle_seals(world, log, residents, &mut next, seals);
        // Work kept as stopping in either way stops; kept as done in either,
        // it is done.
        let mut in_ledger = BTreeSet::new();
        for kept in stopped {
            let key = stops::key(&kept.address);
            in_ledger.insert(key.clone());
            match next.stopped.get_mut(&key) {
                Some(here) => here.done |= kept.done,
                None => {
                    next.stopped.insert(key, kept);
                }
            }
        }
        for (key, stopping) in &view.stopped {
            if !in_ledger.contains(key)
                && let Err(error) = ledger::stopping(world, stopping)
            {
                whole = false;
                log.line(format_args!("keeping that {}'s work stops: {error}", stopping.address));
            }
        }
        let mut unwritten = Vec::new();
        let keys: BTreeSet<&String> = kept.keys().chain(view.pauses.keys()).collect();
        for key in keys {
            match (view.pauses.get(key), kept.get(key)) {
                (here, Some(kept)) if here.is_none_or(|here| newer(&kept.state, &here.state)) => {
                    if kept.state.paused {
                        next.pauses.insert(key.clone(), kept.clone());
                    } else {
                        next.pauses.remove(key);
                    }
                }
                (Some(here), kept) if kept.is_none_or(|kept| newer(&here.state, &kept.state)) => {
                    unwritten.push(here.clone());
                }
                _ => {}
            }
        }
        for pause in unwritten {
            if let Err(error) = ledger::write(world, &pause) {
                whole = false;
                log.line(format_args!("keeping a pause in the ledger: {error}; it stands as the sidecar holds it"));
            }
        }
        if let Err(error) = sidecar::publish(world, &next) {
            whole = false;
            log.line(format_args!("keeping what is paused here: {error}"));
        }
        *self.view.lock() = Arc::new(next);
        self.settled.store(whole, Ordering::Release);
    }

    /// Takes in the seals the ledger keeps against those the sidecar did:
    /// one either keeps is sealed in every way, of a conversation still
    /// here; an archive either kept as made stays made. Whether every way
    /// was written.
    fn settle_seals(
        &self,
        world: &fastctx_types::layout::WorldDir,
        log: &crate::log::Log,
        residents: &crate::residents::Residents,
        next: &mut View,
        seals: Vec<Seal>,
    ) -> bool {
        let mut whole = true;
        let mut in_ledger = HashMap::new();
        for kept in seals {
            let key = kept.resident.as_str().to_string();
            in_ledger.insert(key.clone(), kept.archived);
            match next.sealed.get_mut(&key) {
                Some(here) => here.archived |= kept.archived,
                None if residents.knows(&kept.resident) => {
                    next.sealed.insert(key, kept);
                }
                None => {}
            }
        }
        for (key, seal) in &next.sealed {
            residents.mark_sealed(&seal.resident, &seal.how());
            let directory = world.conversation(&seal.resident);
            let mut written = Ok(());
            if in_ledger.get(key) != Some(&seal.archived) {
                written = ledger::seal(world, seal);
            }
            if written.is_ok() && matches!(crate::residents::read_sealed(&directory), Ok(None)) {
                written = crate::residents::write_sealed(&directory, &seal.how());
            }
            if let Err(error) = written {
                whole = false;
                log.line(format_args!("keeping that {} is sealed: {error}; it stands sealed", seal.resident));
            }
        }
        whole
    }

    /// The seal of `resident`, where it was sealed.
    pub(crate) fn sealed(&self, resident: &ResidentId) -> Option<Seal> {
        self.view().sealed.get(resident.as_str()).cloned()
    }

    /// Why `resident`'s originals may not go now: it is sealed and its
    /// archive is not yet whole.
    pub(crate) fn keeps(&self, resident: &ResidentId) -> Option<String> {
        self.sealed(resident).filter(|seal| !seal.archived).map(|_| {
            format!("{resident} is sealed and its archive is being made; it may be deleted once the archive is whole")
        })
    }

    /// Seals the conversation `resident`, of `login`, for the event `event`:
    /// in memory, then the sidecar, then the ledger, then its own records;
    /// then what waits for it is refused, its hold published and its turn
    /// stopped, and its archive begun. One sealed before stays sealed as it
    /// was, each way written again where it was not.
    pub(crate) async fn seal(
        &self,
        node: &Arc<Node>,
        resident: &ResidentId,
        login: &LoginId,
        event: &str,
    ) -> Result<(), Failure> {
        let seal = {
            let _changing = self.changing.lock().await;
            let seal = self.sealed(resident).unwrap_or_else(|| Seal {
                resident: resident.clone(),
                login: login.clone(),
                event: event.to_string(),
                at: jiff::Timestamp::now(),
                archived: false,
            });
            node.residents.mark_sealed(resident, &seal.how());
            self.apply(|view| {
                view.sealed.entry(resident.as_str().to_string()).or_insert_with(|| seal.clone());
            });
            let world = node.world.clone();
            self.publish(&world).await?;
            let (writing, kept) = (world.clone(), seal.clone());
            fastctx_platform::task::blocking(move || {
                ledger::seal(&writing, &kept)?;
                crate::residents::write_sealed(&writing.conversation(&kept.resident), &kept.how())
            })
            .await
            .map_err(|error| Failure::new(format!("keeping that {resident} is sealed: {error}")))?;
            seal
        };
        self.changed.send_modify(|count| *count += 1);
        self.sealed_now(node, &seal).await;
        Ok(())
    }

    /// What follows a seal kept, once at it and again at every start: what
    /// waits for the conversation is refused, its hold published and its
    /// turn stopped, and its archive made where it is not yet.
    async fn sealed_now(&self, node: &Arc<Node>, seal: &Seal) {
        sweep(node, &seal.resident).await;
        if let Some((about, _)) = node.residents.about(&seal.resident)
            && let Some(dir) = crate::usage::login_dir(node, &about)
        {
            crate::usage::recheck(node, &about.host.agent, &dir).await;
        }
        if !seal.archived && self.archiving.lock().insert(seal.resident.clone()) {
            archive::begin(node, seal.clone());
        }
        stops::begin(node, &seal.resident);
    }

    /// Every seal's following made good at start: what waits refused, holds
    /// published, archives not whole made, its work stopped; and the work
    /// other machines told of stopped where it was not all yet.
    pub(crate) async fn resume_seals(&self, node: &Arc<Node>) {
        for seal in self.view().sealed.values() {
            self.sealed_now(node, seal).await;
        }
        stops::resume(node).await;
    }

    /// The archive of `resident` was made whole, or could not be begun at
    /// all: its originals may go. Kept in the ledger, then the sidecar, then
    /// memory, as letting go is.
    async fn archived(&self, node: &Arc<Node>, resident: &ResidentId) -> Result<(), Failure> {
        let _changing = self.changing.lock().await;
        self.archiving.lock().remove(resident);
        let Some(mut seal) = self.sealed(resident) else { return Ok(()) };
        seal.archived = true;
        let (world, kept) = (node.world.clone(), seal.clone());
        fastctx_platform::task::blocking(move || ledger::seal(&world, &kept))
            .await
            .map_err(|error| Failure::new(format!("keeping that {resident}'s archive is made: {error}")))?;
        let mut next = (*self.view()).clone();
        next.sealed.insert(resident.as_str().to_string(), seal.clone());
        let writing = node.world.clone();
        fastctx_platform::task::blocking(move || sidecar::publish(&writing, &next))
            .await
            .map_err(|error| Failure::new(format!("keeping what is sealed: {error}")))?;
        self.apply(|view| {
            view.sealed.insert(resident.as_str().to_string(), seal);
        });
        Ok(())
    }

    /// Forgets the seal of `resident`, deleted once its archive was whole:
    /// the ledger keeps it.
    pub(crate) async fn forget(&self, node: &Arc<Node>, resident: &ResidentId) {
        let _changing = self.changing.lock().await;
        if self.sealed(resident).is_none() {
            return;
        }
        self.apply(|view| {
            view.sealed.remove(resident.as_str());
        });
        if let Err(failure) = self.publish(&node.world).await {
            node.log.line(format_args!("forgetting that {resident} was sealed: {}", failure.message));
        }
    }

    /// `settle`, where it could not be done whole at start: holding the
    /// change, and every hold published again after.
    pub(crate) async fn settle_late(&self, node: &Arc<Node>) {
        if self.settled.load(Ordering::Acquire) {
            return;
        }
        {
            let _changing = self.changing.lock().await;
            let (world, log) = (node.world.clone(), node.log.clone());
            let risk = node.clone();
            fastctx_platform::task::blocking(move || risk.risk.settle(&world, &log, &risk.residents)).await;
        }
        self.changed.send_modify(|count| *count += 1);
    }

    /// What is paused now.
    pub(crate) fn view(&self) -> Arc<View> {
        self.view.lock().clone()
    }

    /// Tells of each change made from now on.
    pub(crate) fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// The turn `turn` of `resident` was stopped for a pause.
    pub(crate) fn stopped(&self, resident: &ResidentId, turn: &str) {
        let mut stopped = self.stopped.lock();
        if stopped.len() >= STOPPED_KEPT {
            stopped.clear();
        }
        stopped.insert((resident.clone(), turn.to_string()));
    }

    /// Whether the turn `turn` of `resident` was stopped for a pause, told
    /// once.
    pub(crate) fn was_stopped(&self, resident: &ResidentId, turn: &str) -> bool {
        self.stopped.lock().remove(&(resident.clone(), turn.to_string()))
    }

    /// Makes `change` to the view as it stands now, in place: one made by
    /// another meanwhile stays as it was made.
    fn apply(&self, change: impl FnOnce(&mut View)) {
        let mut view = self.view.lock();
        let mut next = (**view).clone();
        change(&mut next);
        *view = Arc::new(next);
    }

    /// Follows each paused login to the directory it is known in now, where
    /// it moved (`fastctx move-login`): the pause goes with the login. Each
    /// login is looked up once however many are paused on it. Call on a
    /// thread that may block.
    pub(crate) fn follow(&self, node: &Node) {
        let view = self.view();
        if !view.any() {
            return;
        }
        let logins: BTreeSet<&LoginId> = view.pauses.values().map(|pause| &pause.login).collect();
        let mut moved: BTreeMap<LoginId, PathBuf> = BTreeMap::new();
        for login in logins {
            match crate::logins::ids::dir_of(node, login) {
                Ok(Some(dir)) => {
                    if view
                        .pauses
                        .values()
                        .any(|pause| &pause.login == login && !crate::homes::same_dir(&dir, &pause.dir))
                    {
                        moved.insert(login.clone(), dir);
                    }
                }
                Ok(None) => {}
                Err(error) => node.log.line(format_args!("finding where a paused login is: {error}")),
            }
        }
        if moved.is_empty() {
            return;
        }
        self.apply(|view| {
            for pause in view.pauses.values_mut() {
                if let Some(dir) = moved.get(&pause.login) {
                    pause.dir = dir.clone();
                }
            }
        });
    }

    /// Pauses a subject's use of the login `dir` of `agent`, known here as
    /// `login`, or lets the pause go, as `by` asks it in `ask`: once `still`
    /// says the asker may still ask it, and which subject it names as things
    /// stand, each way written in its order. How each subject's use of the
    /// login stands then.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn change(
        &self,
        node: &Arc<Node>,
        agent: &AgentName,
        dir: &Path,
        login: LoginId,
        by: HubAccount,
        ask: PauseAsk,
        still: impl Fn() -> Result<Subject, Failure>,
    ) -> Result<Vec<PauseState>, Failure> {
        let (answer, let_go) = {
            let _changing = self.changing.lock().await;
            // Judged again, and the subject read again, as it is written.
            let subject = still()?;
            let said = subjects::said_of(&subject);
            let asking = Asking {
                name: ask.op.clone(),
                by: Some(by.clone()),
                login: login.clone(),
                subject,
                pause: ask.pause,
                version: ask.version,
            };
            let cause = Cause::Holder { hub: by.hub.clone(), account: by.account.clone(), op: ask.op.clone() };
            let (answer, let_go) = self.ask_now(node, agent, dir, asking, cause).await;
            (answer, let_go.then_some(said))
        };
        self.applied(node, agent, dir, &login, let_go).await;
        answer
    }

    /// Pauses `subject`'s use of the login `dir` of `agent`, known here as
    /// `login`, for the event `event`: one event pauses a subject once
    /// however often it is told; a later event pauses it again, its version
    /// counting up.
    pub(crate) async fn trip(
        &self,
        node: &Arc<Node>,
        agent: &AgentName,
        dir: &Path,
        login: LoginId,
        subject: Subject,
        event: &str,
    ) -> Result<Vec<PauseState>, Failure> {
        let answer = {
            let _changing = self.changing.lock().await;
            let name = format!("event:{event}:{}", key(&login, &subject));
            let asking = Asking { name, by: None, login: login.clone(), subject, pause: true, version: None };
            self.ask_now(node, agent, dir, asking, Cause::Event { event: event.to_string() }).await.0
        };
        self.applied(node, agent, dir, &login, None).await;
        answer
    }

    /// Does `asking`, for `cause`, holding the change: how each subject's use
    /// of the login stands then, and whether a pause was let go.
    async fn ask_now(
        &self,
        node: &Arc<Node>,
        agent: &AgentName,
        dir: &Path,
        asking: Asking,
        cause: Cause,
    ) -> (Result<Vec<PauseState>, Failure>, bool) {
        let world = node.world.clone();
        let failed = |what: &str, error: std::io::Error| Failure::new(format!("{what}: {error}"));
        let login = asking.login.clone();
        let key = key(&login, &asking.subject);
        // A write the ledger answered with an error may be made all the same:
        // what it was asked before is waited for.
        if self.unsure.swap(false, Ordering::AcqRel) {
            let writing = world.clone();
            if let Err(error) = fastctx_platform::task::blocking(move || ledger::barrier(&writing)).await {
                self.unsure.store(true, Ordering::Release);
                return (Err(failed("waiting for what the pauses' ledger was asked", error)), false);
            }
        }
        let read = {
            let (world, name, key) = (world.clone(), asking.name.clone(), key.clone());
            fastctx_platform::task::blocking(move || ledger::both(&world, &name, &key)).await
        };
        let (done, kept) = match read {
            Ok(read) => read,
            Err(error) => return (Err(failed("reading the pauses' ledger", error)), false),
        };
        let here = self.view().pauses.get(&key).cloned();
        // Made before in memory alone, its ledger write having failed: done.
        let done = done
            .or_else(|| here.as_ref().and_then(|here| here.asked.clone()).filter(|asked| asked.name == asking.name));
        // The same name made before of another subject, in memory alone: of
        // something else, whatever its ledger write did.
        if done.is_none()
            && self.view().pauses.iter().any(|(other, pause)| {
                *other != key && pause.asked.as_ref().is_some_and(|asked| asked.name == asking.name)
            })
        {
            return (
                Err(Failure::new(format!("the asking {} was made before, of something else", asking.name))),
                false,
            );
        }
        // Every way made to agree first, as the newer of memory and the
        // ledger has it, its asking with it.
        let let_go = match self.converge(&world, &key, here.as_ref(), kept.as_ref()).await {
            Ok(let_go) => let_go,
            Err(error) => {
                self.unsure.store(true, Ordering::Release);
                return (Err(error), false);
            }
        };
        if let Some(done) = done {
            if done != asking {
                return (
                    Err(Failure::new(format!("the asking {} was made before, of something else", asking.name))),
                    let_go,
                );
            }
            return (self.answer_now(&world, &login, &key).await, let_go);
        }
        let current = match (here.map(|here| here.state), kept.map(|kept| kept.state)) {
            (Some(here), Some(kept)) => Some(if newer(&kept, &here) { kept } else { here }),
            (here, kept) => here.or(kept),
        };
        let now = jiff::Timestamp::now();
        let state = match (current, asking.pause) {
            // Paused anew, paused before or not: a later version, so letting go
            // of the one before is refused.
            (current, true) => PauseState {
                subject: asking.subject.clone(),
                version: current.map_or(1, |current| current.version + 1),
                paused: true,
                since: now,
                cause,
            },
            (Some(current), false) if current.paused => {
                if asking.version != Some(current.version) {
                    return (
                        Err(Failure::not_run(format!(
                            "the pause was set again after the one asked to be let go: it is now its version {}",
                            current.version
                        ))),
                        let_go,
                    );
                }
                PauseState { paused: false, since: now, cause, ..current }
            }
            (_, false) => {
                // Nothing to let go: the asking is kept, so it is done once.
                let (writing, asking) = (world.clone(), asking.clone());
                if let Err(error) =
                    fastctx_platform::task::blocking(move || ledger::asked_done(&writing, &asking)).await
                {
                    self.unsure.store(true, Ordering::Release);
                    return (Err(failed("keeping the asking", error)), let_go);
                }
                return (self.answer_now(&world, &login, &key).await, let_go);
            }
        };
        let pause =
            Pause { login: login.clone(), agent: agent.clone(), dir: dir.to_path_buf(), state, asked: Some(asking) };
        let letting_go = !pause.state.paused;
        let written =
            if letting_go { self.loosen(&world, &key, &pause).await } else { self.tighten(&world, &key, &pause).await };
        match written {
            Ok(()) => (Ok(self.answered(&login, Some(&pause.state))), let_go || letting_go),
            Err(error) => {
                self.unsure.store(true, Ordering::Release);
                (Err(error), let_go)
            }
        }
    }

    /// Pauses in memory, then in the sidecar, then in the ledger: where one
    /// fails, those before it stay tightened, the asking with them.
    async fn tighten(&self, world: &fastctx_types::layout::WorldDir, key: &str, pause: &Pause) -> Result<(), Failure> {
        self.apply(|view| {
            view.pauses.insert(key.to_string(), pause.clone());
        });
        self.publish(world).await?;
        let (writing, pause) = (world.clone(), pause.clone());
        fastctx_platform::task::blocking(move || ledger::write(&writing, &pause))
            .await
            .map_err(|error| Failure::new(format!("keeping the pause: {error}")))
    }

    /// Lets go in the ledger, then in the sidecar, then in memory: where one
    /// fails, those after it stay tightened.
    async fn loosen(&self, world: &fastctx_types::layout::WorldDir, key: &str, pause: &Pause) -> Result<(), Failure> {
        let (writing, kept) = (world.clone(), pause.clone());
        fastctx_platform::task::blocking(move || ledger::write(&writing, &kept))
            .await
            .map_err(|error| Failure::new(format!("keeping the letting go: {error}")))?;
        self.loosen_after_ledger(world, key).await
    }

    /// Lets the pause `key` go in the sidecar, then in memory: the ledger
    /// let it go before. The sidecar is written though memory held it not,
    /// as a sidecar not written at start may.
    async fn loosen_after_ledger(&self, world: &fastctx_types::layout::WorldDir, key: &str) -> Result<(), Failure> {
        let mut next = (*self.view()).clone();
        next.pauses.remove(key);
        let writing = world.clone();
        fastctx_platform::task::blocking(move || sidecar::publish(&writing, &next))
            .await
            .map_err(|error| Failure::new(format!("keeping what is paused: {error}")))?;
        self.apply(|view| {
            view.pauses.remove(key);
        });
        Ok(())
    }

    /// Publishes the sidecar as memory holds what is paused now.
    async fn publish(&self, world: &fastctx_types::layout::WorldDir) -> Result<(), Failure> {
        let (view, writing) = (self.view(), world.clone());
        fastctx_platform::task::blocking(move || sidecar::publish(&writing, &view))
            .await
            .map_err(|error| Failure::new(format!("keeping what is paused: {error}")))
    }

    /// Writes the newer of what memory (`here`) and the ledger (`kept`) hold
    /// of the pause `key` to the ways that hold it older, each in its order,
    /// the sidecar too where they agree and it does not: whether a pause was
    /// let go in memory.
    async fn converge(
        &self,
        world: &fastctx_types::layout::WorldDir,
        key: &str,
        here: Option<&Pause>,
        kept: Option<&Pause>,
    ) -> Result<bool, Failure> {
        match (here, kept) {
            (here, Some(kept)) if here.is_none_or(|here| newer(&kept.state, &here.state)) => {
                if kept.state.paused {
                    self.apply(|view| {
                        view.pauses.insert(key.to_string(), kept.clone());
                    });
                    self.publish(world).await?;
                    Ok(false)
                } else {
                    self.loosen_after_ledger(world, key).await?;
                    Ok(here.is_some())
                }
            }
            (Some(here), kept) if kept.is_none_or(|kept| newer(&here.state, &kept.state)) => {
                self.publish(world).await?;
                let (writing, here) = (world.clone(), here.clone());
                fastctx_platform::task::blocking(move || ledger::write(&writing, &here))
                    .await
                    .map_err(|error| Failure::new(format!("keeping the pause: {error}")))?;
                Ok(false)
            }
            (here, _) => {
                let (reading, key, here) = (world.clone(), key.to_string(), here.cloned());
                let agrees = fastctx_platform::task::blocking(move || {
                    sidecar::read(&reading).map(|sidecar| {
                        sidecar.pauses.get(&key).map(|pause| &pause.state) == here.as_ref().map(|pause| &pause.state)
                    })
                })
                .await
                .unwrap_or(false);
                if !agrees {
                    self.publish(world).await?;
                }
                Ok(false)
            }
        }
    }

    /// The login's holds are published and its turns stopped as what is
    /// paused now says; where a pause was let go, the words that waited for
    /// it, as it said (`let_go`), go now, not once their try's time comes.
    async fn applied(
        &self,
        node: &Arc<Node>,
        agent: &AgentName,
        dir: &Path,
        login: &LoginId,
        let_go: Option<[String; 2]>,
    ) {
        self.changed.send_modify(|count| *count += 1);
        crate::usage::recheck(node, agent, dir).await;
        let Some(said) = let_go else { return };
        let said = Arc::new(said);
        for id in node.residents.ids() {
            if let Some((about, _)) = node.residents.about(&id)
                && about.host.agent == *agent
                && match &about.login {
                    Some(born_in) => born_in == login,
                    None => {
                        crate::usage::login_dir(node, &about).is_some_and(|home| crate::homes::same_dir(&home, dir))
                    }
                }
            {
                let said = said.clone();
                crate::lifecycle::retry::due_now_where(node, &id, move |reason| said.iter().any(|said| said == reason))
                    .await;
                crate::lifecycle::retry::changed(node, &id);
            }
        }
    }

    /// The pauses in force on `login`, and `written`, the standing just
    /// written, where it is a letting go.
    fn answered(&self, login: &LoginId, written: Option<&PauseState>) -> Vec<PauseState> {
        let mut states = self.view().of(login);
        if let Some(written) = written.filter(|written| !written.paused) {
            states.push(written.clone());
        }
        states
    }

    /// The pauses in force on `login` as things stand, and how the pause
    /// `key` stands in the ledger where it is let go.
    async fn answer_now(
        &self,
        world: &fastctx_types::layout::WorldDir,
        login: &LoginId,
        key: &str,
    ) -> Result<Vec<PauseState>, Failure> {
        if self.view().pauses.contains_key(key) {
            return Ok(self.answered(login, None));
        }
        let (reading, key) = (world.clone(), key.to_string());
        let kept = fastctx_platform::task::blocking(move || ledger::pause(&reading, &key))
            .await
            .map_err(|error| Failure::new(format!("reading the pauses' ledger: {error}")))?;
        Ok(self.answered(login, kept.as_ref().map(|kept| &kept.state)))
    }
}

/// Refuses to move the conversation `conversation` off this stopped node,
/// whole or as an export, where it is sealed: by its own records, or by what
/// the sidecar keeps.
pub(crate) fn not_moved_sealed(world: &fastctx_types::layout::WorldDir, conversation: &str) -> std::io::Result<()> {
    let Ok(id) = conversation.parse::<ResidentId>() else { return Ok(()) };
    let sealed = crate::residents::read_sealed(&world.conversation(&id))?.is_some()
        || sidecar::read(world).is_ok_and(|view| view.sealed.contains_key(id.as_str()));
    if sealed {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("{id} {SEALED}; a sealed conversation is not moved to another machine"),
        ));
    }
    Ok(())
}

/// Refuses what waits for the sealed conversation `resident`, as a host's
/// refusal is reported (`lifecycle::refused`), so those who sent it stop
/// asking; what goes with a next turn is dropped. What went to its host
/// already is left to its own receipt.
async fn sweep(node: &Arc<Node>, resident: &ResidentId) {
    let directory = node.world.conversation(resident);
    let waiting = fastctx_platform::task::blocking(move || {
        crate::inbox::those(&directory, |row| row.state == fastctx_types::residents::PendingState::Waiting)
    })
    .await;
    let waiting = match waiting {
        Ok(waiting) => waiting,
        Err(error) => {
            node.log.line(format_args!("refusing what waits for sealed {resident}: {error}"));
            return;
        }
    };
    for row in waiting {
        let id = row.delivery.id.clone();
        if row.delivery.notice.along().is_some() {
            let directory = node.world.conversation(resident);
            let dropped =
                crate::delivery::local(&directory, move |directory| crate::inbox::withdraw(directory, &id)).await;
            if let Err(error) = dropped {
                node.log.line(format_args!("dropping what waited for sealed {resident}: {error}"));
            }
            continue;
        }
        let refused =
            crate::lifecycle::refused::reject(node, resident, &id, crate::residents::sealed_refusal(resident)).await;
        if let Err(failure) = refused
            && !crate::lifecycle::refused::reported(&failure)
        {
            node.log.line(format_args!("refusing {id}, which waited for sealed {resident}: {}", failure.message));
        }
    }
}

/// Whether `ours` is newer than `kept`: a later version, or the same one
/// let go where it was paused.
fn newer(ours: &PauseState, kept: &PauseState) -> bool {
    ours.version > kept.version || (ours.version == kept.version && !ours.paused && kept.paused)
}
