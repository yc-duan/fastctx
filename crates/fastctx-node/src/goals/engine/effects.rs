//! Timed effects re-read accepted goal work, and preserve its identity through replay.

use super::super::accepted;
use super::{checkpoint, clock, commit, driver, failure, generation, new_work, policy, words};
use crate::Node;
use crate::timers::store::Store;
use fastctx_types::goals::View;
use fastctx_types::goals::runtime::{Task, Verdict, Work};
use fastctx_types::ipc::Failure;
use fastctx_types::residents::{Delivery, Notice};
use fastctx_types::session::Speaker;
use fastctx_types::timers::{Action, Timer};
use std::sync::Arc;

fn matches(view: &View, goal: &str, work: &Work) -> bool {
    view.pending.is_none()
        && view.goal.as_ref().is_some_and(|current| {
            current.id == goal
                && current.retired.is_none()
                && current.runtime.pending.as_ref().is_some_and(|pending| pending.id == work.id)
        })
}

pub(crate) async fn fire(node: &Arc<Node>, store: &Arc<Store>, timer: &Timer) -> Result<(), Failure> {
    let Action::Goal { resident: id, goal: identity, work: work_id } = &timer.action else { unreachable!() };
    let gate = crate::control_queue::gate(node, id);
    let (mut action, mut place, fetched) = accepted::for_timer(node, &gate, id).await;
    if node.residents.deleted(id).is_some()
        || node.residents.removed(id).is_some()
        || node.residents.sealed(id).is_some()
        || node.residents.stopped(id).is_some()
    {
        store.complete(timer).await.map_err(failure)?;
        return Ok(());
    }
    let Some(timer) = store.begin(timer, clock(node).now).await.map_err(failure)? else {
        return Ok(());
    };
    let Some(view) = fetched? else {
        store.complete(&timer).await.map_err(failure)?;
        return Ok(());
    };
    let Some(work) =
        view.goal.as_ref().and_then(|goal| goal.runtime.pending.as_ref()).filter(|work| work.id == *work_id).cloned()
    else {
        store.complete(&timer).await.map_err(failure)?;
        return Ok(());
    };
    if !matches(&view, identity, &work) {
        store.complete(&timer).await.map_err(failure)?;
        return Ok(());
    }
    let mut goal = view.goal.clone().expect("matched goal");
    if let Some(decision) = policy::settle_pause(&goal) {
        commit(node, &view, decision).await?;
        store.complete(&timer).await.map_err(failure)?;
        return Ok(());
    }
    let restarted = checkpoint::restore(node, &mut goal).await?;
    // What waits for it and what its host refused are kept on disk.
    let known = if matches!(work.task, Task::Tell { .. } | Task::Retry { .. }) {
        let (reading, whose, input) = (node.clone(), id.clone(), work.id.clone());
        fastctx_platform::task::blocking(move || -> Result<_, Failure> {
            if !crate::inbox::knows(&reading.world.conversation(&whose), &input).map_err(failure)? {
                return Ok(None);
            }
            Ok(Some(crate::lifecycle::refused::get(&reading, &whose, &input).map_err(failure)?))
        })
        .await?
    } else {
        None
    };
    if let Some(refused) = known {
        let decision = match refused {
            Some(error) => Some(policy::host_refused(goal.clone(), error.message)),
            None => policy::delivered(&goal, &work.id),
        };
        if let Some(decision) = decision {
            commit(node, &view, decision).await?;
        }
        store.complete(&timer).await.map_err(failure)?;
        return Ok(());
    }
    let mut may_deliver = true;
    if let Task::Tell { advice: true, reviewer, .. } = &work.task {
        // An assignment can change independently of the conversation.
        // Ask outside both gates and then re-read the accepted work.
        let before = generation(node, id);
        drop(place);
        drop(action);
        let selection = if reviewer.is_some() {
            let link = node.link_of(&goal.account.hub).ok_or_else(|| failure("the review network is offline"))?;
            fastctx_net::background::reviewer(&link, &goal.account.account).await.map_err(failure)?
        } else {
            None
        };
        let fetched;
        (action, place, fetched) = accepted::for_timer(node, &gate, id).await;
        let Some(now) = fetched?.filter(|v| matches(v, identity, &work)) else {
            store.complete(&timer).await.map_err(failure)?;
            return Ok(());
        };
        if now != view || before != generation(node, id) {
            return Err(failure("the goal changed before advice could be delivered"));
        }
        may_deliver = selection.is_some_and(|s| Some(s.version) == *reviewer);
    }
    let waiting = if matches!(work.task, Task::Tell { advice: true, .. } | Task::Idle { .. } | Task::Remind { .. }) {
        let facts;
        (action, place, facts) = super::evidence::read(node, id, &gate, (action, place), work.turn.clone()).await?;
        let Some(facts) = facts else {
            return Err(Failure::new("the conversation changed while checking what can wake it"));
        };
        driver::waiting_known(&facts.waiting)?;
        facts.waiting
    } else {
        Vec::new()
    };
    let quiet = driver::quiet(node, id).await?;
    if let Task::Retry { stopped } = &work.task {
        if !quiet {
            return Err(Failure::new("goal retry waits for queued conversation input"));
        }
        // A previous version may have scheduled this before the upgrade.
        // Already accepted input was reconciled above.
        if policy::oversized_output(&goal, stopped) {
            if node.residents.now(id).is_some_and(|n| n.last_turn != work.turn) {
                super::schedule(node, id.clone());
                return Err(Failure::new("goal retry waits for the latest turn"));
            }
            commit(node, &view, policy::output_blocked(goal)).await?;
            store.complete(&timer).await.map_err(failure)?;
            return Ok(());
        }
        let exhausted = goal.runtime.retry.as_ref().is_some_and(|retry| retry.online_ms >= policy::FAILURE_LIMIT_MS);
        if restarted || exhausted {
            let stopped = goal.runtime.retry.as_ref().expect("retry checkpoint").last.clone();
            commit(node, &view, policy::failed(goal, stopped, &clock(node), new_work())).await?;
            store.complete(&timer).await.map_err(failure)?;
            return Ok(());
        }
    }
    match &work.task {
        Task::Tell { text, advice, .. } => {
            if *advice {
                if !quiet
                    || !policy::waiting(&waiting).is_empty()
                    || node.residents.now(id).is_some_and(|n| n.last_turn != work.turn)
                {
                    goal.runtime.pending = None;
                    commit(
                        node,
                        &view,
                        policy::Decision {
                            goal,
                            kind: "advice_cancelled",
                            reason: "Other work resumed before the suggestion was delivered.".into(),
                        },
                    )
                    .await?;
                    store.complete(&timer).await.map_err(failure)?;
                    return Ok(());
                }
                if !may_deliver {
                    commit(node, &view, policy::revoked_advice(goal)).await?;
                    store.complete(&timer).await.map_err(failure)?;
                    return Ok(());
                }
            } else if !quiet {
                return Err(Failure::new("goal delivery waits for queued conversation input"));
            }
            tell(node, &view, &work, &timer, text).await?;
        }
        Task::Retry { stopped } => {
            tell(node, &view, &work, &timer, &words::stopped(stopped)).await?;
        }
        Task::Idle { .. } => {
            if let Some(decision) = policy::idle_ready(
                &goal,
                &work.id,
                &generation(node, id),
                quiet && policy::waiting(&waiting).is_empty(),
                &clock(node),
                new_work(),
            ) {
                commit(node, &view, decision).await?;
            }
        }
        Task::Remind { .. } => {
            if let Some(decision) =
                policy::reminded(&goal, &work.id, &waiting, quiet, generation(node, id), &clock(node), new_work())
            {
                commit(node, &view, decision).await?;
            }
        }
        Task::Quota { .. } => {
            if !quiet {
                return Err(Failure::new("quota recovery waits for the conversation to be idle"));
            }
            let source = crate::turn_evidence::quota::Source::stopped(node, id)
                .ok_or_else(|| Failure::new("quota recovery waits for a stopped conversation"))?;
            let before = generation(node, id);
            drop(place);
            drop(action);
            let reading = crate::turn_evidence::quota::read(node, id).await;
            let (_action, _place, current) = accepted::for_timer(node, &gate, id).await;
            let Some(current) = current?.filter(|v| matches(v, identity, &work)) else {
                store.complete(&timer).await.map_err(failure)?;
                return Ok(());
            };
            if current != view
                || !source.still(node, id)
                || before != generation(node, id)
                || !driver::quiet(node, id).await?
            {
                return Err(Failure::new("the conversation changed during quota recovery"));
            }
            let codex = node.residents.about(id).is_some_and(|(about, _)| about.host.agent.as_str() == "codex");
            if let Some(decision) = policy::quota_ready(
                &goal,
                &work.id,
                driver::assistance(node, &goal).await?,
                Some(&reading),
                codex,
                &clock(node),
                new_work(),
            ) {
                commit(node, &view, decision).await?;
            }
        }
        Task::Review { cause, .. } => {
            let cause = *cause;
            let before = generation(node, id);
            drop(place);
            drop(action);
            let (observed, answer) = super::judging::run(node, &goal, &work, cause).await;
            let (_action, _place, current) = accepted::for_timer(node, &gate, id).await;
            let Some(current) = current? else {
                store.complete(&timer).await.map_err(failure)?;
                return Ok(());
            };
            if matches(&current, identity, &work) {
                let goal = current.goal.as_ref().expect("matched goal");
                let (_action, _place, facts) =
                    super::evidence::read(node, id, &gate, (_action, _place), work.turn.clone()).await?;
                let Some(facts) = facts else {
                    return Err(Failure::new("the conversation changed during review"));
                };
                driver::waiting_known(&facts.waiting)?;
                let quiet = driver::quiet(node, id).await?
                    && before == generation(node, id)
                    && node.residents.now(id).is_some_and(|n| n.last_turn == work.turn)
                    && policy::waiting(&facts.waiting).is_empty();
                use super::super::reviewer::Answer;

                let decision = match answer {
                    Answer::Judged(verdict, settings) => policy::reviewed(
                        goal,
                        &work.id,
                        (verdict, Some(settings)),
                        observed,
                        quiet,
                        &clock(node),
                        new_work(),
                    ),
                    Answer::Absent { reason } => policy::unreviewed(goal, &work.id, reason, quiet),
                    Answer::Offline { reason } if quiet => {
                        policy::review_unavailable(goal, &work.id, true, reason, &clock(node), new_work())
                    }
                    Answer::Failed { reason } if quiet => {
                        policy::review_unavailable(goal, &work.id, false, reason, &clock(node), new_work())
                    }
                    Answer::Offline { reason } | Answer::Failed { reason } => policy::reviewed(
                        goal,
                        &work.id,
                        (Verdict::Failed { reason }, None),
                        observed,
                        false,
                        &clock(node),
                        new_work(),
                    ),
                };
                if let Some(decision) = decision {
                    commit(node, &current, decision).await?;
                }
            }
        }
        Task::Compact => {
            if !quiet && !super::compaction::started(node, id, &work).await? {
                return Err(Failure::new("goal compaction waits for queued input"));
            }
            drop(place);
            drop(action);
            let mut outcome = super::compaction::run(node, id, &work).await?;
            let (_action, _place, current) = accepted::for_timer(node, &gate, id).await;
            let Some(current) = current? else {
                store.complete(&timer).await.map_err(failure)?;
                return Ok(());
            };
            if let fastctx_types::turn_evidence::Compacted::Failed { reason }
            | fastctx_types::turn_evidence::Compacted::Refused { reason } = &mut outcome
                && let (_, Some(stopped)) = crate::turn_evidence::ending(node, id, work.turn.clone()).await?
            {
                *reason = format!("{reason}\n{}", words::stopped(&stopped));
            }
            if matches(&current, identity, &work)
                && let Some(decision) = policy::compacted(
                    current.goal.as_ref().expect("matched goal"),
                    &work.id,
                    outcome,
                    &clock(node),
                    new_work(),
                )
            {
                commit(node, &current, decision).await?;
            }
        }
    }
    store.complete(&timer).await.map_err(failure)?;
    Ok(())
}

async fn tell(node: &Arc<Node>, view: &View, work: &Work, timer: &Timer, text: &str) -> Result<(), Failure> {
    let goal = view.goal.as_ref().expect("accepted work");
    let id = &goal.resident.resident;
    let management = node.residents.management(id)?;
    let _reading = management.read().await;
    let delivery = Delivery {
        id: work.id.clone(),
        at: timer.fired_at.expect("begun timer"),
        notice: Notice::Words {
            from: Speaker::World,
            text: text.into(),
            goal_report: None,
            goal_question: None,
            told: None,
        },
    };
    let result = crate::speech::tell_here_locked(node, id, delivery, crate::speech::Owed::Nobody).await;
    drop(_reading);
    if let Err(error) = result {
        if crate::lifecycle::refused::settled(&error) {
            return commit(node, view, policy::host_refused(goal.clone(), error.message)).await;
        }
        return Err(error);
    }
    if let Some(decision) = policy::delivered(goal, &work.id) {
        commit(node, view, decision).await?;
    }
    Ok(())
}
