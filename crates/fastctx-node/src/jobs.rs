//! Jobs on this machine: starting one for `run`, waiting for it within the
//! call, and noticing jobs whose supervisor is gone.
//!
//! A call waits until its job settles, the wait is over, or words come for
//! the resident who asked: an answer is how words reach a session the World
//! cannot speak into, and the moment a busy session reads them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fastctx_hands::run::allowance::Allowance;
use fastctx_hands::run::{self, LONGEST_WAIT, Launch, WAIT, record, window};
use fastctx_platform::{FileLock, is_alive, user_home, world_process_environment};
use fastctx_types::ipc::Failure;
use fastctx_types::layout::WorldDir;
use fastctx_types::residents::Action;
use fastctx_types::run::{
    Answered, Ended, EndedHow, JobRecord, OutputPiece, OutputWindow, RunReply, RunRequest, RunState,
};
use fastctx_types::{JobId, TownName};
use jiff::Timestamp;
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

use crate::Node;
mod progress;
mod reply;

/// How long a wait for a job's change goes before its record is read
/// anyway: a supervisor tells the node of a change once, and a word lost
/// on the way is not said again.
pub(crate) const BACKSTOP: Duration = Duration::from_secs(2);

/// Resolves once `job` changed as `changes` tells, `changes` may have
/// missed one, or `within` passed; the changes of other jobs pass by.
pub(crate) async fn changed_or(changes: &mut broadcast::Receiver<JobId>, job: &JobId, within: Duration) {
    let deadline = Instant::now() + within;
    loop {
        tokio::select! {
            change = changes.recv() => match change {
                Ok(changed) if changed != *job => continue,
                _ => return,
            },
            () = tokio::time::sleep_until(deadline) => return,
        }
    }
}

pub struct Jobs {
    changes: broadcast::Sender<JobId>,
    /// When a command last began here, as Unix seconds.
    began: std::sync::atomic::AtomicU64,
}

/// Whether a command began here within `window`.
pub(crate) fn lately(node: &Node, window: std::time::Duration) -> bool {
    let began = node.jobs.began.load(std::sync::atomic::Ordering::Relaxed);
    jiff::Timestamp::now().as_second().max(0) as u64 <= began.saturating_add(window.as_secs())
}

/// Whether commands run here, or one began in the last ten minutes.
pub(crate) async fn busy(node: &Node) -> bool {
    if lately(node, Duration::from_secs(10 * 60)) {
        return true;
    }
    let world = node.world.clone();
    fastctx_platform::task::blocking(move || crate::job_index::running(&world))
        .await
        .is_ok_and(|running| !running.is_empty())
}

/// Waits for the next look at the files other programs write: a minute while
/// the node is `busy`, ten otherwise, ended within a minute by a command that
/// begins meanwhile and at once by `wake`. A drill may have it wait `lab`
/// seconds instead.
pub(crate) async fn until_look(node: &std::sync::Weak<Node>, lab: Option<u64>, wake: Option<&tokio::sync::Notify>) {
    let wait = move |seconds: u64| async move {
        let span = Duration::from_secs(seconds);
        match wake {
            Some(wake) => tokio::time::timeout(span, wake.notified()).await.is_ok(),
            None => {
                tokio::time::sleep(span).await;
                false
            }
        }
    };
    if let Some(seconds) = lab {
        wait(seconds).await;
        return;
    }
    let Some(alive) = node.upgrade() else { return };
    let busy = busy(&alive).await;
    drop(alive);
    if busy {
        wait(60).await;
        return;
    }
    for _ in 0..10 {
        if wait(60).await {
            return;
        }
        let Some(alive) = node.upgrade() else { return };
        if lately(&alive, Duration::from_secs(10 * 60)) {
            return;
        }
    }
}

impl Jobs {
    pub fn new() -> Self {
        // A waiter that falls this far behind reads its job's record again,
        // so the capacity only bounds how often that happens.
        let (changes, _) = broadcast::channel(1024);
        Self { changes, began: std::sync::atomic::AtomicU64::new(0) }
    }

    /// A supervisor said its job's record changed: wake whoever waits for
    /// it, and tell its resident if it ended and that is owed.
    pub async fn changed(
        &self,
        node: &Arc<Node>,
        job: JobId,
        owner: fastctx_types::run::JobOwner,
        town: Option<TownName>,
    ) -> Result<(), Failure> {
        let path = node.world.job_record(&node.names(), town.as_ref(), &owner, &job);
        let record = read(&path).await.inspect_err(|_| {
            crate::inbox::retry_job(node, &path);
        })?;
        let _ = self.changes.send(job.clone());
        // Registration publishes Running and installs the exit watcher.
        // A PID alone adds no facts. A different node process must still
        // restore observation, even if it finds the job running.
        if record.end.is_none()
            && record.exit.is_none()
            && record.output_ended_at.is_none()
            && record.stop.is_none()
            && crate::job_watch::watching(node, &path)
        {
            fastctx_platform::readings::counter("node.jobs.pid_only").add(1);
            return Ok(());
        }
        if record.end.is_some() {
            crate::replicas::commands::answering(node, &path, &record).await;
        }
        // Noting it and measuring an ended output read whole files: they
        // run beside the runtime, which others share.
        let noting = node.clone();
        let (noted, at) = (record.clone(), path.clone());
        fastctx_platform::task::spawn_blocking(move || {
            crate::run_facts::update_job(&noting, &at)?;
            crate::activity_book::ended(&noting, &noted);
            Ok::<_, std::io::Error>(())
        })
        .await
        .map_err(|error| failure("updating call facts", std::io::Error::other(error)))?
        .map_err(|error| failure("updating call facts", error))?;
        match crate::inbox::tell_after_facts(node, &path, &record).await {
            Ok(()) => Ok(()),
            Err(error) => {
                crate::inbox::retry_job(node, &path);
                if error.kind() == std::io::ErrorKind::WouldBlock {
                    Ok(())
                } else {
                    Err(failure("telling the job's end", error))
                }
            }
        }
    }

