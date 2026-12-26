//! A conversation owns the goals it opens. Previously assigned goals keep
//! their recorded requester and any outstanding completion promise.

use super::{intents, operations, scope, state, words};
use crate::Node;
use fastctx_types::goals::{Author, Goal, Owner, Status, Updated, UserChange, View};
use fastctx_types::ipc::Failure;
use fastctx_types::residents::{About, Origin, Pending, PendingState};
use fastctx_types::session::Speaker;
use fastctx_types::{Address, NoticeId, ResidentId};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub(crate) fn ready(node: &Node) -> Result<(), Failure> {
    if !node.goals.records.available() {
        return Err(Failure::not_run(words::RECORDS_MISSING));
    }
    if !node.goals.context.available() {
        return Err(Failure::not_run(words::CONTEXT_MISSING));
    }
    Ok(())
}

/// Use the same accepted view that drives the conversation. Opening a team
/// does not start a separate account read per branch or copy goal text.
pub(crate) fn summary(node: &Node, about: &About) -> Option<fastctx_types::collab::GoalSummary> {
    use fastctx_types::collab::{GoalState, GoalSummary};
    let (account, summary) = {
        let views = node.goals.views.lock();
        let view = views.get(&about.id)?;
        let goal = view.goal.as_ref().filter(|goal| goal.retired.is_none())?;
        let state = match goal.status {
            Status::Active => GoalState::Active,
            Status::Complete => GoalState::Complete,
            Status::Blocked => GoalState::Blocked,
            Status::Paused => GoalState::Paused,
        };
        let until = if goal.active() { jiff::Timestamp::now() } else { goal.changed_at };
        let summary = GoalSummary {
            state,
            started_at: goal.created_at,
            elapsed_ms: (until.as_millisecond() - goal.created_at.as_millisecond()).max(0) as u64,
            id: Some(goal.id.clone()),
            parent: goal.parent.clone(),
            objective: None,
        };
        (view.account.clone(), summary)
    };
    node.serves(&about.acting, &account.hub, &account.account).then_some(summary)
}

/// Called under the handover action and management gates, before submitting the input.
pub(crate) async fn incoming(
    node: &Arc<Node>,
    resident: &ResidentId,
    about: &About,
    input: &Pending,
) -> Result<(), Failure> {
    if input.state != PendingState::Waiting {
        return Ok(());
    }
    let Origin::Colleague { asked_by, .. } = &about.origin else { return Ok(()) };
    let fastctx_types::residents::Notice::Words { from: Speaker::Resident { address }, .. } = &input.delivery.notice
    else {
        return Ok(());
    };
    if !super::same(node, address, asked_by) || !input.readers.iter().any(|reader| super::same(node, reader, asked_by))
    {
        return Ok(());
    }
    // An ordinary follow-up cannot change a goal opened in this chat.
    if node
        .goals
        .views
        .lock()
        .get(resident)
        .is_some_and(|view| view.goal.as_ref().is_none_or(|goal| !matches!(goal.owner, Owner::Conversation { .. })))
    {
        return Ok(());
    }
    reopen_blocked(node, resident, &input.delivery.id).await
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    delivery: NoticeId,
    attempt: Option<Attempt>,
}

#[derive(Serialize, Deserialize)]
struct Attempt {
    goal: String,
    expected: Option<u64>,
    operation: String,
}

/// Validates the released delivery receipt before its source is archived.
pub(crate) fn validate_legacy_receipt(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let receipt: Receipt = serde_json::from_slice(bytes)?;
    if path.file_stem().and_then(|name| name.to_str())
        != Some(fastctx_hands::files::content_hash(receipt.delivery.as_str().as_bytes()).as_str())
    {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "goal input belongs to another delivery"));
    }
    Ok(())
}

fn attempt(view: &View, delivery: &NoticeId) -> Option<Attempt> {
    let goal = view.goal.as_ref()?;
    if !matches!(goal.owner, Owner::Conversation { .. }) {
        return None;
    }
    (view.pending.is_none() && goal.status == Status::Blocked && goal.retired.is_none()).then(|| Attempt {
        goal: goal.id.clone(),
        expected: view.version,
        operation: format!("colleague-reopen:{delivery}:{}", view.version.unwrap_or(0)),
    })
}

