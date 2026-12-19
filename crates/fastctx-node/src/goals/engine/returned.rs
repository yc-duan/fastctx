//! A received result, rather than a producer disappearing, settles a background wait.

use super::{failure, policy};
use crate::Node;
use fastctx_types::layout::Here;
use fastctx_types::{
    goals::Goal,
    ipc::Failure,
    residents::Notice,
    session::Happened,
    turn_evidence::{Liveness, TurnEvidence, WaitKind},
};

fn decide(
    node: &Node,
    goal: &Goal,
    current_turn: &Option<String>,
    handles: &[fastctx_types::turn_evidence::WaitHandle],
    new_turn: bool,
) -> Result<Option<policy::Decision>, Failure> {
    if goal.runtime.waiting.is_empty() {
        return Ok(None);
    }
    for waiting in &goal.runtime.waiting {
        if waiting.completion.is_some()
            && handles.iter().any(|handle| {
                handle.kind == WaitKind::Colleague
                    && matches!(handle.liveness, Liveness::Ended)
                    && handle.completion == waiting.completion
                    && handle.id == waiting.id
                    && (handle.machine == waiting.machine
                        || node.names().names_of(&handle.machine).contains(&waiting.machine))
            })
        {
            return Ok(policy::wait_returned(goal, waiting));
        }
    }
    let directory = node.world.conversation(&goal.resident.resident);
    let mut selections = std::collections::BTreeSet::new();
    for waiting in &goal.runtime.waiting {
        if let Some(completion) = &waiting.completion {
            selections.insert(("delivery", completion.to_string()));
            selections.insert(("completion", completion.to_string()));
        } else if new_turn {
            selections.insert(("answer-turn", crate::session_record::search::turn_key(current_turn.as_deref())));
        }
    }
    let mut events = std::collections::BTreeMap::new();
    let history = crate::session_record::search::open(&directory).map_err(failure)?;
    for (tag, value) in selections {
        events.extend(history.all(tag, &value).map_err(failure)?);
    }
    for (_, event) in events {
        let Happened::Heard { delivery, turn, notice, .. } = &event.happened else { continue };
        for waiting in &goal.runtime.waiting {
            let returned = if let Some(expected) = &waiting.completion {
                delivery.as_ref() == Some(expected) || super::super::waiting::returned(node, waiting, &event, handles)
            } else if new_turn && turn == current_turn {
                matches!(notice.as_deref(), Some(Notice::Answer { colleague, .. })
                    if colleague.resident.as_str() == waiting.id
                    && (colleague.machine == waiting.machine || node.names().names_of(&colleague.machine).contains(&waiting.machine)))
            } else {
                false
            };
            if returned {
                return Ok(policy::wait_returned(goal, waiting));
            }
        }
    }
    Ok(None)
}

pub(super) async fn decision(
    node: &std::sync::Arc<Node>,
    goal: &Goal,
    facts: &TurnEvidence,
    new_turn: bool,
) -> Result<Option<policy::Decision>, Failure> {
    let (node, goal, turn, handles) = (node.clone(), goal.clone(), facts.turn.clone(), facts.waiting.clone());
    fastctx_platform::task::spawn_blocking(move || decide(&node, &goal, &turn, &handles, new_turn))
        .await
        .map_err(failure)?
}

/// Only an active goal waiting for this particular job can turn a failed
/// delivery into work. A stopped goal and a later activation inherit no wake.
pub(super) async fn undeliverable(
    node: &std::sync::Arc<Node>,
    goal: &Goal,
) -> Result<Option<policy::Decision>, Failure> {
    use fastctx_types::residents::{PendingState, WorldFact};
    if !goal.active()
        || !matches!(
            goal.runtime.pending.as_ref().map(|work| &work.task),
            Some(fastctx_types::goals::runtime::Task::Remind { .. })
        )
        || !goal.runtime.waiting.iter().any(|wait| wait.kind == Some(WaitKind::Job))
    {
        return Ok(None);
    }
    let directory = node.world.conversation(&goal.resident.resident);
    let since = goal.runtime.activated_at.unwrap_or(goal.created_at);
    let failed = fastctx_platform::task::blocking(move || {
        let mut jobs = std::collections::BTreeSet::new();
        crate::inbox::pages(&directory, |page| {
            for pending in page {
                if pending.state == PendingState::Waiting
                    && pending.delivery.at >= since
                    && let Notice::World { fact: WorldFact::DeliveryFailed { job: Some(job), .. }, .. } =
                        pending.delivery.notice
                {
                    jobs.insert(*job);
                }
            }
            Ok(std::ops::ControlFlow::Continue(()))
        })?;
        Ok::<_, std::io::Error>(jobs)
    })
    .await
    .map_err(failure)?;
    if failed.is_empty() {
        return Ok(None);
    }
    let mut updated = goal.clone();
    updated.runtime.waiting.retain(|wait| {
        wait.kind != Some(WaitKind::Job)
            || !failed.iter().any(|(machine, job)| {
                job.as_str() == wait.id
                    && (machine == &wait.machine || node.names().names_of(machine).contains(&wait.machine))
            })
    });
    if updated.runtime.waiting.len() == goal.runtime.waiting.len() {
        return Ok(None);
    }
    Ok(Some(policy::wait_failed(updated, &super::clock(node), super::new_work())))
}
