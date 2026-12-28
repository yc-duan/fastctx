//! Durable between-turn controls and a shared admission order for words and controls.

use crate::Node;
pub(crate) mod storage;
use fastctx_platform::doing::{Mutex, Rank};
use fastctx_types::ipc::FailureCode;
use fastctx_types::session::control::{Control, ControlState, Controlled, PendingControl};
use fastctx_types::session::{Happened, SessionChange, SessionEvent};
use fastctx_types::{ResidentId, ipc::Failure};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
pub(crate) use storage::pending;

/// How long a Codex compaction may take before what came of it is not known.
pub(crate) const COMPACTING: Duration = Duration::from_secs(30 * 60);
/// How long the turn of a Codex compaction may take to begin.
pub(crate) const COMPACTION_BEGINS: Duration = Duration::from_secs(2 * 60);

pub(crate) type Actions = crate::leases::Registry<ResidentId, Mutex<()>>;

pub(crate) fn gate(node: &Node, id: &ResidentId) -> crate::leases::Lease<ResidentId, Mutex<()>> {
    node.actions.get_or_insert_with(id, || Mutex::new(Rank::ACTION, "conversation actions", id.to_string(), ()))
}

async fn event(node: &Arc<Node>, id: &ResidentId, row: &PendingControl) -> Result<(), Failure> {
    storage::tell(node, id, row, false, false).await
}

/// Whether a control is told in its conversation as it begins and as it
/// ends (`world-gui.md`, 对话): all a user does to it, but answering it,
/// reading what it offers and withdrawing one that waits.
pub(crate) fn told(control: &Control) -> bool {
    !matches!(
        control,
        Control::Answer { .. } | Control::CancelControl { .. } | Control::Agents | Control::AgentMessages { .. }
    ) && !matches!(control, Control::Command { name, args, path: None } if name == "model" && args.trim().is_empty())
}

/// A control done now, told in its conversation as begun.
pub(crate) async fn begin(node: &Arc<Node>, id: &ResidentId, control: &Control) -> Result<PendingControl, Failure> {
    begin_as(node, id, control, false).await
}

/// `begin`, `automatic` where the World begins it of itself.
pub(crate) async fn begin_as(
    node: &Arc<Node>,
    id: &ResidentId,
    control: &Control,
    automatic: bool,
) -> Result<PendingControl, Failure> {
    // While what a stop left of its controls is recovered, none starts: a
    // control started now could not be told apart from one left running.
    if RECOVERING.lock().contains(id) {
        return Err(Failure::new(
            "this conversation's controls from before the node started are still being settled; try again in a moment",
        ));
    }
    let row = PendingControl {
        id: crate::speech::new_id("control").to_string(),
        control: control.clone(),
        at: jiff::Timestamp::now(),
        state: ControlState::Running,
        result: None,
        error: None,
        automatic,
    };
    storage::tell(node, id, &row, false, true).await?;
    Ok(row)
}

/// Tells how a control told as begun ended, and gives its result back, a
/// failure marked as told there.
pub(crate) async fn end(
    node: &Arc<Node>,
    id: &ResidentId,
    row: PendingControl,
    result: Result<Controlled, Failure>,
) -> Result<Controlled, Failure> {
    // Its row and the retries it settles are written to their end.
    let (node, id) = (node.clone(), id.clone());
    crate::to_end::run(async move { end_now(&node, &id, row, result).await }).await
}

async fn end_now(
    node: &Arc<Node>,
    id: &ResidentId,
    row: PendingControl,
    result: Result<Controlled, Failure>,
) -> Result<Controlled, Failure> {
    // One the World began of itself is not tried again: it ends here.
    if let Err(error) = &result
        && error.code == Some(FailureCode::HostUnavailable)
        && !row.automatic
    {
        defer_host(node, id, &row, &error.message).await?;
        return Ok(Controlled::Reported { said: None, queued: Some(row.id) });
    }
    // What the host did stands: when how it ended cannot be written now,
    // only the telling is tried again, never the control.
    if let Err(error) = settled(node, id, &row, &result, true).await {
        node.log.line(format_args!("telling how {id}'s control {} ended, told again later: {}", row.id, error.message));
        settle_later(node.clone(), id.clone(), row, result.clone(), true);
    }
    result.map_err(|mut failure| {
        failure.code.get_or_insert(FailureCode::Told);
        failure
    })
}