    /// Listens for changes to jobs' records: each change names its job.
    pub(crate) fn notify(&self, job: JobId) {
        let _ = self.changes.send(job);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobId> {
        self.changes.subscribe()
    }

    /// Starts `request` for `owner` and returns at once.
    #[allow(clippy::too_many_arguments)]
    pub async fn launch(
        &self,
        node: &Arc<Node>,
        owner: fastctx_types::run::JobOwner,
        town: Option<TownName>,
        request: RunRequest,
        on: Option<(fastctx_types::run::OnJob, Option<PathBuf>)>,
        registration: Option<crate::on::Registration>,
        account: Option<fastctx_types::access::HubAccount>,
        answer_receipts: bool,
        dispatch: Option<fastctx_types::NoticeId>,
        coalesce: bool,
    ) -> Result<run::Launched, Failure> {
        self.began.store(jiff::Timestamp::now().as_second().max(0) as u64, std::sync::atomic::Ordering::Relaxed);
        crate::replicas::commands::starting(node).await;
        let _place = match owner.resident().and_then(|address| crate::data::places::of_owner(node, address)) {
            Some(place) => Some(node.places.using(&place).await),
            None => None,
        };
        // A command starts sharing its place's gate, by design: its script is
        // read by bash and its supervisor started before the place may go.
        let _through = fastctx_platform::doing::held_through("job-start");
        if let Some(address) = owner.resident() {
            if node.is_me(&address.machine) {
                node.residents.active(&address.resident)?;
            }
            // One whose work stopped for good, here or elsewhere, starts no
            // command here.
            if node.risk.stopped_source(node, address) {
                return Err(Failure::refused(format!("{address} {}", crate::risk::STOPPED)));
            }
        }
        let (world, names, executable) = (node.world.clone(), node.names(), node.fastctx.clone());
        // Counted for whom it works, within the limit the owner set for it.
        let sent_for = on.as_ref().and_then(|(on, _)| on.account.clone()).or_else(|| account.clone());
        let counted = crate::job_accounts::of(node, &owner, sent_for.as_ref());
        let share = crate::job_accounts::share_key(counted.as_ref());
        let started_for = owner.resident().cloned();
        let registering = node.clone();
        type Started = (run::Launched, Result<(), Failure>);
        let launched = fastctx_platform::task::spawn_blocking(move || -> Result<Started, Failure> {
            let starting = crate::job_accounts::start(&registering, counted)?;
            let home = user_home().map_err(|error| before_start("finding the home directory", error))?;
            let mut environment =
                world_process_environment().map_err(|error| before_start("reading the user's environment", error))?;
            // Its supervisor joins its account's share of the processors.
            if let Some(shares) = &registering.cpu_shares {
                match shares.of(&share) {
                    Ok(share) => environment.push((fastctx_platform::cpu_share::VARIABLE.into(), share)),
                    Err(error) => {
                        registering.log.line(format_args!("sharing the processors with job of {share}: {error}"))
                    }
                }
            }
            // An `on` job hands its standard error back apart from its output,
            // and reads the input that came with it (`world-run.md`).
            let (on, mode, input) = match on {
                Some((on, input)) => (Some(on), fastctx_types::run::OutputMode::Separate, input),
                None => (None, fastctx_types::run::OutputMode::Merged, None),
            };
            let launch = Launch {
                world: &world,
                names: &names,
                owner: &owner,
                town: town.as_ref(),
                request: &request,
                home: &home,
                executable: &executable,
                environment: &environment,
                on: on.as_ref(),
                account: account.as_ref(),
            };
            // Parsing starts an external bash process; unrelated conversations
            // must remain able to publish and collect their job records.
            let phase = std::time::Instant::now();
            let checked = launch.check()?;
            fastctx_platform::readings::timing("run.executor.parse").record(phase.elapsed());
            let directory = world.job_owner(&names, &owner);
            let _directories = [directory.jobs(), directory.out()]
                .iter()
                .map(|path| {
                    registering
                        .job_files
                        .hold_directory(path)
                        .ok_or_else(|| Failure::not_run("the job's directory is being collected"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let dispatch_gate = dispatch
                .as_ref()
                .zip(owner.resident())
                .map(|(dispatch, owner)| crate::run_stops::starting(&registering, owner, dispatch))
                .transpose()
                .map_err(|error| Failure::not_run(format!("finding where the run's stop would be kept: {error}")))?;
            let _dispatch = dispatch_gate.as_ref().map(|gate| gate.lock());
            let mut reserved = None;
            let launch = checked.launch_with_io_reserved(
                mode,
                input.as_deref(),
                |job, path| {
                    let Some(held) = registering.job_files.hold(path) else { return Ok(None) };
                    let used = crate::job_assets::used(&registering, &owner, job, path)?
                        || crate::job_metadata::legacy::occupied(path)?;
                    Ok((!used).then_some(held))
                },
                |path| {
                    let phase = std::time::Instant::now();
                    reserved = Some(path.to_path_buf());
                    crate::job_index::started(&registering.world, path);
                    let debt = (owner.resident().is_some() && (on.is_some() || answer_receipts))
                        .then_some(if on.is_none() && answer_receipts { b"answer".as_slice() } else { b"" });
                    if let Some(dispatch) = &dispatch {
                        crate::run_stops::register(&registering, path, dispatch, debt)?;
                    } else if let Some(debt) = debt {
                        crate::job_metadata::Job::open(path)
                            .and_then(|metadata| {
                                metadata.newly_reserved()?;
                                metadata.put_raw("owed", debt)
                            })
                            .map_err(|e| before_start("keeping completion debt", e))?;
                    }
                    if let Some(registration) = registration {
                        let follower = crate::on::Follower::reserved(&registering, path)
                            .ok_or_else(|| failure("following the job", crate::job_reader::gone()))?;
                        *registration.lock() = Some(follower);
                    }
                    fastctx_platform::readings::timing("run.executor.register").record(phase.elapsed());
                    Ok(())
                },
            );
            drop(_dispatch);
            let (launched, files) = match launch {
                Ok(started) => started,
                Err(failure) => {
                    // A registration failure can leave a reservation even
                    // when there is no supervisor to report the outcome.
                    if let Some(record) = reserved {
                        starting.started(&record);
                        crate::job_watch::start(&registering, &record, None);
                    }
                    return Err(failure);
                }
            };
            starting.started(&launched.record);
            crate::job_watch::start(&registering, &launched.record, launched.supervisor.clone());
            // Its call's facts not kept, the command runs all the same: what
            // follows its start is done before that is answered.
            let phase = std::time::Instant::now();
            let facts = if coalesce {
                crate::run_facts::updates::observe(&registering, &launched.record);
                Ok(())
            } else {
                crate::run_facts::update_job(&registering, &launched.record)
                    .map_err(|error| failure("updating call facts", error))
            };
            fastctx_platform::readings::timing("run.executor.launch_facts").record(phase.elapsed());
            drop(files);
            Ok((launched, facts))
        })
        .await
        .map_err(|error| Failure::new(format!("starting the job: {error}")))?;
        let (launched, facts) = match launched {
            Ok(started) => started,
            Err(failure) => {
                // Failed as it started, it may run all the same, its
                // supervisor made before what followed failed: its owner's
                // work stopped meanwhile is stopped once more, which finds it
                // by its record.
                if let Some(address) = &started_for
                    && node.risk.stopped_source(node, address)
                {
                    crate::risk::stop_again(node, address).await;
                }
                return Err(failure);
            }
        };
        // Its owner's work stopped for good as it was being started: a stop
        // that looked for its commands before its record was kept found none
        // of it. That its owner's work stops once more is kept first, so a
        // node stopped meanwhile stops it too; then it is stopped here, its
        // record saying why, for no longer than one command is waited for.
        if let Some(address) = &started_for
            && node.risk.stopped_source(node, address)
        {
            crate::risk::stop_again(node, address).await;
            let stopping = stop_started(node, &launched, "Fastctx", "the conversation it works for was sealed");
            match tokio::time::timeout(LATE_STOP, stopping).await {
                Ok(Ok(_)) => {}
                Ok(Err(failure)) => node.log.line(format_args!(
                    "stopping a command {address} started as its work stopped: {}; its work is stopped again",
                    failure.message
                )),
                Err(_) => node.log.line(format_args!(
                    "a command {address} started as its work stopped did not stop within {} s; its work is stopped again",
                    LATE_STOP.as_secs()
                )),
            }
        }
        facts?;
        Ok(launched)
    }

    /// Starts `request` for `owner` and waits until the job settles, the
    /// wait is over, or words come for the resident who asked. Returns the
    /// answer and the job's record as it stood.
    #[allow(clippy::too_many_arguments)]
    pub async fn run(
        &self,
        node: &Arc<Node>,
        owner: fastctx_types::run::JobOwner,
        town: Option<TownName>,
        mut request: RunRequest,
        account: Option<fastctx_types::access::HubAccount>,
        answer_receipts: bool,
        dispatch: Option<fastctx_types::NoticeId>,
        listening: crate::signals::Listening,
    ) -> Result<(RunReply, JobRecord), Failure> {
        let machine = &node.machine();
        let wait = match request.wait {
            None => WAIT,
            Some(seconds) if u64::from(seconds) <= LONGEST_WAIT.as_secs() => Duration::from_secs(seconds.into()),
            Some(seconds) => {
                return Err(Failure::not_run(format!(
                    "a call waits at most {} seconds, not {seconds}",
                    LONGEST_WAIT.as_secs()
                )));
            }
        };
        let started = Instant::now();
        let deadline = started + wait;
        // Listening before the job exists, so its first change is not missed.
        let mut changes = self.changes.subscribe();
        // The machines the script names after `on` are reached for whom the
        // job works: its resident here, or the account a resident of
        // another machine sent it for.
        let acting = match owner.resident() {
            Some(address) if node.is_me(&address.machine) => {
                node.residents.about(&address.resident).map(|(about, _)| about.acting)
            }
            Some(_) => account
                .as_ref()
                .map(|account| fastctx_types::access::Acting::one(account.hub.clone(), account.account.clone())),
            None => None,
        };
        if let Some(acting) = &acting {
            node.settled_for(acting).await;
            node.judged_afresh(acting, || crate::here::check_named(node, acting, &request.script)).await?;
        }
        // Words for a resident of another machine that works here come
        // from where it lives. A call of one of its subagents answers for
        // words that come as it waits alone: the conversation's words do not
        // go in with it.
        let mut words = match (owner.resident(), listening) {
            (Some(address), crate::signals::Listening::Remembered) => {
                crate::inbox::forget_gone(node, address).await;
                Some(node.words.watch(address))
            }
            (Some(address), crate::signals::Listening::FromNow) => Some(node.words.watch_now(address)),
            (Some(address), crate::signals::Listening::Waiting) => {
                let mut words = node.words.watch_now(address);
                words.mark_changed();
                Some(words)
            }
            (None, _) => None,
        };
        // The job stops with the turn of the call that waits for it; one the
        // call left running goes on (`world-run.md`).
        let mut interrupted = owner.resident().map(|address| node.interrupts.watch(address));
        // A previous sender may still include every historical receipt.
        let files = crate::attachments::requested::paths(&request.script, std::mem::take(&mut request.attachments));
        let missing = match (owner.resident(), &acting) {
            (Some(address), Some(acting)) => {
                let waits = Some(crate::attachments::follow::RUN_WAITS);
                crate::attachments::follow::bring(node, address, acting, files, waits).await
            }
            _ => Vec::new(),
        };
        // Whose words, remembered here, an answer for them lets go of: those
        // of the conversation whose own agent this call is, not one of its
        // subagents', whose answer its host does not ask the model with.
        let answers_for = (listening == crate::signals::Listening::Remembered)
            .then(|| owner.resident().filter(|address| node.is_me(&address.machine)).cloned())
            .flatten();
        let town_of_job = town.clone();
        fastctx_platform::readings::timing("run.executor.inputs").record(started.elapsed());
        let mut phase = std::time::Instant::now();
        // Registration, cancellation and the completion obligation are
        // durable immediately. Only an empty Running progress letter can
        // be superseded by the first real change of a foreground job.
        let coalesce = dispatch.is_some()
            && answer_receipts
            && !wait.is_zero()
            && request.call_id.is_some()
            && owner.resident().is_some_and(|o| !node.is_me(&o.machine))
            && !node.earlier.job_facts_queued();
        let launched =
            self.launch(node, owner, town, request, None, None, account, answer_receipts, dispatch, coalesce).await?;
        let mut progress = progress::First::new(coalesce);
        fastctx_platform::readings::timing("run.executor.launch").record(phase.elapsed());
        phase = std::time::Instant::now();
        let mut answered = None;
        // When it answered for words that came, if it did.
        let mut words_at = None;
        loop {
            let record = read(&launched.record).await?;
            if settled(&record) {
                break;
            }
            tokio::select! {
                // A stop ready with the wait's end, or with words, goes
                // first: the job it stops is not left running.
                biased;
                () = came(&mut interrupted) => {
                    // Its end, as the stop records it, is what this call answers.
                    interrupted = None;
                    let reason = "the turn that was waiting for it was interrupted";
                    if let Err(failure) = stop(node, &launched.record, fastctx_types::residents::STOPPED_BY_USER, reason).await {
                        node.log.line(format_args!("stopping job {} with its turn: {}", launched.job, failure.message));
                    }
                    continue;
                }
                () = progress.due(), if progress.waiting() => {
                    progress.start(node, &launched.record);
                }
                () = changed_or(&mut changes, &launched.job, BACKSTOP) => continue,
                () = tokio::time::sleep_until(deadline) => {
                    answered = Some(Answered::WaitOver { seconds: seconds(wait) });
                    break;
                }
                () = came(&mut words) => {
                    answered = Some(Answered::Words { seconds: seconds(started.elapsed()) });
                    words_at = Some(tokio::time::Instant::now());
                    break;
                }
            }
        }
        let mut record = read(&launched.record).await?;
        if record.end.is_none() && supervisor_gone(&record, &launched).await {
            // It ended without saying how; the record says so now.
            record = interrupt(&launched.record, "its supervisor ended without finishing the record").await?;
        }
        fastctx_platform::readings::timing("run.executor.wait").record(phase.elapsed());
        phase = std::time::Instant::now();
        progress.finish(node, &launched.record).await?;
        fastctx_platform::readings::timing("run.executor.first_progress").record(phase.elapsed());
        phase = std::time::Instant::now();
        crate::replicas::commands::answering(node, &launched.record, &record).await;
        let output = {
            let log = PathBuf::from(&record.output);
            let through = record.output_drained.filter(|_| record.end.is_none()).map(|drained| drained.stdout);
            // Shown as the host of the conversation the job is for shows it.
            let allowance = record
                .owner
                .resident()
                .map_or(Allowance::STANDARD, |address| Allowance::of_resident(&address.resident));
            let codex = record.owner.resident().is_some_and(|a| a.resident.agent().as_str().starts_with("codex"));
            fastctx_platform::task::spawn_blocking(move || {
                let mut output = match through {
                    Some(bytes) => window::window_through(&log, bytes, allowance),
                    None => window::window(&log, allowance),
                }?;
                if codex {
                    fastctx_hands::run::batch::fit(&mut output.pieces);
                }
                Ok::<_, std::io::Error>(output)
            })
            .await
            .map_err(|error| Failure::new(format!("reading the output: {error}")))?
            .map_err(|error| failure("reading the output", error))?
        };
        if record.end.is_none() && record.owner.resident().is_some() {
            // The job goes on past this answer: its end is owed to the
            // resident who started it. It may have ended between the answer
            // and the marker, and then nobody else would tell.
            let path = launched.record.clone();
            let now = fastctx_platform::task::spawn_blocking(move || crate::inbox::owe_job(&path))
                .await
                .map_err(|error| Failure::new(format!("noting that the job's end is owed: {error}")))?
                .map_err(|error| failure("noting that the job's end is owed", error))?;
            if let Err(error) = crate::inbox::tell_if_ended(node, &launched.record, &now).await {
                crate::inbox::retry_job(node, &launched.record);
                if error.kind() != std::io::ErrorKind::WouldBlock {
                    return Err(failure("telling the job's end", error));
                }
            }
        }
        // Where its `on`s went only adds to the answer, so the answer does
        // not fail for want of it.
        let path = launched.record.clone();
        let visited = match fastctx_platform::task::spawn_blocking(move || crate::run_facts::visits(&path)).await {
            Ok(Ok(visited)) => visited,
            Ok(Err(error)) => {
                node.log.line(format_args!("reading where job {} went: {error}", launched.job));
                Vec::new()
            }
            Err(error) => {
                node.log.line(format_args!("reading where job {} went: {error}", launched.job));
                Vec::new()
            }
        };
        let state = state(&record);
        // Why it answered says something only of a job that still runs.
        let answered = answered.filter(|_| state == RunState::Running);
        let (receipt_node, receipt_path) = (node.clone(), launched.record.clone());
        let receipt_directory = record
            .owner
            .resident()
            .filter(|owner| node.is_me(&owner.machine))
            .map(|owner| node.world.conversation(&owner.resident));
        let consumed = fastctx_platform::task::spawn_blocking(move || -> std::io::Result<_> {
            let consumed = crate::job_receipts::snapshot(&receipt_node, &receipt_path)?;
            if let Some(directory) = receipt_directory {
                crate::job_receipts::apply_consumed(&directory, &consumed)?;
            }
            Ok(consumed)
        })
        .await
        .map_err(|error| Failure::new(format!("reading completion receipts: {error}")))?
        .map_err(|error| failure("reading completion receipts", error))?;
        let consumed = (!consumed.is_empty()).then(|| Box::new(consumed));
        // What it ran was refused something: on a Mac, the node looks
        // whether macOS keeps its user's private places from it, which the
        // command's own words cannot tell.
        let privacy = if cfg!(target_os = "macos") && refused_something(&output) {
            fastctx_platform::task::spawn_blocking(fastctx_platform::privacy::refused_now).await.unwrap_or_default()
        } else {
            Vec::new()
        };
        let taken = match (record.owner.resident(), acting.as_ref()) {
            (Some(owner), Some(acting)) => node.replicas.told.take(node, owner, town_of_job.as_ref(), acting),
            _ => Vec::new(),
        };
        let reply = RunReply {
            scratch: Default::default(),
            run: None,
            machine: machine.clone(),
            job: launched.job,
            state,
            output,
            visited,
            answered,
            consumed,
            privacy,
            missing,
            taken,
        };
        let finished = reply::finish(node, launched.record, record, reply).await;
        fastctx_platform::readings::timing("run.executor.answer").record(phase.elapsed());
        // Its host may ask its model of the words now, those that went into
        // the turn under way before it answered among them: once the answer
        // is made, and not where making it failed.
        if finished.is_ok()
            && let (Some(at), Some(address)) = (words_at, &answers_for)
        {
            node.words.answered_early(address, at);
        }
        finished
    }
}

/// Removes the files of a job that ended within its call and whose output
/// its answer showed whole, once the answer reached the host: nobody reads
/// them again, and `fastctx w` does not list such jobs (`world-run.md`,
/// 输出). Only `owner`'s own finished jobs go, never one owed word of its
/// end or sent here by another machine's `on`.
pub async fn forget(node: &Arc<Node>, town: Option<TownName>, owner: fastctx_types::Address, job: JobId) {
    let names = node.names();
    let path = node.world.job_record(&names, town.as_ref(), &owner.clone().into(), &job);
    let checked = {
        let path = path.clone();
        fastctx_platform::task::spawn_blocking(move || -> std::io::Result<Option<JobRecord>> {
            let record = record::read(&path)?;
            let finished = matches!(record.end, Some(Ended { how: EndedHow::Finished, .. }));
            // Its owner under any name its machine had: renamed since it began.
            let owned = record.owner.resident().is_some_and(|recorded| names.same_address(recorded, &owner));
            Ok((owned
                && finished
                && record.on.is_none()
                && !crate::job_metadata::exists(&path.with_extension("owed"))?)
            .then_some(record))
        })
        .await
    };
    match checked {
        Ok(Ok(Some(record))) => {
            let noting = node.clone();
            let saved = fastctx_platform::task::spawn_blocking(move || {
                let owner = record.owner.resident().expect("checked resident");
                crate::retention::received(
                    &noting,
                    owner,
                    &fastctx_types::run::JobDelivery {
                        job: record.id.clone(),
                        output: record.output.clone(),
                        at: Timestamp::now(),
                        shown_whole: true,
                    },
                )
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|result| result.map_err(|error| error.to_string()));
            if let Err(error) = saved {
                node.log.line(format_args!("recording job delivery: {error}"));
            }
        }
        Ok(Ok(None)) => {}
        Ok(Err(error)) => node.log.line(format_args!("removing a job shown whole: {error}")),
        Err(error) => node.log.line(format_args!("removing a job shown whole: {error}")),
    }
}

/// Collection owns the job's files and only tries the supervisor's file lock.
/// A process still exiting leaves its artifacts for the next maintenance round.
const SUPERVISOR_EXIT: Duration = Duration::ZERO;

/// Retires temporary execution state without deleting the job's asset records.
pub(crate) fn retire(path: &Path) -> std::io::Result<()> {
    let record = match record::read(path) {
        Ok(record) => record,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if fastctx_hands::run::program::in_use(&record)? {
        return Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, "job processes still use its files"));
    }
    // The supervisor writes its last record and then lets go of the log; on
    // Windows a file it still holds cannot go.
    if let Some(supervisor) = &record.supervisor
        && !fastctx_platform::host_process::exited_within(supervisor, SUPERVISOR_EXIT)?
    {
        return Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, "its supervisor has not exited"));
    }
    let delivered = crate::job_metadata::get::<fastctx_types::run::JobDelivery>(&path.with_extension("delivered"))?
        .map(|delivery| delivery.at)
        .unwrap_or_else(Timestamp::now);
    retain_scratch(path, delivered)
}

/// Removes the files of the ended job whose record is at `path`, as its
/// retention says (`retention::expire`); those of a job an `on` sent here
/// include the package it came in and what was kept of its end. Gone
/// already, there is nothing to remove; still in use, it fails as
/// `WouldBlock`.
pub(crate) fn remove(path: &Path) -> std::io::Result<()> {
    let record = match record::read(path) {
        Ok(record) => record,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if fastctx_hands::run::program::in_use(&record)? {
        return Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, "job processes still use its files"));
    }
    if let Some(supervisor) = &record.supervisor
        && !fastctx_platform::host_process::exited_within(supervisor, SUPERVISOR_EXIT)?
    {
        return Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, "its supervisor has not exited"));
    }
    let delivered = crate::job_metadata::get::<fastctx_types::run::JobDelivery>(&path.with_extension("delivered"))?
        .map(|delivery| delivery.at)
        .unwrap_or_else(Timestamp::now);
    retain_scratch(path, delivered)?;
    for extension in ["writes", "steps"] {
        match fastctx_platform::disk::remove_dir_all(path.with_extension(extension)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    // The record goes last: a log without one would be found by nobody.
    let mut files = vec![
        PathBuf::from(&record.output),
        path.with_extension("sh"),
        path.with_extension("wait-taken"),
        path.with_extension("facts-state"),
        path.with_extension("facts-output"),
        path.with_extension("facts-pending"),
        path.with_extension("writes.jsonl"),
        path.with_extension("writes-pending"),
        path.with_extension("steps.jsonl"),
        path.with_extension("steps-index"),
        record::lock_path(path),
        path.with_extension("on"),
        path.with_extension("scratch"),
        path.with_extension("waited"),
    ];
    files.extend(record.stderr.as_deref().map(PathBuf::from));
    if let Some(on) = &record.on {
        files.push(PathBuf::from(&on.state));
        files.extend(record.stdin.as_deref().map(PathBuf::from));
        files.extend(["on-taken", "on-piped", "on-stopped"].map(|extension| path.with_extension(extension)));
    }
    files.extend(
        ["notice", "owed", "posted", "answer-wait", "done", "retry", "run-request"]
            .map(|extension| path.with_extension(extension)),
    );
    files.extend(["copied", "wait-taken", "consumed", "exit-receipt"].map(|extension| path.with_extension(extension)));
    // What found it as one whose files go, last of them.
    files.extend(["delivered", "collected"].map(|extension| path.with_extension(extension)));
    // Its files go before what the records keep of it, its delivery among
    // them, and its record last: stopped part way, the job is still found as
    // one whose files go, and its removal is finished then.
    for file in files {
        match fastctx_platform::disk::remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    crate::job_metadata::Job::of(path, &record)?.delete_all()?;
    match fastctx_platform::disk::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Temporary artifacts keep their delivery clock independently of retained output.
pub(crate) fn retain_scratch(path: &Path, delivered: Timestamp) -> std::io::Result<()> {
    let job = match record::read(path) {
        Ok(job) => job,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let out = Path::new(&job.output).parent().ok_or_else(|| std::io::Error::other("job output has no directory"))?;
    let scratch = out.join(format!("{}.tmp", job.id));
    if !fastctx_platform::disk::exists(&scratch)? {
        return Ok(());
    }
    if fastctx_platform::owned_directory::is_link(&fastctx_platform::disk::symlink_metadata(&scratch)?) {
        return Err(std::io::Error::other("job scratch is a filesystem link"));
    }
    if crate::retention::entries(&scratch)?.is_empty() {
        return fastctx_platform::disk::remove_dir(scratch);
    }
    match fastctx_platform::publish_new(
        &scratch.join(".delivered"),
        &serde_json::to_vec(&delivered).map_err(std::io::Error::other)?,
        fastctx_platform::Permissions::Private,
    ) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

/// Returns when words come for the resident `words` watches; never, when
/// the job is nobody's here.
async fn came(words: &mut Option<watch::Receiver<u64>>) {
    match words {
        // The node holds every sender, so the watch never closes.
        Some(words) => {
            let _ = words.changed().await;
        }
        None => std::future::pending().await,
    }
}

fn seconds(span: Duration) -> u32 {
    u32::try_from(span.as_secs()).unwrap_or(u32::MAX)
}

/// Whether a command's output says something was refused it, in the words
/// macOS gives what its privacy protection refuses.
fn refused_something(output: &OutputWindow) -> bool {
    output.pieces.iter().any(|piece| match piece {
        OutputPiece::Text { text, .. } | OutputPiece::PartOfLine { text, .. } => {
            text.contains("Operation not permitted")
        }
        _ => false,
    })
}

/// The action a `run` was, as its resident's `actions` record it.
pub fn action(reply: &RunReply, script: &str, at: jiff::Timestamp) -> Action {
    Action {
        turn: None,
        at,
        machine: reply.machine.clone(),
        hand: "run".to_string(),
        what: first_line(script),
        result: outcome(reply),
    }
}

/// A script's first line, marked when more lines follow.
pub fn first_line(script: &str) -> String {
    let trimmed = script.trim();
    match trimmed.split_once('\n') {
        Some((first, _)) => format!("{} …", first.trim_end()),
        None => trimmed.to_string(),
    }
}

/// How a `run` came out, in a few words.
fn outcome(reply: &RunReply) -> String {
    let status = |status: &fastctx_types::run::ExitStatus| match status {
        fastctx_types::run::ExitStatus::Code(code) => format!("exit {code}"),
        fastctx_types::run::ExitStatus::Signal(signal) => format!("signal {signal}"),
    };
    match &reply.state {
        RunState::Ended { status: exit } => status(exit),
        RunState::Exited { status: exit, remaining } => {
            format!("{}; {remaining} still running as {}", status(exit), reply.job)
        }
        RunState::Running => format!("running as {}", reply.job),
        RunState::Stopped => "stopped".to_string(),
        RunState::Interrupted { .. } => "interrupted".to_string(),
        RunState::Failed { .. } => "could not run".to_string(),
    }
}

/// Whether the answer can be given now. With no process left, the end is
/// moments away and the answer waits for it, so the resident is not also
/// told by letter of an end it has already read.
fn settled(record: &JobRecord) -> bool {
    record.end.is_some()
        || (record.exit.is_some()
            && (record.output_drained.is_some() || record.output_ended_at.is_some())
            && record.remaining.is_some_and(|n| n > 0))
}

pub(crate) fn state(record: &JobRecord) -> RunState {
    match (&record.end, &record.exit) {
        (Some(Ended { how: EndedHow::Failed { error }, .. }), _) => RunState::Failed { error: error.clone() },
        (Some(Ended { how: EndedHow::Stopped, .. }), _) => RunState::Stopped,
        (Some(Ended { how: EndedHow::Interrupted { reason }, .. }), _) => {
            RunState::Interrupted { reason: reason.clone() }
        }
        (Some(Ended { how: EndedHow::Finished, .. }), Some(exit)) => RunState::Ended { status: exit.status },
        (Some(Ended { how: EndedHow::Finished, .. }), None) => {
            RunState::Failed { error: "its record says it finished but holds no exit status".to_string() }
        }
        (None, Some(exit))
            if (record.output_drained.is_some() || record.output_ended_at.is_some())
                && record.remaining.is_some_and(|n| n > 0) =>
        {
            RunState::Exited { status: exit.status, remaining: record.remaining.expect("checked") }
        }
        (None, _) => RunState::Running,
    }
}

async fn supervisor_gone(record: &JobRecord, launched: &run::Launched) -> bool {
    let identity = record.supervisor.clone().or_else(|| launched.supervisor.clone());
    match identity {
        // A supervisor that cannot be checked is not taken for gone.
        Some(identity) => {
            fastctx_platform::task::spawn_blocking(move || !is_alive(&identity).unwrap_or(true)).await.unwrap_or(false)
        }
        // The supervisor had already exited when it was started.
        None => true,
    }
}

/// One line naming the jobs of `resident` here that went on in the
/// background and still run, for the end of each answer of its World tools,
/// as 0.2's tools did: it keeps them in view after the conversation that
/// started them is compacted, and spares asking whether they still run.
/// `None` when there are none but `answering`, the job this answer is about.
pub fn still_running(
    world: &WorldDir,
    here: &fastctx_types::layout::Names,
    resident: &fastctx_types::ResidentId,
    answering: Option<&JobId>,
    elsewhere: Vec<(String, Timestamp, String)>,
) -> std::io::Result<Option<String>> {
    let address = fastctx_types::Address { machine: here.me.clone(), resident: resident.clone() };
    let mut running = Vec::new();
    let directories = world.job_directories(here, &address)?;
    for item in crate::job_index::active_in(world, Some(&directories))? {
        let (job, path) = item?;
        let owned = job.owner.resident().is_some_and(|recorded| here.same_address(recorded, &address));
        if !owned || Some(&job.id) == answering {
            continue;
        }
        match crate::job_metadata::Job::of(&path, &job)?.raw("owed") {
            Ok(Some(debt)) if debt.is_empty() => {
                running.push((job.id.to_string(), job.started_at, first_line(&job.script)))
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    running.extend(elsewhere);
    if running.is_empty() {
        return Ok(None);
    }
    running.sort_by_key(|(_, started_at, _)| *started_at);
    let now = Timestamp::now();
    let jobs: Vec<String> = running
        .iter()
        .map(|(job, started_at, command)| {
            let ran = now.as_second().saturating_sub(started_at.as_second()).max(0) as u64;
            format!("{job} ({}) {}", fastctx_hands::told::duration(ran), short(command))
        })
        .collect();
    Ok(Some(format!("=== your jobs still running: {} ===", jobs.join("; "))))
}

/// The accounts the jobs still running here of `owner`, a resident of
/// another machine, were sent for: an `on`'s hop, or a run handed over to
/// where it works.
pub(crate) fn running_for(
    world: &WorldDir,
    here: &fastctx_types::layout::Names,
    owner: &fastctx_types::Address,
) -> Vec<fastctx_types::access::HubAccount> {
    let directories = world.job_directories(here, owner).unwrap_or_default();
    let mut accounts = Vec::new();
    let Ok(records) = crate::job_index::active_in(world, Some(&directories)) else { return accounts };
    for (record, _) in records.flatten() {
        if record.owner.resident().is_some_and(|recorded| here.same_address(recorded, owner))
            && let Some(account) = record.on.and_then(|on| on.account).or(record.account)
            && !accounts.contains(&account)
        {
            accounts.push(account);
        }
    }
    accounts
}

/// A command cut to what names it in a line of several.
fn short(command: &str) -> String {
    // Enough to tell jobs apart, few enough to repeat with every answer.
    const SHOWN: usize = 40;
    match command.char_indices().nth(SHOWN) {
        Some((cut, _)) => format!("{} …", command[..cut].trim_end()),
        None => command.to_string(),
    }
}

pub(crate) async fn read(path: &Path) -> Result<JobRecord, Failure> {
    let path = path.to_path_buf();
    fastctx_platform::task::spawn_blocking(move || read_now(&path))
        .await
        .map_err(|error| Failure::new(format!("reading the job's record: {error}")))?
}

/// `read`, on a thread that may block.
pub(crate) fn read_now(path: &Path) -> Result<JobRecord, Failure> {
    record::read(path).map_err(|error| failure("reading the job's record", error))
}

/// Records that a job ended without its supervisor, if the supervisor is
/// indeed gone: its lock is free.
pub(crate) async fn interrupt(path: &Path, reason: &str) -> Result<JobRecord, Failure> {
    let (path, reason) = (path.to_path_buf(), reason.to_string());
    fastctx_platform::task::spawn_blocking(move || interrupt_now(&path, &reason))
        .await
        .map_err(|error| Failure::new(format!("recording the interruption: {error}")))?
        .map_err(|error| failure("recording the interruption", error))
}

fn interrupt_now(path: &Path, reason: &str) -> std::io::Result<JobRecord> {
    let Some(_lock) = FileLock::try_acquire(&record::lock_path(path))? else {
        // A supervisor holds it after all.
        return record::read(path);
    };
    let mut job = record::read(path)?;
    if job.end.is_none() {
        let at = Timestamp::now();
        // supervise_with reads the end under this same lock before preparing
        // a shell. Even a delayed supervisor will observe this decision.
        let how = if fastctx_hands::run::program::before_spawn(&job) {
            job.output_ended_at = Some(at);
            job.remaining = Some(0);
            EndedHow::Failed { error: "the job ended before its shell started".to_string() }
        } else {
            EndedHow::Interrupted { reason: reason.to_string() }
        };
        job.end = Some(Ended { at, how });
        record::write(path, &job)?;
    }
    Ok(job)
}

/// What reconciling found.
#[derive(Default)]
pub struct Reconciled {
    /// Jobs whose supervisor was gone, now marked interrupted.
    pub interrupted: Vec<PathBuf>,
    /// Records that could not be read or marked, and why. They are left as
    /// they are for a person to look at.
    pub problems: Vec<(PathBuf, std::io::Error)>,
}

/// Marks jobs whose supervisor is gone, excluding this node's launches:
/// their records can precede the supervisor taking its lock.
pub fn reconcile(world: &WorldDir) -> std::io::Result<Reconciled> {
    let mut found = Reconciled::default();
    let starter = fastctx_platform::current_identity()?;
    for entry in crate::job_index::unfinished(world)? {
        let checked = record::read(&entry).and_then(|job| {
            if job.end.is_some() || job.program.as_ref().is_some_and(|program| program.starter == starter) {
                return Ok(false);
            }
            interrupt_now(&entry, "its supervisor was gone when the node started").map(|job| job.end.is_some())
        });
        match checked {
            Ok(true) => found.interrupted.push(entry),
            Ok(false) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => found.problems.push((entry, error)),
        }
    }
    Ok(found)
}

fn failure(what: &str, error: std::io::Error) -> Failure {
    Failure::new(format!("{what}: {error}"))
}

/// What failed before the job's process was started: nothing ran. Records
/// still moving in are tried again later, as `record_migration` says.
fn before_start(what: &str, error: std::io::Error) -> Failure {
    let failure = Failure::not_run(format!("{what}: {error}"));
    if crate::record_migration::busy(&error) {
        failure.capacity(fastctx_types::ipc::CapacityReason::Pending)
    } else {
        failure
    }
}

/// Stops the job at `record_path`: its supervisor ends everything it
/// started and records who stopped it. Returns the job's final record; one
/// that had already ended is returned as it was.
pub async fn stop(node: &Arc<Node>, record_path: &Path, by: &str, reason: &str) -> Result<JobRecord, Failure> {
    let request = fastctx_types::run::StopRequest { by: by.to_string(), reason: reason.to_string() };
    run::stop(&node.world, record_path, None, request).await
}

/// How long a command started as its owner's work stopped is waited for to
/// stop at once; its owner's stop, kept before, stops it all the same.
const LATE_STOP: std::time::Duration = std::time::Duration::from_secs(30);

/// Stops the job just `launched`, as `stop` does, its supervisor known by
/// what started it though it has not said who it is yet.
async fn stop_started(
    node: &Arc<Node>,
    launched: &run::Launched,
    by: &str,
    reason: &str,
) -> Result<JobRecord, Failure> {
    let request = fastctx_types::run::StopRequest { by: by.to_string(), reason: reason.to_string() };
    run::stop(&node.world, &launched.record, launched.supervisor.as_ref(), request).await
}
