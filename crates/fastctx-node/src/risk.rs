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
//! says, and one that starts holds at least what it held when it stopped
//! (`settle`). An asking found done in any way is not done again; it is
//! answered as things stand (`asking`).
//!
//! A conversation Claude's safety classifier stopped is sealed for good
//! (`seals`): it takes nothing new again, as one archived takes nothing, and
//! it is never brought back. The seal is kept the same ways, tightened in
//! the same order, and last in the conversation's own records; what waited
//! for it is refused, and its records are archived (`archive`), its
//! originals kept from going until the archive is whole. The work it set
//! going stops for good, here and on other machines (`stops`).
//!
//! A holder of the machine may turn this automatic part off for a login
//! (`auto`): an event on it is still kept, and nothing is done for it.

mod archive;
mod asking;
mod auto;
mod hands;
mod ledger;
mod observe;
mod offline;
mod reading;
mod seals;
mod settle;
mod sidecar;
mod stops;
mod subjects;
mod told;

pub(crate) use hands::{answer, answer_auto, ask, ask_auto, pauses_seen, pauses_seen_by};
pub(crate) use observe::{Report as RefusedTurn, refused as observed_refusal, watch as observe};
pub(crate) use reading::{answer as answer_archive, clear_readings, read as read_archive};
pub(crate) use seals::not_moved_sealed;
pub(crate) use stops::{born_for, stop_again, told as source_stopped};
pub(crate) use subjects::{born_refusal, holding, refusal, said, subjects_of};
pub(crate) use told::{answer as answer_events, read as read_events};

use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::access::HubAccount;
use fastctx_types::logins::LoginId;
use fastctx_types::risk::{PauseState, Subject};
use fastctx_types::{AgentName, ResidentId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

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
    /// How a holder last set the classifier's automatic pausing of each
    /// login, by the login: on where none did (`auto`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) auto: BTreeMap<String, auto::AutoSet>,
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
    /// How often its archive, made whole, was found not to hold what it
    /// says and was to be made again: of two ways that keep it differently,
    /// the one that counts more stands (`Seal::merged`).
    #[serde(default, skip_serializing_if = "stops::is_zero")]
    pub(crate) remade: u32,
    /// Its originals were being deleted as it was sealed, a deletion having
    /// gone past its last look: its archive holds what was left of them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) deleting: bool,
    /// For whom its conversation worked as it was sealed: the other machines
    /// are told so that its work stops, though it is deleted since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) acting: Option<fastctx_types::access::Acting>,
    /// Its name as it was sealed, where it had one: what a holder reads of
    /// it by (`told`), though it is deleted since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
}

impl Seal {
    fn how(&self) -> fastctx_types::risk::Sealed {
        fastctx_types::risk::Sealed { at: self.at, event: self.event.clone(), login: Some(self.login.clone()) }
    }