/// Tells how a control ended in its conversation and lets go of what it
/// held: its place among the words, its retries. One that `ran` and failed
/// leaves the words after it waiting for the user, as a failed turn does.
async fn settled(
    node: &Arc<Node>,
    id: &ResidentId,
    row: &PendingControl,
    result: &Result<Controlled, Failure>,
    ran: bool,
) -> Result<(), Failure> {
    // The words after a failed command are held before its row is settled:
    // a node stopped between the two finds the row still running, and holds
    // them as it holds the words after a command whose outcome is unknown.
    let failed = result.as_ref().err().filter(|_| ran && !row.automatic).map(|error| error.message.as_str());
    // A Codex compaction only started: its place stays among the words, and
    // the words after it wait, until its turn tells how it ended
    // (`after_compaction`).
    let later = matches!(result, Ok(Controlled::Done { .. })) && compacts_later(node, id, &row.control);
    if !later {
        crate::composer::forget_command(node, id, &row.id, failed).await?;
        settle(node, id, row.clone(), result).await?;
    }
    crate::lifecycle::retry::clear(node, id, &control_key(row)?).await.map_err(failure)?;
    node.watchers.changed.tell(id);
    Ok(())
}

/// Tells how a control ended again, later each time, until it is told; the
/// queue behind it then moves on. Its row stays running meanwhile, which
/// keeps the controls after it waiting rather than done out of turn.
/// Ends a control that cannot be done, as `end` ends it: whether how it
/// ended was written now.
async fn refused(node: &Arc<Node>, id: &ResidentId, row: PendingControl, error: Failure) -> bool {
    let (node, id) = (node.clone(), id.clone());
    crate::to_end::run(async move {
        let result = Err(error);
        match settled(&node, &id, &row, &result, false).await {
            Ok(()) => true,
            Err(failure) => {
                node.log.line(format_args!(
                    "telling how {id}'s control {} ended, told again later: {}",
                    row.id, failure.message
                ));
                settle_later(node.clone(), id.clone(), row, result, false);
                false
            }
        }
    })
    .await
}

fn settle_later(node: Arc<Node>, id: ResidentId, row: PendingControl, result: Result<Controlled, Failure>, ran: bool) {
    fastctx_platform::lasting::spawn(move || {
        let (node, id, row, result) = (node.clone(), id.clone(), row.clone(), result.clone());
        async move {
            let mut again = crate::again::Again::default();
            loop {
                tokio::time::sleep(again.next()).await;
                if node.residents.settles(&id).is_err() {
                    return;
                }
                if settled(&node, &id, &row, &result, ran).await.is_ok() {
                    schedule(&node, &id);
                    return;
                }
            }
        }
    });
}

fn control_key(row: &PendingControl) -> Result<fastctx_types::NoticeId, Failure> {
    row.id.parse().map_err(|error| Failure::new(format!("invalid control identity: {error}")))
}

/// These choices only affect a later turn. Check access as for a wake,
/// but never load a thread just to save its next settings.
fn next_turn_only(node: &Node, id: &ResidentId, control: &Control) -> bool {
    let model = matches!(control, Control::Model { .. });
    let tier =
        matches!(control, Control::Command { name, args, path: None } if name == "tier" && !args.trim().is_empty());
    (model || tier)
        && node.residents.about(id).is_some_and(|(about, _)| {
            about.host.agent.as_str() == "codex" || (model && about.host.agent.as_str() == crate::antigravity::HOST)
        })
}

async fn check_choice(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    let gate = node.residents.management(id)?;
    let _reading = crate::gate_waits::shared(node, id, &gate).await?;
    node.residents.active(id)?;
    let (about, _) = node.residents.about(id).ok_or_else(crate::authorization::no_subject)?;
    crate::lifecycle::wake::check(node, id, &about).await.map_err(crate::lifecycle::wake::WakeFailure::control)
}

/// The durable row stays Waiting while its host is being prepared. A restart
/// must not confuse that phase with a control that might have executed.
pub(crate) async fn prepare(node: &Arc<Node>, id: &ResidentId, row: &PendingControl) -> Result<(), Failure> {
    // begin already recorded Running. No transient queue item on the fast path.
    if next_turn_only(node, id, &row.control) {
        return check_choice(node, id).await;
    }
    let mut waiting = row.clone();
    waiting.state = ControlState::Waiting;
    storage::put(node, id, waiting).await?;
    crate::composer::place_command(node, id, &control_key(row)?).await?;
    ready(node, id, row).await
}

