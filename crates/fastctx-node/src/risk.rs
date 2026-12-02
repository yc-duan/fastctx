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
//! too, and every asking a holder made. Pausing tightens them in that order
//! and letting go loosens them the other way, so a running node never holds
//! less than its ledger says, and one that starts holds at least what it
//! held when it stopped. Where the ways part, as a write that failed or a
//! node that stopped between two of them leaves them, whichever keeps a
//! subject's newer standing is written to the others: for every subject
//! once the ledger can be read at start, and for one subject where the
//! asking that changed it is made again.

mod hands;
mod ledger;
mod sidecar;
mod subjects;

pub(crate) use hands::{answer, ask};
pub(crate) use subjects::{born_refusal, holding, refusal, said, said_by_pause};

use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::AgentName;
use fastctx_types::access::HubAccount;
use fastctx_types::ipc::Failure;
use fastctx_types::logins::LoginId;
use fastctx_types::risk::{Cause, PauseAsk, PauseState, Subject};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What is paused, as one whole: every pause in force, by `key`. One let go
/// is kept in the ledger alone.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct View {
    pub(crate) pauses: BTreeMap<String, Pause>,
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
    /// found in the sidecar alone is written to the ledger with its asking,
    /// so that asking made again is known as done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) asked: Option<Asking>,
}

/// An asking a holder made, as it was asked: the same name asked again with
/// the same is done once; with anything else, or by anyone else, it is
/// refused.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Asking {
    pub(crate) name: String,
    pub(crate) by: HubAccount,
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
        !self.pauses.is_empty()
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
            .find(|(_, pause)| pause.agent == *agent && pause.state.subject.covers(subject))
    }

    /// The pause holding `subject` in `agent`'s login in `dir`: what holds a
    /// conversation that knows not the name of its login.
    pub(crate) fn holds_dir(&self, agent: &AgentName, dir: &Path, subject: &Subject) -> Option<(&String, &Pause)> {
        self.pauses.iter().find(|(_, pause)| {
            pause.agent == *agent && crate::homes::same_dir(&pause.dir, dir) && pause.state.subject.covers(subject)
        })
    }

    /// Whether the pause `key` still stands as its version `version`.
    pub(crate) fn stands(&self, key: &str, version: u64) -> bool {
        self.pauses.get(key).is_some_and(|pause| pause.state.version == version)
    }

    /// The pauses in force on `login`.
    pub(crate) fn of(&self, login: &LoginId) -> Vec<PauseState> {
        self.pauses.values().filter(|pause| &pause.login == login).map(|pause| pause.state.clone()).collect()
    }
}

