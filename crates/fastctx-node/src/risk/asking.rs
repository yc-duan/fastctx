//! Pausing a subject's use of a login and letting it go, as a holder asks
//! or an event asks: each asking judged once under the change, every way
//! first made to agree as the newer of memory and the ledger has it, the
//! asking kept with what it made, and answered as things stand.

use super::{Asking, Pause, Risk, key, ledger, newer, sidecar, subjects};
use crate::Node;
use fastctx_types::AgentName;
use fastctx_types::access::HubAccount;
use fastctx_types::ipc::Failure;
use fastctx_types::logins::LoginId;
use fastctx_types::risk::{Cause, PauseAsk, PauseState, Subject};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Whether `done`, an asking made before, is the asking `asking`: the same
/// name, by the same asker, of the same login, to the same end, and of the
/// same subject, an account's opening counted the same where either knew it
/// not, as an asking sent again where a pause set without it was let go
/// names it otherwise.
fn same_asking(done: &Asking, asking: &Asking) -> bool {
    done.name == asking.name
        && done.by == asking.by
        && done.login == asking.login
        && done.pause == asking.pause
        && done.version == asking.version
        && done.subject.covers(&asking.subject)
        && asking.subject.covers(&done.subject)
}

impl Risk {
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
            let released = subject.clone();
            let asking = Asking {
                name: ask.op.clone(),
                by: Some(by.clone()),
                login: login.clone(),
                subject,
                pause: ask.pause,
                version: ask.version,
                at: Some(jiff::Timestamp::now()),
            };
            let cause = Cause::Holder { hub: by.hub.clone(), account: by.account.clone(), op: ask.op.clone() };
            let (answer, let_go) = self.ask_now(node, agent, dir, asking, cause).await;
            (answer, let_go.then_some(released))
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
            let asking = Asking {
                name,
                by: None,
                login: login.clone(),
                subject,
                pause: true,
                version: None,
                at: Some(jiff::Timestamp::now()),
            };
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
            if !same_asking(&done, &asking) {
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
    async fn applied(&self, node: &Arc<Node>, agent: &AgentName, dir: &Path, login: &LoginId, let_go: Option<Subject>) {
        crate::logins::pauses_changed(node);
        node.shown_changed();
        self.changed.send_modify(|count| *count += 1);
        crate::usage::recheck(node, agent, dir).await;
        let Some(subject) = let_go else { return };
        let said = Arc::new(subjects::said_of(&subject));
        let waiting = {
            let (node, agent, path, login) = (node.clone(), agent.clone(), dir.to_owned(), login.clone());
            fastctx_platform::task::blocking(move || {
                node.residents
                    .ids()
                    .into_iter()
                    .filter(|id| {
                        let Some((about, _)) = node.residents.about(id) else { return false };
                        if about.host.agent != agent
                            || !subjects::subjects_of(&node, &about).iter().any(|s| subject.covers(s))
                        {
                            return false;
                        }
                        match &about.login {
                            Some(born_in) => *born_in == login,
                            None => crate::usage::login_dir(&node, &about)
                                .is_some_and(|home| crate::homes::same_dir(&home, &path)),
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .await
        };
        use futures_util::StreamExt;
        futures_util::stream::iter(waiting)
            .for_each_concurrent(4, |id| {
                let said = said.clone();
                async move {
                    crate::lifecycle::retry::due_now_where(node, &id, move |reason| {
                        said.iter().any(|said| said == reason)
                    })
                    .await;
                    crate::lifecycle::retry::changed(node, &id);
                }
            })
            .await;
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