async fn ready(node: &Arc<Node>, id: &ResidentId, row: &PendingControl) -> Result<(), Failure> {
    // A real queue entry can exist behind a long control or a deferred login.
    if next_turn_only(node, id, &row.control) {
        check_choice(node, id).await?;
        return storage::running(node, id, &row.id).await;
    }
    // A goal is the World's, kept here: setting it needs no host, asleep or
    // not there, and wakes none.
    if matches!(row.control, fastctx_types::session::control::Control::Goal { .. }) {
        return storage::running(node, id, &row.id).await;
    }
    let key = control_key(row)?;
    if crate::lifecycle::retry::progress(node, id, &key)
        .await
        .map_err(failure)?
        .is_some_and(|progress| progress.next > jiff::Timestamp::now())
    {
        return Err(Failure::host_unavailable("the host retry is waiting for its next attempt"));
    }
    let gate = node.residents.management(id)?;
    let _reading = crate::gate_waits::shared(node, id, &gate).await?;
    crate::lifecycle::wake::wake(node, id, crate::lifecycle::wake::Source::Control, None)
        .await
        .map_err(crate::lifecycle::wake::WakeFailure::control)?;
    storage::running(node, id, &row.id).await
}

async fn defer_host(node: &Arc<Node>, id: &ResidentId, row: &PendingControl, why: &str) -> Result<(), Failure> {
    let key = control_key(row)?;
    let mut waiting = row.clone();
    waiting.state = ControlState::Waiting;
    storage::put(node, id, waiting).await?;
    crate::composer::place_command(node, id, &key).await?;
    // One waiting for a turn of its login asks again soon, to keep its
    // place in line; a host that is not there is asked less and less often.
    if why == crate::turn_slots::FULL {
        crate::lifecycle::retry::queued(node, id, &key, why).await?;
    } else {
        crate::lifecycle::retry::failed(node, id, &key, why).await?;
    }
    crate::lifecycle::retry::kick(node, id);
    Ok(())
}