    /// Of two ways' keeping of one conversation's seal, what stands: the
    /// event and time of `kept`; of the same event, the keeping made again
    /// more often, and of two made again as often, an archive either keeps
    /// as made stays made; for whom it worked and its name, kept by either,
    /// are kept. A keeping of another event changes nothing.
    pub(crate) fn merged(kept: &Seal, other: &Seal) -> Seal {
        if kept.event != other.event {
            return kept.clone();
        }
        let acting = kept.acting.clone().or_else(|| other.acting.clone());
        let name = kept.name.clone().or_else(|| other.name.clone());
        match other.remade.cmp(&kept.remade) {
            std::cmp::Ordering::Greater => {
                Seal { archived: other.archived, remade: other.remade, acting, name, ..kept.clone() }
            }
            std::cmp::Ordering::Equal => {
                Seal { archived: kept.archived || other.archived, acting, name, ..kept.clone() }
            }
            std::cmp::Ordering::Less => Seal { acting, name, ..kept.clone() },
        }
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
    /// When it was asked: where one pause ends and the next begins, as a
    /// holder reads them (`told`). None of one kept before this was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) at: Option<jiff::Timestamp>,
}

/// The conversation `resident` as the archive of its seal on `login` keeps
/// it: none where it was not sealed here on that login, where its archive
/// keeps none of it, or where what it keeps is of another conversation or
/// login. A session of the same id in another login is another's.
pub(crate) fn archived_about(
    world: &fastctx_types::layout::WorldDir,
    resident: &ResidentId,
    login: &LoginId,
) -> std::io::Result<Option<fastctx_types::residents::About>> {
    let Some(seal) = ledger::seal_of(world, resident)?.filter(|seal| seal.login == *login) else { return Ok(None) };
    let path = archive::of_login(world, &seal.login).join(archive::name(&seal)).join("about.json");
    let about: fastctx_types::residents::About = match fastctx_platform::disk::read(&path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(about) => about,
            Err(_) => return Ok(None),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if about.id != *resident || about.login.as_ref().is_some_and(|login| *login != seal.login) {
        return Ok(None);
    }
    Ok(Some(about))
}

/// How long an archive's part left untouched is still taken to be made.
const MAKING_AT_MOST: std::time::Duration = std::time::Duration::from_secs(600);

/// How the seal of `resident`, deleted since, stands for an event of
/// `login`.
pub(crate) enum SealOfGone {
    /// Sealed in another login: not that event's conversation.
    Other,
    /// Its archive is being made yet: what it keeps is read once it is.
    Making,
    /// Neither: what was made, if anything, is read (`archived_about`).
    Else,
}

/// How the seal of `resident` stands for an event of `login`, by the ledger
/// and what is on disk of its archive; `making` where this node is making it.
pub(crate) fn seal_of_gone(
    world: &fastctx_types::layout::WorldDir,
    resident: &ResidentId,
    login: &LoginId,
    making: bool,
) -> std::io::Result<SealOfGone> {
    let Some(seal) = ledger::seal_of(world, resident)? else { return Ok(SealOfGone::Else) };
    if seal.login != *login {
        return Ok(SealOfGone::Other);
    }
    let (base, name) = (archive::of_login(world, &seal.login), archive::name(&seal));
    // Being made, by this node or as something written under its part
    // lately shows: one a making ended by a restart left is not waited for.
    if !seal.archived
        && !fastctx_platform::disk::is_there(base.join(&name))
        && (making || written_lately(&base.join(format!("{name}.part")), MAKING_AT_MOST))
    {
        return Ok(SealOfGone::Making);
    }
    Ok(SealOfGone::Else)
}

/// Whether anything under `dir` was written within `within`: a file written
/// deep in it leaves the directories above it as they were, so each is
/// looked at, so many and no more; none of those written lately, it was not.
fn written_lately(dir: &std::path::Path, within: std::time::Duration) -> bool {
    const AT_MOST: usize = 10_000;
    let recent =
        |metadata: &std::fs::Metadata| metadata.modified().is_ok_and(|at| at.elapsed().is_ok_and(|age| age < within));
    let Ok(top) = fastctx_platform::disk::metadata(dir) else { return false };
    if recent(&top) {
        return true;
    }
    let (mut below, mut looked) = (vec![dir.to_path_buf()], 0);
    while let Some(dir) = below.pop() {
        let Ok(entries) = fastctx_platform::disk::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            looked += 1;
            if looked > AT_MOST {
                return false;
            }
            let Ok(metadata) = entry.metadata() else { continue };
            if recent(&metadata) {
                return true;
            }
            if metadata.is_dir() {
                below.push(entry.path());
            }
        }
    }
    false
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
    /// One pausing, letting go or sealing at a time, through every way.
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
    pub(crate) reported: Mutex<observe::Joining>,
    /// The events the host's word could not do all for, taken up again by
    /// the observer.
    pub(crate) redo: Mutex<BTreeSet<String>>,
    /// The host's words that could not be taken in whole, told again.
    pub(crate) reports: Mutex<Vec<observe::Report>>,
    /// The conversations whose archive is being made: one making each.
    archiving: Mutex<HashSet<ResidentId>>,
    /// The conversations whose originals are being deleted, a deletion
    /// having gone past its last look (`Deleting`), with how many such.
    deleting: Mutex<HashMap<ResidentId, usize>>,
    /// Sealed or stopped conversations what waited for was not all refused:
    /// refused again (`make_good`).
    unswept: Mutex<HashMap<ResidentId, seals::Again>>,
    /// Seals not kept in every way yet: kept again (`make_good`).
    unkept: Mutex<HashMap<ResidentId, seals::Again>>,
    /// The conversations whose work is being stopped now, by `stops::key`.
    running_stops: Mutex<HashMap<String, bool>>,
    /// Words for a sealed or stopped conversation whose refusal failed, maybe
    /// after it was kept: refused again by the next sweep.
    unfinished: Mutex<HashSet<(ResidentId, fastctx_types::NoticeId)>>,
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
            reports: Mutex::new(Vec::new()),
            archiving: Mutex::new(HashSet::new()),
            deleting: Mutex::new(HashMap::new()),
            unswept: Mutex::new(HashMap::new()),
            unkept: Mutex::new(HashMap::new()),
            running_stops: Mutex::new(HashMap::new()),
            unfinished: Mutex::new(HashSet::new()),
        }
    }

    /// What is paused now.
    pub(crate) fn view(&self) -> Arc<View> {
        self.view.lock().clone()
    }

    /// Tells of each change made from now on.
    pub(crate) fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// The pauses in force on the login `dir` of `agent`.
    pub(crate) fn pauses_at(&self, agent: &str, dir: &Path) -> Vec<PauseState> {
        self.view()
            .pauses
            .values()
            .filter(|pause| {
                pause.state.paused && pause.agent.as_str() == agent && crate::homes::same_dir(&pause.dir, dir)
            })
            .map(|pause| pause.state.clone())
            .collect()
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

    /// Publishes the sidecar as memory holds what is paused now.
    async fn publish(&self, world: &fastctx_types::layout::WorldDir) -> Result<(), fastctx_types::ipc::Failure> {
        let (view, writing) = (self.view(), world.clone());
        fastctx_platform::task::blocking(move || sidecar::publish(&writing, &view))
            .await
            .map_err(|error| fastctx_types::ipc::Failure::new(format!("keeping what is paused: {error}")))
    }

    /// Follows each paused login to the directory it is known in now, where
    /// it moved (`fastctx move-login`): the pause goes with the login. Each
    /// login is looked up once however many are paused on it. Call on a
    /// thread that may block.
    pub(crate) fn follow(&self, node: &Node) {
        let view = self.view();
        if !view.any() && view.auto.is_empty() {
            return;
        }
        let logins: BTreeSet<&LoginId> =
            view.pauses.values().map(|pause| &pause.login).chain(view.auto.values().map(|set| &set.login)).collect();
        let mut moved: BTreeMap<LoginId, PathBuf> = BTreeMap::new();
        for login in logins {
            match crate::logins::ids::dir_of(node, login) {
                Ok(Some(dir)) => {
                    if view
                        .pauses
                        .values()
                        .map(|pause| (&pause.login, &pause.dir))
                        .chain(view.auto.values().map(|set| (&set.login, &set.dir)))
                        .any(|(of, kept)| of == login && !crate::homes::same_dir(&dir, kept))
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
            for set in view.auto.values_mut() {
                if let Some(dir) = moved.get(&set.login) {
                    set.dir = dir.clone();
                }
            }
        });
    }
}

/// Whether `ours` is newer than `kept`: a later version, or the same one
/// let go where it was paused.
fn newer(ours: &PauseState, kept: &PauseState) -> bool {
    ours.version > kept.version || (ours.version == kept.version && !ours.paused && kept.paused)
}
