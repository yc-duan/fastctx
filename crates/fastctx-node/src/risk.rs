//! Pauses of a subject's use of a login (`agent-pause-risk-control`): an
//! account's use of an agent's login on this machine, or this machine's own
//! use of it. A pause holds as a usage hold holds (`usage::hold`,
//! `assists`): the subject's turns on the login are not let in and what is
//! for them waits, the hold file keeps a running one from asking the model
//! again, and a running turn is stopped.
//!
//! What is paused is kept three ways: in memory, as one view swapped whole
//! that every check reads without waiting; in a sidecar file the node reads
//! before it recovers anything (`sidecar`); and in the node's ledger
//! (`ledger`). Pausing tightens them in that order and letting go loosens
//! them the other way, so a running node never holds less than its ledger
//! says, and one that starts holds at least what it held when it stopped.

mod hands;
mod ledger;
mod sidecar;
mod subjects;

pub(crate) use hands::{answer, ask};
pub(crate) use subjects::{holding, refusal, said};

use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::AgentName;
use fastctx_types::ipc::Failure;
use fastctx_types::logins::LoginId;
use fastctx_types::risk::{Cause, PauseAsk, PauseState, Subject};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What is paused, as one whole.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct View {
    /// Every subject's pause on every login, paused or let go, by `key`.
    pub(crate) pauses: BTreeMap<String, Pause>,
}

/// A subject's pause on a login, paused or let go.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pause {
    pub(crate) login: LoginId,
    pub(crate) agent: AgentName,
    /// The login's directory: what a conversation's login is held against,
    /// followed where the login moves (`Risk::follow`).
    pub(crate) dir: PathBuf,
    pub(crate) state: PauseState,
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

    /// The pause holding `subject` in `agent`'s login in `dir`.
    pub(crate) fn holds(&self, agent: &AgentName, dir: &Path, subject: &Subject) -> Option<&Pause> {
        self.pauses.values().find(|pause| {
            pause.state.paused
                && pause.agent == *agent
                && crate::homes::same_dir(&pause.dir, dir)
                && pause.state.subject.covers(subject)
        })
    }

    /// How each subject's use of `login` stands.
    pub(crate) fn of(&self, login: &LoginId) -> Vec<PauseState> {
        self.pauses.values().filter(|pause| &pause.login == login).map(|pause| pause.state.clone()).collect()
    }
}

/// The pauses here, as the three ways keep them.
pub(crate) struct Risk {
    view: Mutex<Arc<View>>,
    /// One pausing or letting go at a time, through all three ways.
    changing: tokio::sync::Mutex<()>,
}

impl Risk {
    /// The pauses as the sidecar keeps them, read before anything is
    /// recovered: a node that starts holds at least what it held.
    pub(crate) fn load(world: &fastctx_types::layout::WorldDir, log: &crate::log::Log) -> Self {
        let view = sidecar::read(world).unwrap_or_else(|error| {
            log.line(format_args!("reading what is paused here: {error}; the ledger is read for it"));
            View::default()
        });
        Self { view: Mutex::new(Arc::new(view)), changing: tokio::sync::Mutex::new(()) }
    }

    /// Takes in what the ledger holds that the sidecar did not, by version:
    /// a letting go the ledger kept is newer than the pause it let go, a
    /// pause the sidecar kept that never reached the ledger is written to it.
    /// Called once at start, after the world's records are in place and
    /// before any conversation is recovered.
    pub(crate) fn settle(&self, world: &fastctx_types::layout::WorldDir, log: &crate::log::Log) {
        let kept = match ledger::pauses(world) {
            Ok(kept) => kept,
            Err(error) => {
                log.line(format_args!("reading the pauses' ledger: {error}; what the sidecar holds stands"));
                return;
            }
        };
        let mut view = (**self.view.lock()).clone();
        let mut unwritten = Vec::new();
        for pause in kept.values() {
            let key = key(&pause.login, &pause.state.subject);
            match view.pauses.get(&key) {
                Some(here) if newer(&here.state, &pause.state) => unwritten.push(here.clone()),
                Some(here) if here == pause => {}
                _ => {
                    view.pauses.insert(key, pause.clone());
                }
            }
        }
        for (key, pause) in &view.pauses {
            if !kept.contains_key(key) {
                unwritten.push(pause.clone());
            }
        }
        for pause in unwritten {
            if let Err(error) = ledger::write(world, &pause, None) {
                log.line(format_args!("keeping a pause in the ledger: {error}; it stands as the sidecar holds it"));
            }
        }
        if let Err(error) = sidecar::publish(world, &view) {
            log.line(format_args!("keeping what is paused here: {error}"));
        }
        *self.view.lock() = Arc::new(view);
    }

    /// What is paused now.
    pub(crate) fn view(&self) -> Arc<View> {
        self.view.lock().clone()
    }