/// The pauses here, as the three ways keep them.
pub(crate) struct Risk {
    view: Mutex<Arc<View>>,
    /// One pausing or letting go at a time, through all three ways.
    changing: tokio::sync::Mutex<()>,
    /// Counts the changes made, for what publishes the holds to look again.
    changed: tokio::sync::watch::Sender<u64>,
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
        }
    }

    /// Takes in what the ledger holds against what the sidecar did, subject
    /// by subject, by version: a letting go or a later pause the ledger kept
    /// stands, and a pause the sidecar kept that never reached the ledger is
    /// written to it with its asking. Called once at start, once the node's
    /// records can be read and before any conversation is recovered.
    pub(crate) fn settle(&self, world: &fastctx_types::layout::WorldDir, log: &crate::log::Log) {
        let kept = match ledger::pauses(world) {
            Ok(kept) => kept,
            Err(error) => {
                log.line(format_args!("reading the pauses' ledger: {error}; what the sidecar holds stands"));
                return;
            }
        };
        let view = self.view();
        let mut next = (*view).clone();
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
                log.line(format_args!("keeping a pause in the ledger: {error}; it stands as the sidecar holds it"));
            }
        }
        if next != *view
            && let Err(error) = sidecar::publish(world, &next)
        {
            log.line(format_args!("keeping what is paused here: {error}"));
        }
        *self.view.lock() = Arc::new(next);
    }

    /// What is paused now.
    pub(crate) fn view(&self) -> Arc<View> {
        self.view.lock().clone()
    }

    /// Tells of each change made from now on.
    pub(crate) fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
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
        let _changing = self.changing.lock().await;
        let world = node.world.clone();
        let failed = |what: &str, error: std::io::Error| Failure::new(format!("{what}: {error}"));
        // Judged again, and the subject read again, as it is written.
        let subject = still()?;
        let key = key(&login, &subject);
        let asking = Asking {
            name: ask.op.clone(),
            by: by.clone(),
            login: login.clone(),
            subject: subject.clone(),
            pause: ask.pause,
            version: ask.version,
        };
        let (done, kept) = {
            let (world, name, key) = (world.clone(), ask.op.clone(), key.clone());
            fastctx_platform::task::blocking(move || {
                Ok::<_, std::io::Error>((ledger::asked(&world, &name)?, ledger::pause(&world, &key)?))
            })
            .await
        }
        .map_err(|error| failed("reading the pauses' ledger", error))?;
        if let Some(done) = done {
            if done != asking {
                return Err(Failure::new(format!("the asking {} was made before, of something else", ask.op)));
            }
            // Made before: what kept it from standing in every way then is
            // made good now, and it is answered as it stands.
            let converged = self.converge(&world, &key, kept.as_ref()).await;
            self.applied(node, agent, dir, &login, kept.as_ref().is_some_and(|kept| !kept.state.paused)).await;
            converged?;
            return Ok(self.answered(&login, kept.as_ref().map(|kept| &kept.state)));
        }
        let here = self.view().pauses.get(&key).map(|pause| pause.state.clone());
        let current = match (here, kept.map(|kept| kept.state)) {
            (Some(here), Some(kept)) => Some(if newer(&kept, &here) { kept } else { here }),
            (here, kept) => here.or(kept),
        };
        let cause = Cause::Holder { hub: by.hub.clone(), account: by.account.clone(), op: ask.op.clone() };
        let now = jiff::Timestamp::now();
        let state = match (current, ask.pause) {
            // Paused anew, paused before or not: a later version, so letting go
            // of the one before is refused.
            (current, true) => PauseState {
                subject: subject.clone(),
                version: current.map_or(1, |current| current.version + 1),
                paused: true,
                since: now,
                cause,
            },
            (Some(current), false) if current.paused => {
                if ask.version != Some(current.version) {
                    return Err(Failure::not_run(format!(
                        "the pause was set again after the one asked to be let go: it is now its version {}",
                        current.version
                    )));
                }
                PauseState { paused: false, since: now, cause, ..current }
            }
            (current, false) => {
                // Nothing to let go: the asking is kept, so it is done once.
                let (world, asking) = (world.clone(), asking.clone());
                fastctx_platform::task::blocking(move || ledger::asked_done(&world, &asking))
                    .await
                    .map_err(|error| failed("keeping the asking", error))?;
                return Ok(self.answered(&login, current.as_ref()));
            }
        };
        let pause =
            Pause { login: login.clone(), agent: agent.clone(), dir: dir.to_path_buf(), state, asked: Some(asking) };
        let let_go = !pause.state.paused;
        let written =
            if let_go { self.loosen(&world, &key, &pause).await } else { self.tighten(&world, &key, &pause).await };
        // Held on the hosts however keeping it went: a pause in memory holds
        // until the node stops, one not let go in memory still holds.
        self.applied(node, agent, dir, &login, let_go && written.is_ok()).await;
        written?;
        Ok(self.answered(&login, Some(&pause.state)))
    }

    /// Pauses in memory, then in the sidecar, then in the ledger: where one
    /// fails, those before it stay tightened.
    async fn tighten(&self, world: &fastctx_types::layout::WorldDir, key: &str, pause: &Pause) -> Result<(), Failure> {
        self.apply(|view| {
            view.pauses.insert(key.to_string(), pause.clone());
        });
        let (view, writing) = (self.view(), world.clone());
        fastctx_platform::task::blocking(move || sidecar::publish(&writing, &view))
            .await
            .map_err(|error| Failure::new(format!("keeping what is paused: {error}")))?;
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
    /// let it go before.
    async fn loosen_after_ledger(&self, world: &fastctx_types::layout::WorldDir, key: &str) -> Result<(), Failure> {
        let mut next = (*self.view()).clone();
        if next.pauses.remove(key).is_none() {
            return Ok(());
        }
        let writing = world.clone();
        fastctx_platform::task::blocking(move || sidecar::publish(&writing, &next))
            .await
            .map_err(|error| Failure::new(format!("keeping what is paused: {error}")))?;
        self.apply(|view| {
            view.pauses.remove(key);
        });
        Ok(())
    }

    /// Writes the newer of what memory and the ledger `kept` hold of the
    /// pause `key` to the ways that hold it older, each in its order.
    async fn converge(
        &self,
        world: &fastctx_types::layout::WorldDir,
        key: &str,
        kept: Option<&Pause>,
    ) -> Result<(), Failure> {
        let here = self.view().pauses.get(key).cloned();
        match (here, kept) {
            (here, Some(kept)) if here.as_ref().is_none_or(|here| newer(&kept.state, &here.state)) => {
                if kept.state.paused {
                    self.apply(|view| {
                        view.pauses.insert(key.to_string(), kept.clone());
                    });
                    let (view, writing) = (self.view(), world.clone());
                    fastctx_platform::task::blocking(move || sidecar::publish(&writing, &view))
                        .await
                        .map_err(|error| Failure::new(format!("keeping what is paused: {error}")))?;
                    Ok(())
                } else {
                    self.loosen_after_ledger(world, key).await
                }
            }
            (Some(here), kept) if kept.is_none_or(|kept| newer(&here.state, &kept.state)) => {
                let (view, writing) = (self.view(), world.clone());
                fastctx_platform::task::blocking(move || sidecar::publish(&writing, &view))
                    .await
                    .map_err(|error| Failure::new(format!("keeping what is paused: {error}")))?;
                let writing = world.clone();
                fastctx_platform::task::blocking(move || ledger::write(&writing, &here))
                    .await
                    .map_err(|error| Failure::new(format!("keeping the pause: {error}")))
            }
            _ => Ok(()),
        }
    }

    /// The login's holds are published and its turns stopped as what is
    /// paused now says; where a pause was let go, what waited goes on.
    async fn applied(&self, node: &Arc<Node>, agent: &AgentName, dir: &Path, login: &LoginId, let_go: bool) {
        self.changed.send_modify(|count| *count += 1);
        crate::usage::recheck(node, agent, dir).await;
        if !let_go {
            return;
        }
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
                // What waited for the pause goes now, not once its try's
                // time comes round.
                crate::lifecycle::retry::due_now_where(node, &id, said_by_pause).await;
                crate::lifecycle::retry::changed(node, &id);
            }
        }
    }

    /// The pauses in force on `login`, and `written`, the standing just
    /// written or found, where it is a letting go.
    fn answered(&self, login: &LoginId, written: Option<&PauseState>) -> Vec<PauseState> {
        let mut states = self.view().of(login);
        if let Some(written) = written.filter(|written| !written.paused) {
            states.push(written.clone());
        }
        states
    }
}

/// Whether `ours` is newer than `kept`: a later version, or the same one
/// let go where it was paused.
fn newer(ours: &PauseState, kept: &PauseState) -> bool {
    ours.version > kept.version || (ours.version == kept.version && !ours.paused && kept.paused)
}
