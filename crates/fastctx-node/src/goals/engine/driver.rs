//! Stops are classified before their work is scheduled; live turns are never queried for quota.

use super::{checkpoint, clock, commit, failure, generation, materials, new_work, policy, timing};
use crate::Node;
use fastctx_types::ResidentId;
use fastctx_types::goals::runtime::{QuotaSource, Task};
use fastctx_types::goals::{Goal, Status};
use fastctx_types::ipc::Failure;

use std::sync::Arc;

/// How long words judged not known to have gone in hold the goal back: as
/// long as their host may still say it took them. After that they are what
/// the user sees and decides on, and the goal goes on.
const UNSETTLED: std::time::Duration = std::time::Duration::from_secs(5 * 60);

async fn busy(node: &Arc<Node>, id: &ResidentId) -> Result<bool, Failure> {
    let (node, id) = (node.clone(), id.clone());
    fastctx_platform::task::spawn_blocking(move || crate::control_queue::busy_now(&node, &id)).await.map_err(failure)?
}

pub(super) async fn quiet(node: &Arc<Node>, id: &ResidentId) -> Result<bool, Failure> {
    if crate::here::being_born(node, id) || busy(node, id).await? || crate::composer::input_busy(node, id).await? {
        return Ok(false);
    }
    let directory = node.world.conversation(id);
    let clear = fastctx_platform::task::spawn_blocking(move || -> std::io::Result<bool> {
        // Facts that ride along cannot start a turn or block autonomous work.
        Ok(!crate::inbox::any(&directory, |input| input.delivery.notice.along().is_none())?
            && !crate::inbox::uncertain_lately(&directory, UNSETTLED)?)
    })
    .await
    .map_err(failure)?
    .map_err(failure)?;
    Ok(clear && crate::control_queue::pending(node, id).await?.is_empty())
}

fn assistance_now(node: &Node, goal: &Goal) -> Result<Option<policy::QuotaHold>, Failure> {
    let id = &goal.resident.resident;
    let (about, _) = node.residents.about(id).ok_or_else(|| Failure::new("unknown conversation"))?;
    let selected = crate::session_options::read(node, id)?.model.or(about.model.clone());
    let Some((who, used)) = crate::usage::turn_limit(node, &about, selected.as_deref()) else { return Ok(None) };
    Ok(used.expires().map(|reset| policy::QuotaHold {
        source: QuotaSource::Assistance,
        reset,
        reason: used.said(who.as_ref()),
    }))
}

