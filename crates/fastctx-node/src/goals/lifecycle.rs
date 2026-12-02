//! Local lifecycle facts end autonomous work immediately; account changes remain recoverable.

use super::{
    intents::{self, Intent, Phase},
    operations, scope, state, words,
};
use crate::Node;
use fastctx_types::authorization::DenialReason;
use fastctx_types::goals::{Author, Retired, Retirement, Status, Stop, StopKind, View};
use fastctx_types::ipc::Failure;
use fastctx_types::{Address, ResidentId};
use jiff::Timestamp;
use std::sync::Arc;
use std::time::Duration;

pub(crate) use super::hold::{Hold, HoldKind};

pub(crate) fn pending(
    node: &Node,
    id: &ResidentId,
    view: &View,
    held: Option<&Hold>,
) -> Option<fastctx_types::goals::Pending> {
    if let Some(held) = held
        && !held.superseded(view)
    {
        return Some(held.pending());
    }
    if let Some(at) = node.residents.removed(id)
        && view.goal.as_ref().is_some_and(|goal| goal.retired.is_none() && goal.status != Status::Complete)
    {
        return Some(fastctx_types::goals::Pending {
            action: fastctx_types::goals::PendingAction::End,
            reason: words::ARCHIVED.into(),
            at,
        });
    }
    None
}

/// Whether this conversation's goal still has a step to finish here: an
/// operation not yet applied, or a hold not yet settled.
pub(crate) fn unfinished(directory: &fastctx_types::layout::ConversationDir) -> std::io::Result<bool> {
    super::local::prepare_hold(directory)?;
    Ok(crate::records::read(directory, |rows| Ok(super::local::hold(rows)?.is_some()))?
        || !super::intents::pending(directory)?.is_empty())
}

pub(crate) async fn hold(node: &Arc<Node>, id: &ResidentId) -> std::io::Result<Option<Hold>> {
    let directory = node.world.conversation(id);
    fastctx_platform::task::spawn_blocking(move || {
        super::local::prepare_hold(&directory)?;
        crate::records::read(&directory, super::local::hold)
    })
    .await
    .map_err(std::io::Error::other)?
}

/// How long after some conversation changed the lifecycles of the goals of
/// those that did not are looked at again.
const OTHERS_AFTER: Duration = Duration::from_secs(5);

pub(crate) fn start(node: &Arc<Node>) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut residents = node.residents.changes();
            let mut views = node.views.subscribe();
            let mut goals = node.goals.changed.subscribe();
            // A pause set or let go holds, or frees, every conversation of a
            // subject at once.
            let mut pauses = node.risk.changes();
            let mut every = tokio::time::interval(Duration::from_secs(30));
            // As the goals' engine does (`engine::start`): a goal's lifecycle is
            // looked at when its own conversation changes, and with every other
            // a few seconds after some conversation did.
            let (mut seen, mut all) = (0u64, true);
            let mut others: Option<tokio::time::Instant> = None;
            loop {
                let moved = node.residents.changed_since(seen);
                seen = moved.at;
                let everyone = all || moved.everyone;
                let candidates: Vec<_> = node
                    .goals
                    .views
                    .lock()
                    .iter()
                    .filter(|(id, view)| {
                        (everyone || moved.has(id)) && view.goal.as_ref().is_some_and(|goal| goal.retired.is_none())
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                if everyone {
                    others = None;
                } else if moved.any() && others.is_none() {
                    others = Some(tokio::time::Instant::now() + OTHERS_AFTER);
                }
                for id in candidates {
                    if !node.goals.lifecycle.lock().insert(id.clone()) {
                        continue;
                    }
                    let node = node.clone();
                    fastctx_platform::lasting::spawn(move || {
                        let (node, id) = (node.clone(), id.clone());
                        async move {
                            if let Err(error) = reconcile(&node, &id).await {
                                node.log.line(format_args!("reconciling {id}'s goal lifecycle: {}", error.message));
                            }
                            node.goals.lifecycle.lock().remove(&id);
                        }
                    });
                }
                let rest = async {
                    match others {
                        Some(at) => tokio::time::sleep_until(at).await,
                        None => std::future::pending().await,
                    }
                };
                all = tokio::select! {
                    result = residents.changed() => { if result.is_err() { return; } false },
                    result = views.changed() => { if result.is_err() { return; } true },
                    result = goals.changed() => { if result.is_err() { return; } true },
                    result = pauses.changed() => { if result.is_err() { return; } true },
                    _ = every.tick() => true,
                    () = rest => true,
                };
            }
        }
    });
}