    /// Follows each paused login to the directory it is known in now, where
    /// it moved (`fastctx move-login`): the pause goes with the login. Call
    /// on a thread that may block.
    pub(crate) fn follow(&self, node: &Node) {
        let view = self.view();
        let mut moved = Vec::new();
        for (key, pause) in view.pauses.iter().filter(|(_, pause)| pause.state.paused) {
            match crate::logins::ids::dir_of(node, &pause.login) {
                Ok(Some(dir)) if !crate::homes::same_dir(&dir, &pause.dir) => moved.push((key.clone(), dir)),
                Ok(_) => {}
                Err(error) => node.log.line(format_args!("finding where a paused login is: {error}")),
            }
        }
        if moved.is_empty() {
            return;
        }
        let mut view = (*self.view()).clone();
        for (key, dir) in moved {
            if let Some(pause) = view.pauses.get_mut(&key) {
                pause.dir = dir;
            }
        }
        *self.view.lock() = Arc::new(view);
    }

    /// Pauses `subject`'s use of the login `dir` of `agent`, known here as
    /// `login`, or lets the pause go, as `ask` asks: once `still` says the
    /// asker may still ask it, each way written in its order. How each
    /// subject's use of the login stands then.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn change(
        &self,
        node: &Arc<Node>,
        agent: &AgentName,
        dir: &Path,
        login: LoginId,
        subject: Subject,
        ask: PauseAsk,
        cause: Cause,
        still: impl Fn() -> Result<(), Failure>,
    ) -> Result<Vec<PauseState>, Failure> {
        let _changing = self.changing.lock().await;
        let world = node.world.clone();
        let failed = |what: &str, error: std::io::Error| Failure::new(format!("{what}: {error}"));
        // An asking made before is answered as it stands.
        let op = ledger::Op { login: login.clone(), subject: subject.clone(), pause: ask.pause, version: ask.version };
        let done = {
            let (world, name) = (world.clone(), ask.op.clone());
            fastctx_platform::task::blocking(move || ledger::op(&world, &name)).await
        }
        .map_err(|error| failed("reading the pauses' ledger", error))?;
        if let Some(done) = done {
            if done != op {
                return Err(Failure::new(format!("the asking {} was made before, of something else", ask.op)));
            }
            return Ok(self.view().of(&login));
        }
        // Judged again as it is written.
        still()?;
        let key = key(&login, &subject);
        let now = jiff::Timestamp::now();
        let current = self.view().pauses.get(&key).cloned();
        let state = match (&current, ask.pause) {
            (Some(pause), true) if pause.state.paused => pause.state.clone(),
            (current, true) => PauseState {
                subject: subject.clone(),
                version: current.as_ref().map_or(1, |pause| pause.state.version + 1),
                paused: true,
                since: now,
                cause,
            },
            (Some(pause), false) if pause.state.paused => {
                if ask.version != Some(pause.state.version) {
                    return Err(Failure::not_run(format!(
                        "the pause was set again after the one asked to be let go: it is now its version {}",
                        pause.state.version
                    )));
                }
                PauseState { paused: false, since: now, cause, ..pause.state.clone() }
            }
            (Some(pause), false) => pause.state.clone(),
            (None, false) => {
                // Nothing to let go: the asking is kept, so it is done once.
                let (world, name) = (world.clone(), ask.op.clone());
                fastctx_platform::task::blocking(move || ledger::done(&world, &name, &op))
                    .await
                    .map_err(|error| failed("keeping the asking", error))?;
                return Ok(self.view().of(&login));
            }
        };
        let pause = Pause { login: login.clone(), agent: agent.clone(), dir: dir.to_path_buf(), state };
        let mut next = (*self.view()).clone();
        next.pauses.insert(key, pause.clone());
        let next = Arc::new(next);
        let write = {
            let (world, pause, name, op) = (world.clone(), pause.clone(), ask.op.clone(), op.clone());
            move || ledger::write(&world, &pause, Some((&name, &op)))
        };
        let publish = {
            let (world, next) = (world.clone(), next.clone());
            move || sidecar::publish(&world, &next)
        };
        if pause.state.paused {
            // Tightened first in memory, last in the ledger: none of it is
            // loosened again where a later way could not be written.
            *self.view.lock() = next.clone();
            fastctx_platform::task::blocking(publish).await.map_err(|error| failed("keeping what is paused", error))?;
            fastctx_platform::task::blocking(write).await.map_err(|error| failed("keeping the pause", error))?;
        } else {
            fastctx_platform::task::blocking(write).await.map_err(|error| failed("keeping the letting go", error))?;
            fastctx_platform::task::blocking(publish).await.map_err(|error| failed("keeping what is paused", error))?;
            *self.view.lock() = next.clone();
        }
        // The login's holds are looked at again; what waited goes on where
        // the pause was let go.
        crate::usage::recheck(node, agent, dir).await;
        if !pause.state.paused {
            for id in node.residents.ids() {
                if let Some((about, _)) = node.residents.about(&id)
                    && about.host.agent == *agent
                    && crate::usage::login_dir(node, &about).is_some_and(|home| crate::homes::same_dir(&home, dir))
                {
                    crate::lifecycle::retry::changed(node, &id);
                }
            }
        }
        Ok(next.of(&login))
    }
}

/// Whether `ours` is newer than `kept`: a later version, or the same one
/// let go where it was paused.
fn newer(ours: &PauseState, kept: &PauseState) -> bool {
    ours.version > kept.version || (ours.version == kept.version && !ours.paused && kept.paused)
}