pub(super) async fn reconcile(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    let Some(account) = node.goals.views.lock().get(id).map(|view| view.account.clone()) else {
        return Ok(());
    };
    let gate = crate::control_queue::gate(node, id);
    let mut _action = gate.lock().await;
    let mut _place = node.places.using(id.as_str()).await;
    if node.residents.active(id).is_err() {
        return Ok(());
    }
    let Some(view) = node.goals.views.lock().get(id).cloned() else {
        return Ok(());
    };
    if view.account != account {
        super::schedule(node, id.clone());
        return Ok(());
    }
    if view.pending.is_some() {
        return Ok(());
    }
    let Some(mut goal) = view.goal.clone() else {
        return Ok(());
    };
    if goal.retired.is_some() || goal.status == Status::Complete {
        return Ok(());
    }
    if let Some(decision) = policy::settle_pause(&goal) {
        return commit(node, &view, decision).await;
    }
    if goal.active()
        && let Some((about, _)) = node.residents.about(id)
        && let Err(error) = crate::assists::admit_turn(node, id, &about).await
        && error.permanent
    {
        return commit(node, &view, policy::host_refused(goal, error.failure.message)).await;
    }
    timing(node, id, &view).await?;
    let restarted = checkpoint::restore(node, &mut goal).await?;
    if goal.runtime.pending.as_ref().is_some_and(|work| matches!(work.task, Task::Compact)) {
        return Ok(());
    }
    if busy(node, id).await? {
        if goal.active()
            && node.turn_activity.get(id).is_some_and(|activity| activity.meaningful)
            && let Some(decision) = policy::healthy(&goal)
        {
            return commit(node, &view, decision).await;
        }
        return Ok(());
    }
    // An earlier node could clear the review timer without releasing the
    // claim. A settled stop with no pending work still owes its report.
    if !goal.active()
        && goal.claim.is_some()
        && goal.runtime.pending.is_none()
        && goal.runtime.settled_turn.is_some()
        && goal.runtime.settled_turn == node.residents.now(id).and_then(|n| n.last_turn)
    {
        goal.claim = None;
        return commit(
            node,
            &view,
            policy::Decision {
                goal,
                kind: "review_obsolete",
                reason: "The earlier review is no longer pending.".into(),
            },
        )
        .await;
    }
    if !goal.active() && goal.claim.is_none() {
        return Ok(());
    }
    let latest = node.residents.now(id).and_then(|now| now.last_turn);
    let new_turn = latest.is_some() && latest != goal.runtime.settled_turn;
    if !new_turn
        && let Some(decision) = super::returned::undeliverable(node, &goal).await?
        && quiet(node, id).await?
    {
        return commit(node, &view, decision).await;
    }
    let mut observed = if new_turn || !goal.runtime.waiting.is_empty() {
        let read;
        (_action, _place, read) = super::evidence::read(node, id, &gate, (_action, _place), latest).await?;
        let Some(facts) = read else {
            super::schedule(node, id.clone());
            return Ok(());
        };
        if busy(node, id).await? {
            return Ok(());
        }
        Some(facts)
    } else {
        None
    };
    if let Some(facts) = &observed
        && let Some(decision) = super::returned::decision(node, &goal, facts, new_turn).await?
    {
        return commit(node, &view, decision).await;
    }
    if let Some(facts) = &observed
        && let Some(decision) = super::waiting::refresh(&goal, &facts.waiting)
    {
        return commit(node, &view, decision).await;
    }
    if new_turn {
        let mut facts = observed.take().expect("observed new turn");
        if goal.runtime.compacted_after.is_some()
            && facts
                .end
                .as_ref()
                .and_then(|end| end.facts.as_ref())
                .is_some_and(|facts| facts.world_compacted && !facts.world_progress)
        {
            goal.runtime.settled_turn = facts.turn.clone();
            return commit(
                node,
                &view,
                policy::Decision {
                    goal,
                    kind: "compaction_turn_settled",
                    reason: "The host's compaction turn ended.".into(),
                },
            )
            .await;
        }
        if let Some((key, _)) = materials::recent_owner(node, &goal).await?.last()
            && let Some(decision) = policy::owner_spoke(&goal, key)
        {
            return commit(node, &view, decision).await;
        }

        let normal =
            facts.stop.as_ref().is_some_and(|stop| stop.kind == fastctx_types::turn_evidence::StopKind::Completed);
        if !normal || quiet(node, id).await? {
            if !facts.stop.as_ref().is_some_and(|stop| {
                matches!(
                    stop.kind,
                    fastctx_types::turn_evidence::StopKind::UserStopped
                        | fastctx_types::turn_evidence::StopKind::ContextWindowExceeded
                ) || policy::oversized_output(&goal, stop)
            }) {
                // The host can take a minute. Do not hold either gate while it
                // answers or replay the retry checkpoint after that wait.
                let Some(source) = crate::turn_evidence::quota::Source::stopped(node, id) else {
                    return Ok(());
                };
                let before = generation(node, id);
                drop(_place);
                drop(_action);
                let reading = crate::turn_evidence::quota::read(node, id).await;
                let current = crate::turn_evidence::snapshot(node, id, facts.turn.clone(), false).await;
                _action = gate.lock().await;
                _place = node.places.using(id.as_str()).await;
                if !source.still(node, id)
                    || generation(node, id) != before
                    || node.goals.views.lock().get(id) != Some(&view)
                    || busy(node, id).await?
                    || (normal && !quiet(node, id).await?)
                {
                    return Ok(());
                }
                // Job completions or a late stop may have changed the evidence.
                let current = current?;
                if current.stop != facts.stop || current.end != facts.end || current.waiting != facts.waiting {
                    super::schedule(node, id.clone());
                    return Ok(());
                }
                facts.quota = Some(reading);
            }
            if let Some(decision) = policy::ended(
                &goal,
                &facts,
                assistance(node, &goal).await?,
                &clock(node),
                new_work(),
                generation(node, id),
            ) {
                if matches!(decision.kind, "idle_window" | "review_requested" | "standing_remind" | "standing_unwoken")
                {
                    waiting_known(&facts.waiting)?;
                }
                return commit(node, &view, decision).await;
            }
        }
    }
    if restarted && let Some(decision) = policy::retry_resumed(&goal, &clock(node), new_work()) {
        return commit(node, &view, decision).await;
    }
    if goal.runtime.pending.is_none() && quiet(node, id).await? {
        if let Some(decision) = policy::activated(&goal, &clock(node), new_work()) {
            return commit(node, &view, decision).await;
        }
        // A cancelled window may become idle again without another turn ending.
        if goal.active() && goal.runtime.settled_turn.is_some() {
            let facts = match observed.take() {
                Some(facts) => facts,
                None => {
                    let read;
                    (_action, _place, read) =
                        super::evidence::read(node, id, &gate, (_action, _place), goal.runtime.settled_turn.clone())
                            .await?;
                    let Some(facts) = read else {
                        super::schedule(node, id.clone());
                        return Ok(());
                    };
                    if !quiet(node, id).await? {
                        return Ok(());
                    }
                    facts
                }
            };
            waiting_known(&facts.waiting)?;
            let handles = policy::waiting(&facts.waiting);
            goal.runtime.waiting = handles;
            let since = clock(node).now;
            let (task, seconds) = if goal.runtime.waiting.is_empty() {
                (Task::Idle { generation: generation(node, id) }, policy::IDLE_SECONDS)
            } else {
                (Task::Remind { since }, policy::remind_seconds(&goal))
            };
            goal.runtime.pending = Some(fastctx_types::goals::runtime::Work {
                id: new_work(),
                due: since.checked_add(std::time::Duration::from_secs(seconds)).map_err(failure)?,
                turn: goal.runtime.settled_turn.clone(),
                task,
            });
            return commit(
                node,
                &view,
                policy::Decision {
                    goal,
                    kind: "idle_observation",
                    reason: "Observing the stopped conversation again.".into(),
                },
            )
            .await;
        }
    }
    Ok(())
}

pub(super) fn waiting_known(handles: &[fastctx_types::turn_evidence::WaitHandle]) -> Result<(), Failure> {
    if !policy::waiting(handles).is_empty() {
        return Ok(());
    }
    if let Some(handle) = handles.iter().find(|handle| {
        !handle.will_wake && matches!(handle.liveness, fastctx_types::turn_evidence::Liveness::Unknown { .. })
    }) {
        return Err(Failure::new(format!(
            "cannot establish whether {} on {} will wake the conversation: {}",
            handle.id, handle.machine, handle.summary
        )));
    }
    Ok(())
}

pub(super) async fn assistance(node: &Arc<Node>, goal: &Goal) -> Result<Option<policy::QuotaHold>, Failure> {
    let (node, goal) = (node.clone(), goal.clone());
    fastctx_platform::task::spawn_blocking(move || assistance_now(&node, &goal)).await.map_err(failure)?
}
