//! The World's observations used by autonomous goals and their reviewers.

mod activity;
pub(crate) mod compact;
pub(crate) mod debts;
mod diagnostics;
mod growth;
mod identity;
pub(crate) mod quota;
mod records;
pub(crate) mod review;
pub(crate) mod stopping;
pub(crate) mod submitted;
pub(crate) mod waiting;
pub(crate) mod words;
pub(crate) use activity::Activities;
pub(crate) use stopping::{classify, remember, source};

use crate::Node;
use fastctx_types::ResidentId;
use fastctx_types::session::{SessionEvent, TurnEnd};

pub(crate) async fn observe(node: &Node, resident: &ResidentId, event: SessionEvent) -> std::io::Result<SessionEvent> {
    node.turn_activity.observe(resident, &event);
    if matches!(
        event.happened,
        fastctx_types::session::Happened::TurnStarted { .. } | fastctx_types::session::Happened::Heard { .. }
    ) {
        crate::goals::engine::input_changed(node, resident);
    }
    diagnostics::observe(node, resident, event).await
}

pub(crate) fn freeze(node: &Node, resident: &ResidentId, turn: &str, end: &mut TurnEnd) {
    if let Some(activity) = node.turn_activity.get(resident).filter(|activity| activity.turn == turn) {
        let facts = end.facts.get_or_insert_with(Default::default);
        facts.world_started_at = Some(activity.began);
        facts.world_last_activity_at = Some(activity.last);
        facts.world_progress = activity.meaningful;
        facts.world_compacted = activity.compacted;
    }
}

pub(crate) fn ended(node: &Node, resident: &ResidentId, turn: &str) {
    node.turn_activity.forget(resident, turn);
}

/// Whether `resident` waits on anything now: a command here or elsewhere, a
/// colleague's answer or a timer (`waiting::collect`), any of
/// which may be asked of other machines. One already come (`Ended`) is
/// waited on no more.
pub(crate) async fn waits(
    node: &std::sync::Arc<Node>,
    resident: &ResidentId,
) -> Result<bool, fastctx_types::ipc::Failure> {
    let (_, handles) = waiting::collect(node, resident).await?;
    Ok(handles.iter().any(|handle| handle.liveness != fastctx_types::turn_evidence::Liveness::Ended))
}

pub(crate) async fn snapshot(
    node: &std::sync::Arc<Node>,
    resident: &ResidentId,
    requested: Option<String>,
    refresh_limits: bool,
) -> Result<fastctx_types::turn_evidence::TurnEvidence, fastctx_types::ipc::Failure> {
    use fastctx_types::ipc::Failure;
    use fastctx_types::turn_evidence::TurnEvidence;
    node.residents.active(resident)?;
    let requested = current_turn(node, resident, requested);
    let (actions, waiting) = waiting::collect(node, resident).await?;
    let place = node.places.using(resident.as_str()).await;
    node.residents.active(resident)?;
    let (about, _) = node.residents.about(resident).ok_or_else(|| Failure::new("unknown conversation"))?;
    let directory = node.world.conversation(resident);
    let waiting = growth::measure(directory.clone(), waiting).await.map_err(|error| Failure::new(error.to_string()))?;
    let (reading, subject) = (node.clone(), resident.clone());
    let read = move || -> std::io::Result<_> {
        let (node, resident) = (&reading, &subject);
        let turn = subject_turn(node, resident, requested)?;
        let (finished, stop) = outcome(node, resident, turn.as_deref(), about.host.agent.as_str())?;
        let end = finished.as_ref().map(|outcome| outcome.end.clone());
        let activity =
            node.turn_activity.get(resident).filter(|activity| Some(activity.turn.as_str()) == turn.as_deref());
        let facts = end.as_ref().and_then(|end| end.facts.as_deref());
        let started_at =
            activity.as_ref().map(|activity| activity.began).or_else(|| facts.and_then(|facts| facts.world_started_at));
        let last_activity_at = activity
            .as_ref()
            .map(|activity| activity.last)
            .or_else(|| facts.and_then(|facts| facts.world_last_activity_at));
        let calls =
            turn.as_deref().map(|turn| crate::run_facts::evidence(&directory, turn)).transpose()?.unwrap_or_default();
        let jobs = records::jobs(node, resident)?
            .into_iter()
            .filter(|job| job.record.turn.is_some() && job.record.turn == turn)
            .collect();
        let notices = turn
            .as_deref()
            .map(|turn| crate::session_record::search::all(&directory, "world-turn", turn))
            .transpose()?
            .unwrap_or_default()
            .into_iter()
            .map(|(_, event)| event)
            .collect();
        Ok(TurnEvidence {
            resident: resident.clone(),
            turn: turn.clone(),
            started_at,
            ended_at: finished.as_ref().map(|finished| finished.ended_at.unwrap_or(finished.at)),
            end_recorded_at: finished.as_ref().map(|finished| finished.at),
            last_activity_at,
            end,
            stop,
            actions: actions.into_iter().filter(|action| action.turn.is_some() && action.turn == turn).collect(),
            calls,
            jobs,
            job_updates: turn
                .as_deref()
                .map(|turn| crate::run_facts::job_updates(&directory, Some(turn)))
                .transpose()?
                .unwrap_or_default(),
            notices,
            waiting,
            quota: None,
        })
    };
    let mut facts = fastctx_platform::task::spawn_blocking(read)
        .await
        .map_err(|error| Failure::new(error.to_string()))?
        .map_err(|error| Failure::new(error.to_string()))?;
    if refresh_limits && let Some(source) = quota::Source::stopped(node, resident) {
        drop(place);
        let reading = quota::read(node, resident).await;
        if source.still(node, resident) {
            facts.quota = Some(reading);
        }
    }
    Ok(facts)
}