pub(crate) async fn waiting_for_host(node: &Arc<Node>, id: &ResidentId) -> Result<bool, Failure> {
    let rows = pending(node, id).await?;
    let (node, id) = (node.clone(), id.clone());
    fastctx_platform::task::spawn_blocking(move || {
        for row in rows {
            if row.state == ControlState::Waiting
                && crate::lifecycle::retry::progress_now(&node, &id, &control_key(&row)?).map_err(failure)?.is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))?
}

/// The first control that could begin now, by its id: one waits, none runs,
/// and the conversation is not at work nor its queue being recovered. None
/// where there is none or the queue cannot be read. What the conversation's
/// reconciler holds against a drain being set (`crate::reconciler`).
pub(crate) async fn startable(node: &Arc<Node>, id: &ResidentId) -> Option<String> {
    if RECOVERING.lock().contains(id) || busy(node, id).await.unwrap_or(true) {
        return None;
    }
    let rows = pending(node, id).await.ok()?;
    if rows.iter().any(|row| row.state == ControlState::Running) {
        return None;
    }
    rows.into_iter().find(|row| row.state == ControlState::Waiting).map(|row| row.id)
}

pub(crate) async fn run_pending(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    let actions = gate(node, id);
    let _action = actions.lock().await;
    drain(node, id).await
}

/// Tells how a control ended: at once, or, for a Codex compaction, which
/// its host only starts, once the turn it began has ended.
async fn settle(
    node: &Arc<Node>,
    id: &ResidentId,
    mut row: PendingControl,
    result: &Result<Controlled, Failure>,
) -> Result<(), Failure> {
    match result {
        Ok(done) => {
            row.state = ControlState::Completed;
            row.result = Some(Box::new(done.clone()));
        }
        Err(error) => {
            row.state = if error.is_control_uncertain() { ControlState::Uncertain } else { ControlState::Failed };
            row.error = Some(error.message.clone());
        }
    }
    finish(node, id, &row).await
}

/// Whether what a control answered is only the start of a compaction that
/// ends with a turn of its own: Codex's.
fn compacts_later(node: &Node, id: &ResidentId, control: &Control) -> bool {
    (matches!(control, Control::Compact)
        || matches!(control, Control::Command { name, path: None, .. } if name == "compact"))
        && node.residents.about(id).is_some_and(|(about, _)| about.host.agent.as_str() == "codex")
}

/// A host turn can start and end before the first poll. Record the
/// previous identity just before dispatch, not when the control was queued.
/// Host timestamps may have only second precision.
pub(crate) async fn execute(node: &Arc<Node>, id: &ResidentId, row: &PendingControl) -> Result<Controlled, Failure> {
    let before = compacts_later(node, id, &row.control)
        .then(|| (node.residents.now(id).and_then(|now| now.last_turn), node.residents.last_compaction(id)));
    let result = Box::pin(crate::control::execute(node, id, row.control.clone())).await?;
    if let Some((previous, boundary)) = before
        && matches!(result, Controlled::Done { .. })
    {
        after_compaction(node.clone(), id.clone(), row.clone(), previous, boundary);
    }
    Ok(result)
}

/// An idle compaction starts only on an empty queue. While this turn
/// is current, its running control cannot be a later compaction.
pub(crate) async fn idle_turn(node: &Arc<Node>, id: &ResidentId, turn: &str) -> std::io::Result<bool> {
    let rows = pending(node, id).await.map_err(std::io::Error::other)?;
    if !rows
        .iter()
        .any(|row| row.automatic && row.state == ControlState::Running && matches!(row.control, Control::Compact))
    {
        return Ok(false);
    }
    let (node, id, turn) = (node.clone(), id.clone(), turn.to_owned());
    fastctx_platform::task::blocking(move || crate::stops::requested_turn(&node, &id, &turn).map(|stop| !stop)).await
}

/// Tells the compaction a control started once its turn has ended: done
/// where it compacted, failed where it did not.
fn after_compaction(
    node: Arc<Node>,
    id: ResidentId,
    row: PendingControl,
    previous: Option<String>,
    boundary: Option<jiff::Timestamp>,
) {
    fastctx_platform::lasting::spawn(move || {
        let (node, id, mut row, previous) = (node.clone(), id.clone(), row.clone(), previous.clone());
        async move {
            let began = std::time::Instant::now();
            let mut seen = false;
            loop {
                let Some(now) = node.residents.now(&id) else { return };
                let compacted = node.residents.last_compaction(&id).is_some_and(|at| Some(at) != boundary);
                seen |= now.turn.is_some() || compacted || now.last_turn != previous;
                if now.turn.is_none() && now.last_turn != previous {
                    if compacted {
                        row.state = ControlState::Completed;
                        row.result = Some(Box::new(Controlled::Done { said: None }));
                    } else {
                        // A process exit can synthesize the turn's end before its
                        // compaction receipt arrives. No boundary is no proof of failure.
                        row.state = ControlState::Uncertain;
                        row.error =
                            Some(now.trouble.map(|trouble| trouble.text).unwrap_or_else(|| {
                                "the compaction's turn ended without confirming its outcome".into()
                            }));
                    }
                    break;
                }
                let waited = began.elapsed();
                if waited > COMPACTING || (!seen && waited > COMPACTION_BEGINS) {
                    row.state = ControlState::Uncertain;
                    row.error = Some("no end of the compaction was heard from its host".into());
                    break;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            // Its place goes now: compacted, the words after it go on; not
            // compacted, or not known to be, they wait for the user, as after a
            // failed turn. They are held before the control is let go.
            // One the World began of itself holds no words, whatever came of it.
            let why = (row.state != ControlState::Completed && !row.automatic)
                .then(|| row.error.clone().unwrap_or_else(|| "the compaction did not finish".into()));
            // The control is let go only once its words are held or released:
            // were it let go first, a restart would find nothing to hold them by.
            // A restart before it is done settles it then (`recover`).
            let held = until_written(&node, &id, "holding its queue after its compaction", || {
                crate::composer::forget_command(&node, &id, &row.id, why.as_deref())
            })
            .await;
            if held && until_written(&node, &id, "telling how its compaction ended", || finish(&node, &id, &row)).await
            {
                crate::reconciler::continue_after(&node, &id, true, false);
            }
        }
    });
}

/// Tries a write until it is done: one that fails now is tried again, a
/// minute apart at most, so a disk that comes back lets the queue go on
/// without a restart. Says whether it was done: not once the conversation
/// went, with what it would have written.
async fn until_written<F, Written>(node: &Node, id: &ResidentId, what: &str, mut write: F) -> bool
where
    F: FnMut() -> Written,
    Written: Future<Output = Result<(), Failure>>,
{
    let mut wait = Duration::from_secs(1);
    loop {
        match write().await {
            Ok(()) => return true,
            Err(_) if node.residents.settles(id).is_err() => return false,
            Err(error) => {
                node.log.line(format_args!(
                    "{id}'s controls, {what}: {}; trying again in {} s",
                    error.message,
                    wait.as_secs()
                ));
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(60));
            }
        }
    }
}

/// Controls done only between turns, waiting for the one under way: those
/// that change what the session is, and a new name, which reaches into the
/// host's own record of the session and is never written while the host
/// writes it too.
pub(crate) fn between_turns(control: &Control) -> bool {
    matches!(control, Control::Compact | Control::Rewind { .. } | Control::Fork { .. } | Control::Rename { .. })
        || matches!(control, Control::Command { name, path: None, .. }
            if matches!(name.as_str(), "compact" | "review" | "code-review" | "fork" | "rename"))
}

/// Controls a slash command asks for. While a turn runs, every one of them
/// waits in the queue among the words and is done in its order, the end of
/// what came before it standing for a turn's end; none is done at once for
/// being harmless mid-turn. What the model panel chooses, an answer to the
/// host, and what only reads are no slash commands.
pub(crate) fn slash(control: &Control) -> bool {
    matches!(control, Control::Compact | Control::Rename { .. } | Control::Fork { .. } | Control::Goal { .. })
        || matches!(control, Control::Command { name, args, path }
            if !(path.is_none() && name == "model" && args.trim().is_empty()))
}

/// `busy_now`, asked where finding the conversation's host may block.
pub(crate) async fn busy(node: &Arc<Node>, id: &ResidentId) -> Result<bool, Failure> {
    let (node, id) = (node.clone(), id.clone());
    fastctx_platform::task::blocking(move || busy_now(&node, &id)).await
}

pub(crate) fn busy_now(node: &Node, id: &ResidentId) -> Result<bool, Failure> {
    if node.residents.now(id).is_some_and(|now| now.turn.is_some()) || node.long_controls.of(id) {
        return Ok(true);
    }
    let (about, _) = node.residents.about(id).ok_or_else(|| Failure::new("unknown conversation"))?;
    if about.host.agent.as_str() == "codex"
        && let Some(thread) = about.session.as_deref()
    {
        // A thread the user opened on their own is served by no app-server
        // of the World's: the World runs no turn in it and controls nothing
        // there, so nothing of the World's keeps it busy. What comes for it
        // all the same, the end of a job it started, is kept for its next
        // call of a World tool.
        if !about.world_managed() {
            return Ok(false);
        }
        return Ok(node.codex.of(node, &about)?.busy(thread));
    }
    Ok(false)
}

/// Called with the action gate held. No gate is held while waiting for a turn to end.
pub(crate) async fn enqueue_if_busy(
    node: &Arc<Node>,
    id: &ResidentId,
    control: &Control,
) -> Result<Option<Controlled>, Failure> {
    // While a long control runs, every control told in the conversation
    // waits for it, not only those that wait for a turn.
    if !(between_turns(control) || slash(control) || (told(control) && node.long_controls.of(id))) {
        return Ok(None);
    }
    // A fork through a turn already ended takes that turn's history as it
    // stands, which the turn under way does not change: it is made at once,
    // the conversation going on undisturbed. A fork of the
    // whole, or through the turn under way, waits for that turn to end.
    if let Control::Fork { through: Some(turn), .. } = control
        && !node.long_controls.of(id)
        && node.residents.now(id).is_none_or(|now| now.turn.as_deref() != Some(turn.as_str()))
    {
        return Ok(None);
    }
    // Ones still waiting behind queued words keep their place ahead of it;
    // words handed over whose turn has not begun yet are a turn under way.
    if !busy(node, id).await? && pending(node, id).await?.is_empty() && !words_ahead(node, id, None).await? {
        return Ok(None);
    }
    let row = PendingControl {
        id: crate::speech::new_id("control").to_string(),
        control: control.clone(),
        at: jiff::Timestamp::now(),
        state: ControlState::Waiting,
        result: None,
        error: None,
        automatic: false,
    };
    storage::put(node, id, row.clone()).await?;
    // Its place among the words that wait: after them, until moved.
    let key = fastctx_types::NoticeId::try_from(row.id.clone()).map_err(|error| Failure::new(error.to_string()))?;
    crate::composer::place_command(node, id, &key).await?;
    event(node, id, &row).await?;
    schedule(node, id);
    Ok(Some(Controlled::Reported { said: Some("Waiting for the current turn to end.".into()), queued: Some(row.id) }))
}

/// Cancellation competes with the durable claim, not the long-running host operation.
pub(crate) async fn cancel(node: &Arc<Node>, id: &ResidentId, key: &str) -> Result<Controlled, Failure> {
    node.residents.active(id)?;
    let row = storage::cancel(node, id, key).await?;
    crate::composer::forget_command(node, id, &row.id, None).await?;
    schedule(node, id);
    Ok(Controlled::Done { said: Some("The waiting control was withdrawn.".into()) })
}

async fn finish(node: &Arc<Node>, id: &ResidentId, row: &PendingControl) -> Result<(), Failure> {
    storage::tell(node, id, row, true, false).await
}

/// Runs older waiting controls before a newly admitted action, while holding its action gate.
pub(crate) fn drain<'a>(
    node: &'a Arc<Node>,
    id: &'a ResidentId,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), Failure>> + Send + 'a>> {
    // The queue goes on to its end if the action that drains it goes away,
    // and is under way until then.
    let (node, id) = (node.clone(), id.clone());
    let doing = crate::reconciler::doing(&node, &id, crate::reconciler::Work::Drain);
    // Its caller holds the conversation's actions while what waits in the
    // queue asks its host, by design, as a control given directly does.
    let through = fastctx_platform::doing::held_through("control");
    let draining = crate::to_end::run(async move {
        let _doing = doing;
        drain_now(&node, &id).await
    });
    Box::pin(async move {
        let _through = through;
        draining.await
    })
}

fn drain_now<'a>(
    node: &'a Arc<Node>,
    id: &'a ResidentId,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), Failure>> + Send + 'a>> {
    Box::pin(crate::gate_waits::internal(Box::pin(async move {
        // What waits in the queue asks its host holding the conversation's
        // actions, by design, as a control given directly does.
        let _through = fastctx_platform::doing::held_through("control");
        loop {
            // A conversation sealed, or whose work stopped, settles what ended
            // and begins nothing: what waits is refused.
            node.residents.settles(id)?;
            let closed = match node.residents.active(id) {
                Ok(()) => None,
                Err(failure) if failure.is_refused() => Some(failure),
                Err(failure) => return Err(failure),
            };
            if RECOVERING.lock().contains(id) || (closed.is_none() && busy(node, id).await?) {
                return Ok(());
            }
            let mut rows = pending(node, id).await?;
            // A conversation sealed, or whose work stopped, whose turn ended
            // and whose work is all stopped hears no more of what ran: how a
            // control running then ended is not known, and it holds back no
            // other.
            if closed.is_some()
                && node.residents.now(id).is_none_or(|now| now.turn.is_none())
                && node.risk.all_stopped(node, id)
            {
                for row in rows.iter_mut().filter(|row| row.state == ControlState::Running) {
                    row.state = ControlState::Uncertain;
                    row.error = Some("the conversation was sealed, or its work stopped, as it ran".into());
                }
            }
            // Startup recovery settles abandoned attempts before admission opens.
            // A running row here belongs to this process, including a compaction
            // whose TurnStarted or completion notification has not arrived yet.
            if rows.iter().any(|row| row.state == ControlState::Running) {
                return Ok(());
            }
            // One the World began of itself that still waits was left by
            // its own beginning, which held this gate while it waited: it is
            // withdrawn, never done late (`control::compact_idle`).
            if let Some(row) = rows.iter().find(|row| row.automatic && row.state == ControlState::Waiting) {
                let mut row = row.clone();
                row.state = ControlState::Cancelled;
                row.error = Some("an idle compaction not begun is not begun later".into());
                finish(node, id, &row).await?;
                crate::composer::forget_command(node, id, &row.id, None).await?;
                continue;
            }
            if let Some(row) = rows.iter().find(|row| row.state != ControlState::Waiting) {
                finish(node, id, row).await?;
                let failed = (matches!(row.state, ControlState::Failed | ControlState::Uncertain) && !row.automatic)
                    .then(|| row.error.as_deref().unwrap_or("how it ended is not known"));
                crate::composer::forget_command(node, id, &row.id, failed).await?;
                continue;
            }
            if let Some(refusal) = closed {
                for mut row in rows {
                    row.state = ControlState::Failed;
                    row.error = Some(refusal.message.clone());
                    finish(node, id, &row).await?;
                    crate::composer::forget_command(node, id, &row.id, Some(&refusal.message)).await?;
                }
                return Ok(());
            }
            // Words before it in the one order go first; it waits for
            // their turn to end.
            let waiting: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
            let Some(next) = crate::composer::next_command(node, id, &waiting).await? else {
                return Ok(());
            };
            let Some(first) = rows.iter().find(|row| row.id == next) else {
                return Ok(());
            };
            if words_ahead(node, id, Some(first.at)).await? {
                return Ok(());
            }
            let key = control_key(first)?;
            if crate::lifecycle::retry::progress(node, id, &key)
                .await
                .map_err(failure)?
                .is_some_and(|progress| progress.next > jiff::Timestamp::now())
            {
                return Ok(());
            }
            if let Err(error) = ready(node, id, first).await {
                // One that cannot be done ends with why, and the queue goes
                // on; one that may be done later keeps its place and is
                // asked again.
                if crate::obligations::permanent(&error) {
                    // When how it ended cannot be written now, the queue
                    // waits for that (`settle_later` drains it again) rather
                    // than meet the same control again at once.
                    if refused(node, id, first.clone(), error).await {
                        continue;
                    }
                    return Ok(());
                }
                defer_host(node, id, first, &error.message).await?;
                return Ok(());
            }
            // Told as running in the same commit that took it (`ready`).
            let mut row = first.clone();
            row.state = ControlState::Running;
            // A long one runs on its own as one given directly does: the
            // gate let go, words and other controls waiting for it, the rest
            // of the queue taken up as it ends (`crate::control_long`).
            if crate::control_long::long(node, id, &row.control) {
                crate::control_long::start(node, id, row);
                return Ok(());
            }
            let result = execute(node, id, &row).await;
            let deferred = result.as_ref().err().is_some_and(|error| error.code == Some(FailureCode::HostUnavailable));
            // How it ended is told in its conversation; the queue goes on.
            if let Err(error) = end(node, id, row, result).await
                && error.code != Some(FailureCode::Told)
            {
                return Err(error);
            }
            if deferred {
                return Ok(());
            }
        }
    })))
}

/// The kind of job that drains a conversation's waiting controls.
pub(crate) const DRAINING: &str = "controls/drain";
/// Conversations drained at once. A drain mostly waits, for the
/// conversation's gate or its host, so many may.
const DRAINED_AT_ONCE: usize = 64;
/// The longest one drain may take: a control it runs may be a compaction.
const DRAINS_WITHIN: Duration = Duration::from_secs(45 * 60);
/// Drains in a row that may be dropped for taking too long before the job
/// is set aside until the conversation is poked again.
const DRAIN_TRIES: u32 = 5;

/// Conversations whose controls from before this start are not recovered
/// yet: their queue starts nothing, so recovery never mistakes a control
/// this process started for one a stop left running.
static RECOVERING: std::sync::LazyLock<fastctx_platform::sync::Mutex<std::collections::HashSet<ResidentId>>> =
    std::sync::LazyLock::new(Default::default);

/// The drains in a row that failed, and what the last said, by conversation:
/// what paces the next and keeps the log from repeating itself.
static FAILING: std::sync::LazyLock<
    fastctx_platform::sync::Mutex<std::collections::HashMap<ResidentId, (u32, String)>>,
> = std::sync::LazyLock::new(Default::default);

/// Asks for the conversation's waiting controls to be drained, as a job
/// (`fastctx_jobs`): one for the conversation however often it is asked.
/// Asked while a drain waits to be tried again, that one is due now; asked
/// while one runs, another follows it.
pub(crate) fn schedule(node: &Arc<Node>, id: &ResidentId) {
    crate::reconciler::tell(node, id);
    // A drill loses askings, to see the work found and asked for again.
    if !fastctx_platform::lab::drop_at("ask") {
        ask(node, id);
    }
}

/// Asks for the drain without telling the conversation's reconciler: what
/// `schedule` asks with, and the reconciler itself.
pub(crate) fn ask(node: &Arc<Node>, id: &ResidentId) {
    let job = fastctx_jobs::Job { kind: DRAINING, key: id.to_string(), unit: id.to_string(), payload: Vec::new() };
    if node.durable_jobs.ask_unkept(&job, fastctx_jobs::When::Now) {
        return;
    }
    let (database, jobs) = (node.database.clone(), node.durable_jobs.clone());
    fastctx_platform::task::spawn(async move {
        let bytes = job.key.len() * 2 + 64;
        if database.write_relaxed(bytes, move |db| fastctx_jobs::submit(db, &job)).await.is_ok() {
            jobs.stir(DRAINING);
        }
    });
}

/// Names what drains waiting controls, before the node's jobs start.
pub(crate) fn register(node: &Arc<Node>) {
    use fastctx_jobs::{Kind, Outcome, Taken};
    let jobs = node.durable_jobs.clone();
    let node = Arc::downgrade(node);
    let kept = node.clone();
    let run = move |taken: Taken| -> std::pin::Pin<Box<dyn Future<Output = Outcome> + Send>> {
        let node = node.upgrade();
        Box::pin(async move {
            let Some(node) = node else { return Outcome::Failed("the node is stopping".into()) };
            let Ok(id) = taken.unit.parse::<ResidentId>() else { return Outcome::Done };
            node.ready_for(&id).await;
            let failed = {
                let gate = gate(&node, &id);
                let _action = gate.lock().await;
                match node.residents.settles(&id) {
                    Ok(()) => drain(&node, &id).await.err(),
                    Err(_) => None,
                }
            };
            // A pass that failed, as to keep how a control ended, is made
            // again later rather than left until something else asks.
            let Some(error) = failed else {
                FAILING.lock().remove(&id);
                return Outcome::Done;
            };
            let failures = {
                let mut failing = FAILING.lock();
                let (failures, said) = failing.entry(id.clone()).or_default();
                if *said != error.message {
                    node.log.line(format_args!("executing {id}'s queued controls; trying again: {error}"));
                    *said = error.message;
                }
                *failures = failures.saturating_add(1);
                *failures
            };
            Outcome::Again { after: fastctx_net::again::backoff(failures) }
        })
    };
    let kind =
        Kind { name: DRAINING, at_once: DRAINED_AT_ONCE, within: DRAINS_WITHIN, tries: DRAIN_TRIES, ready: None };
    if let Some(node) = kept.upgrade() {
        crate::earlier_ways::register_job(&node, &jobs, kind, Arc::new(run));
    }
}

/// Whether words handed to the host (before `before`, where given) have not
/// been taken into a turn yet: a control waits for that turn.
pub(crate) async fn words_ahead(
    node: &Node,
    id: &ResidentId,
    before: Option<jiff::Timestamp>,
) -> Result<bool, Failure> {
    let directory = node.world.conversation(id);
    fastctx_platform::task::spawn_blocking(move || {
        let mut ahead = false;
        crate::inbox::pages(&directory, |page| {
            for words in page {
                // What waits came in the order it came: none after `before` is ahead.
                if before.is_some_and(|before| words.delivery.at >= before) {
                    return Ok(std::ops::ControlFlow::Break(()));
                }
                if words.delivery.notice.along().is_none()
                    && crate::delivery::input_turn(&directory, &words.delivery.id)?.is_none()
                    && crate::delivery::input_uncertainty(&directory, &words.delivery.id)?.is_none()
                {
                    ahead = true;
                    return Ok(std::ops::ControlFlow::Break(()));
                }
            }
            Ok(std::ops::ControlFlow::Continue(()))
        })
        .map_err(failure)?;
        Ok(ahead)
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))?
}

/// Drains the controls waiting, if any: what held them back may have gone.
pub(crate) fn poke(node: &Arc<Node>, id: &ResidentId) {
    schedule(node, id);
}

pub(crate) async fn recover(node: &Arc<Node>, id: &ResidentId) {
    if let Err(error) = recovered(node, id).await {
        // A row left running would keep the queue waiting for a control no
        // process runs: recovering is tried again, apart from the start, in
        // turn with the conversation's other actions.
        node.log.line(format_args!("recovering {id}'s controls, trying again: {error}"));
        RECOVERING.lock().insert(id.clone());
        let (node, id) = (node.clone(), id.clone());
        fastctx_platform::lasting::spawn(move || {
            let (node, id) = (node.clone(), id.clone());
            async move {
                let recovering = || async {
                    let actions = gate(&node, &id);
                    let _action = actions.lock().await;
                    recovered(&node, &id).await
                };
                let recovered = until_written(&node, &id, "recovering", recovering).await;
                RECOVERING.lock().remove(&id);
                if recovered {
                    schedule(&node, &id);
                }
            }
        });
        return;
    }
    schedule(node, id);
}

/// Settles every control a stop left: none of this process can be among
/// them, as none starts while this is still to do (`RECOVERING`).
async fn recovered(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    for mut row in pending(node, id).await? {
        if row.state == ControlState::Running {
            row.state = ControlState::Uncertain;
            let why = "the node stopped while this control was entering the host; its outcome is unknown and it was not repeated";
            row.error = Some(why.into());
            // Not known to have been done: the words after it wait for
            // the user, as after one that failed. They are held before
            // the control is let go, so stopping between the two leaves
            // the control to recover again, never words let through.
            crate::composer::forget_command(node, id, &row.id, (!row.automatic).then_some(why)).await?;
            finish(node, id, &row).await?;
        } else if row.state == ControlState::Waiting && row.automatic {
            // One the World began of itself and a stop left waiting is
            // withdrawn: begun again later it would be done out of its time.
            row.state = ControlState::Cancelled;
            row.error = Some("the node stopped before this idle compaction began; it was not begun later".into());
            crate::composer::forget_command(node, id, &row.id, None).await?;
            finish(node, id, &row).await?;
        } else if row.state != ControlState::Waiting {
            finish(node, id, &row).await?;
        }
    }
    Ok(())
}

fn failure(error: std::io::Error) -> Failure {
    Failure::new(format!("recording conversation controls: {error}"))
}