/// A new message resumes only a blocked goal. The caller holds its handover gates.
/// Receipts include no-op decisions, so replay cannot resume a later block or pause.
pub(crate) async fn reopen_blocked(
    node: &Arc<Node>,
    resident: &ResidentId,
    delivery: &NoticeId,
) -> Result<(), Failure> {
    let Some(account) = scope::pinned(node, resident).await? else { return Ok(()) };
    let directory = node.world.conversation(resident);
    let path = directory
        .books()
        .join("goal-inputs")
        .join(format!("{}.json", fastctx_hands::files::content_hash(delivery.as_str().as_bytes())));
    let address = Address { machine: node.machine(), resident: resident.clone() };
    let reading = path.clone();
    let prior = fastctx_platform::task::spawn_blocking(move || crate::records::metadata::get::<Receipt>(&reading))
        .await
        .map_err(failure)?
        .map_err(failure)?;
    let mut receipt = match prior {
        Some(receipt) => receipt,
        None => {
            let view = operations::read(node, &address, &account).await?;
            let receipt = Receipt { delivery: delivery.clone(), attempt: attempt(&view, delivery) };
            keep(&path, &receipt).await?
        }
    };
    if receipt.delivery != *delivery {
        return Err(Failure::new(words::REUSED_OPERATION));
    }
    while let Some(pending) = &receipt.attempt {
        let result = if let Some(mut intent) = intents::read(&directory, &pending.operation).await.map_err(failure)? {
            operations::finish(node, &mut intent).await?
        } else {
            let view = operations::read(node, &address, &account).await?;
            let Some(goal) = view.goal.as_ref().filter(|goal| goal.id == pending.goal) else {
                receipt.attempt = None;
                keep(&path, &receipt).await?;
                return Ok(());
            };
            let Owner::Conversation { address: owner } = &goal.owner else {
                return Err(Failure::refused(words::OWNER_ONLY));
            };
            if view.pending.is_some() {
                receipt.attempt = None;
                keep(&path, &receipt).await?;
                return Ok(());
            }
            if view.version != pending.expected {
                Updated::Conflict { current: view.version }
            } else {
                let mut proposed = goal.clone();
                let at = jiff::Timestamp::now();
                // A message may resume a block, but cannot clear a user stop
                // recorded while this account update is in flight.
                state::user(
                    &mut proposed,
                    UserChange::Resume,
                    state::Change {
                        operation: &pending.operation,
                        author: Author::Resident { address: owner.clone() },
                        turn: None,
                        at,
                    },
                )?;
                let mut intent = intents::Intent {
                    access: None,
                    operation: pending.operation.clone(),
                    input_hash: pending.operation.clone(),
                    resident: address.clone(),
                    account: account.clone(),
                    expected: pending.expected,
                    proposed: Some(proposed),
                    at,
                    phase: intents::Phase::Prepared,
                };
                intents::keep(node, &directory, &intent).await.map_err(failure)?;
                super::recovery::schedule(node, address.clone());
                operations::finish(node, &mut intent).await?
            }
        };
        receipt.attempt = if matches!(result, Updated::Conflict { .. }) {
            let view = operations::read(node, &address, &account).await?;
            attempt(&view, delivery).filter(|next| next.goal == pending.goal)
        } else {
            None
        };
        receipt = keep(&path, &receipt).await?;
    }
    Ok(())
}

async fn keep(path: &std::path::Path, receipt: &Receipt) -> Result<Receipt, Failure> {
    let (path, bytes) = (path.to_path_buf(), serde_json::to_vec(receipt).map_err(failure)?);
    fastctx_platform::task::spawn_blocking(move || {
        let receipt: Receipt = serde_json::from_slice(&bytes)?;
        crate::records::metadata::change(&path, bytes.len(), move |rows, family| {
            if let Some(prior) = rows.get::<Receipt>(family, "value")? {
                if prior.delivery != receipt.delivery {
                    return Err(fastctx_storage::Error::new(words::REUSED_OPERATION));
                }
                // A completed input cannot become an instruction to reopen a
                // later block when an older worker finishes after cancellation.
                if prior.attempt.is_none() && receipt.attempt.is_some() {
                    return Ok(prior);
                }
                if let (Some(previous), Some(next)) = (&prior.attempt, &receipt.attempt) {
                    if previous.goal != next.goal {
                        return Err(fastctx_storage::Error::new(words::REUSED_OPERATION));
                    }
                    if previous.expected > next.expected {
                        return Ok(prior);
                    }
                }
            }
            rows.put(family, "value", &receipt)?;
            Ok(receipt)
        })
    })
    .await
    .map_err(failure)?
    .map_err(failure)
}

pub(super) fn authorize(
    node: &Node,
    resident: &Address,
    goal: Option<&Goal>,
    author: &mut Author,
    change: &UserChange,
) -> Result<(), Failure> {
    match author {
        Author::User { .. } => return Ok(()),
        Author::Resident { address } if matches!(change, UserChange::Pause | UserChange::Resume) => {
            if super::same(node, address, resident) {
                let goal = goal.ok_or_else(|| Failure::not_run(words::NO_GOAL))?;
                if goal.retired.is_some() || goal.status == Status::Complete {
                    return Err(Failure::not_run("this goal has ended"));
                }
                if matches!(change, UserChange::Resume) && goal.active() {
                    return Err(Failure::not_run("this goal is already active"));
                }
                return Ok(());
            }
            if let Some(Goal { owner: Owner::Conversation { address: owner }, .. }) = goal
                && super::same(node, address, owner)
                && !super::same(node, address, resident)
            {
                *address = owner.clone();
                return Ok(());
            }
        }
        // Resume retains the objective. Opening a new goal is separate.
        Author::Resident { address }
            if super::same(node, address, resident) && matches!(change, UserChange::Open { standing: false, .. }) =>
        {
            if goal.is_none_or(|goal| goal.status == Status::Complete) {
                return Ok(());
            }
            return Err(Failure::refused(words::GOAL_IN_FORCE));
        }
        _ => {}
    }
    Err(Failure::refused(words::OWNER_ONLY))
}

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}