fn current_turn(node: &Node, resident: &ResidentId, requested: Option<String>) -> Option<String> {
    requested.or_else(|| node.residents.now(resident).and_then(|now| now.turn.or(now.last_turn)))
}

fn subject_turn(node: &Node, resident: &ResidentId, requested: Option<String>) -> std::io::Result<Option<String>> {
    if requested.is_some() {
        return Ok(requested);
    }
    Ok(crate::delivery::terminals(&node.world.conversation(resident))?
        .into_iter()
        .max_by_key(|finished| finished.queue_order)
        .map(|finished| finished.turn))
}

fn outcome(
    node: &Node,
    resident: &ResidentId,
    turn: Option<&str>,
    agent: &str,
) -> std::io::Result<(Option<crate::delivery::Finished>, Option<fastctx_types::turn_evidence::StopReason>)> {
    let Some(turn) = turn else { return Ok((None, None)) };
    let mut finished = crate::delivery::terminal(&node.world.conversation(resident), turn)?;
    if let Some(finished) = &mut finished
        && let Some(error) = diagnostics::get(node, resident, turn)?
    {
        diagnostics::augment(&mut finished.end, error);
    }
    let requested = source(node, resident, turn)?;
    let stop = finished.as_ref().map(|finished| classify(&finished.end, requested, agent));
    Ok((finished, stop))
}

/// The caller holds the room. A claim about the end of a turn requires
/// no network lookup of unrelated jobs or timers.
pub(crate) async fn ending(
    node: &std::sync::Arc<Node>,
    resident: &ResidentId,
    requested: Option<String>,
) -> Result<(Option<TurnEnd>, Option<fastctx_types::turn_evidence::StopReason>), fastctx_types::ipc::Failure> {
    use fastctx_types::ipc::Failure;
    node.residents.active(resident)?;
    let (about, _) = node.residents.about(resident).ok_or_else(|| Failure::new("unknown conversation"))?;
    let requested = current_turn(node, resident, requested);
    let (node, id) = (node.clone(), resident.clone());
    fastctx_platform::task::spawn_blocking(move || {
        let turn = subject_turn(&node, &id, requested)?;
        let (finished, stop) = outcome(&node, &id, turn.as_deref(), about.host.agent.as_str())?;
        Ok::<_, std::io::Error>((finished.map(|f| f.end), stop))
    })
    .await
    .map_err(|e| Failure::new(e.to_string()))?
    .map_err(|e| Failure::new(e.to_string()))
}