async fn reconcile(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    let gate = crate::control_queue::gate(node, id);
    let _action = gate.lock().await;
    let _place = node.places.using(id.as_str()).await;
    if node.residents.is_deleting(id) {
        return Ok(());
    }
    let Some(view) = node.goals.views.lock().get(id).cloned() else { return Ok(()) };
    let mut held = hold(node, id).await.map_err(failure)?;
    let view = if let Some(held) = &held {
        let directory = node.world.conversation(id);
        if intents::read(&directory, &held.operation)
            .await
            .map_err(failure)?
            .is_some_and(|intent| intent.phase.pending())
        {
            super::recovery::schedule(node, Address { machine: node.machine(), resident: id.clone() });
            return Ok(());
        }
        operations::read(node, &Address { machine: node.machine(), resident: id.clone() }, &view.account).await?
    } else {
        view
    };
    let (directory, checking) = (node.world.conversation(id), view.clone());
    held = fastctx_platform::task::spawn_blocking(move || {
        crate::records::write_at(&directory, fastctx_storage::Priority::Interactive, 1024, move |rows| {
            let held = super::local::hold(rows)?;
            if held.as_ref().is_some_and(|held| held.superseded(&checking)) {
                super::local::clear_hold(rows)?;
                Ok(None)
            } else {
                Ok(held)
            }
        })
    })
    .await
    .map_err(failure)?
    .map_err(failure)?;
    let Some(mut goal) = view.goal.clone() else { return Ok(()) };
    if goal.retired.is_some() {
        return Ok(());
    }
    let (kind, reason) = if let Some(held) = &held {
        (
            match held.kind {
                HoldKind::Archived => "archived",
                HoldKind::Assistance => "assistance_ended",
                HoldKind::UserStop => "user_stopped",
            },
            held.reason.clone(),
        )
    } else if node.residents.removed(id).is_some() {
        ("archived", words::ARCHIVED.to_string())
    } else {
        // One waiting for its quota would take itself up again once it
        // comes back, a pause of its login or not.
        let waiting =
            goal.status == Status::Paused && goal.stop.as_ref().is_some_and(|stop| stop.kind == StopKind::Quota);
        if !goal.active() && !waiting {
            return Ok(());
        }
        let Some((about, _)) = node.residents.about(id) else { return Ok(()) };
        // A pause of the use of its login (`risk`) holds every turn of the
        // conversation until a holder of the machine lets it go: its goal is
        // paused with it, and is the user's to take up again once the pause
        // is gone, as one whose assistance ended is. What it says names no
        // one: a conversation of several accounts is held by another's pause.
        if crate::risk::refusal(node, &about).is_some() {
            ("use_paused", words::USE_PAUSED.to_string())
        } else {
            if waiting || !crate::assists::assisting(node, &about.acting) {
                return Ok(());
            }
            match crate::assists::permitted(node, &about, &view.account) {
                Ok(()) => return Ok(()),
                Err(error)
                    if matches!(
                        error.denial,
                        Some(
                            DenialReason::LoginNotAssisting
                                | DenialReason::MachineNotShared
                                | DenialReason::AccountMissing
                                | DenialReason::AccountLocked
                                | DenialReason::CannotAct
                        )
                    ) =>
                {
                    ("assistance_ended", error.message)
                }
                Err(_) => return Ok(()),
            }
        }
    };
    let operation = format!("lifecycle:{}:{}:{kind}", goal.id, view.version.unwrap_or(0));
    let at = held.as_ref().map_or_else(Timestamp::now, |held| held.at);
    let base = held.as_ref().map_or(view.version, |held| held.base);
    let hold_kind = match kind {
        "archived" => HoldKind::Archived,
        "user_stopped" => HoldKind::UserStop,
        _ => HoldKind::Assistance,
    };
    let hold_operation = held
        .as_ref()
        .filter(|held| matches!(held.kind, HoldKind::UserStop))
        .map_or_else(|| operation.clone(), |held| held.operation.clone());
    if kind == "user_stopped" {
        goal.runtime.clears_stop = Some(hold_operation.clone());
    }
    goal.runtime.pending = None;
    if kind == "archived" {
        goal.retired = Some(Retired { at, why: Retirement::Archived });
    } else {
        goal.status = Status::Paused;
        goal.stop = Some(Stop {
            kind: if kind == "user_stopped" { StopKind::User } else { StopKind::Assistance },
            reason: reason.clone(),
            resume_at: None,
        });
        goal.claim = None;
    }
    state::remember(
        &mut goal,
        state::Change { operation: &operation, author: Author::World, turn: None, at },
        kind,
        reason.clone(),
    );
    let directory = node.world.conversation(id);
    let intent = Intent {
        access: None,
        operation: operation.clone(),
        resident: goal.resident.clone(),
        account: view.account.clone(),
        input_hash: operation.clone(),
        expected: view.version,
        proposed: Some(goal.clone()),
        at,
        phase: Phase::Prepared,
    };
    let expected = held.as_ref().map(|hold| hold.operation.clone());
    let next = Hold { goal: goal.id, operation: hold_operation, reason, base, at, kind: hold_kind };
    let saving = intent.clone();
    let committed = intents::committed(node, &intent);
    fastctx_platform::task::spawn_blocking(move || -> std::io::Result<()> {
        super::local::prepare_hold(&directory)?;
        intents::prepare(&directory)?;
        let bytes = serde_json::to_vec(&saving)?.len() + serde_json::to_vec(&next)?.len();
        crate::records::write_then_at(
            &directory,
            fastctx_storage::Priority::Interactive,
            bytes,
            move |rows| {
                intents::keep_in(rows, &saving)?;
                if super::local::hold(rows)?.as_ref().map(|hold| &hold.operation) == expected.as_ref() {
                    super::local::put_hold(rows, &next)?;
                }
                Ok(())
            },
            committed,
        )
    })
    .await
    .map_err(failure)?
    .map_err(failure)?;
    super::recovery::schedule(node, intent.resident.clone());
    operations::apply(node, id, &view).await?;
    let mut intent = intent;
    operations::finish(node, &mut intent).await.map(|_| ())
}

/// Removal retains the goal's account identity until deletion has collected its account records.
pub(crate) fn keeps_books(node: &Node, id: &ResidentId) -> Result<bool, Failure> {
    Ok(scope::pinned_now(node, id)?.is_some())
}

pub(crate) use super::deletion::{apply as delete, prepare as prepare_delete};

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}
