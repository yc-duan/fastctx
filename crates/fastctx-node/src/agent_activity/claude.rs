//! Assign a turn to each run as its events arrive from the transcript.
//! A partial projection from a changed file is never exposed.

use super::{Node, Projection, Record};
use fastctx_hosts::claude::{subagents, transcript};
use fastctx_types::{
    ResidentId,
    ipc::Failure,
    session::{Happened, HostAgentStart, SessionEvent},
};
use std::sync::Arc;

pub(super) async fn read<P: Projection>(
    node: &Arc<Node>,
    resident: &ResidentId,
    agent: &str,
    mut record: Record<P>,
) -> Result<Record<P>, Failure> {
    if !subagents::valid_id(agent) {
        return Err(Failure::new(format!("{agent:?} is not the id of one of Claude Code's agents")));
    }
    let Some(path) = crate::claude::history::agent_record(node, resident, agent) else {
        record.unavailable = Some("Claude Code keeps no record of this agent: it removes old sessions itself".into());
        return Ok(record);
    };
    let agent = agent.to_owned();
    loop {
        let (reading, id) = (path.clone(), agent.clone());
        let (next, result) = fastctx_platform::task::blocking(move || {
            let result = project(&reading, &id, &mut record);
            (record, result)
        })
        .await;
        record = next;
        match result {
            Ok(()) => return Ok(record),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Failure::new(format!("{}: {error}", path.display()))),
        }
    }
}

fn project<P: Projection>(path: &std::path::Path, agent: &str, record: &mut Record<P>) -> std::io::Result<()> {
    record.restart();
    let mut turn = None;
    let mut count = 0;
    let read = transcript::visit_agent(path, agent, &mut |mut event| {
        if turn.is_none() || matches!(event.happened, Happened::Heard { .. }) {
            count += 1;
            let begun = format!("{agent}:{count}");
            record
                .append(SessionEvent { at: event.at, happened: Happened::TurnStarted { turn: begun.clone() } })
                .map_err(std::io::Error::other)?;
            turn = Some(begun);
        }
        let current = turn.clone().expect("a run began");
        match &mut event.happened {
            Happened::Heard { turn: slot, .. }
            | Happened::Health { turn: slot, .. }
            | Happened::Changed { turn: slot, .. } => *slot = Some(current),
            Happened::Began { turn: slot, .. }
            | Happened::Grew { turn: slot, .. }
            | Happened::Finished { turn: slot, .. }
            | Happened::Updated { turn: slot, .. }
            | Happened::Steps { turn: slot, .. } => *slot = current,
            _ => {}
        }
        record.append(event).map_err(std::io::Error::other)
    })?;
    let (call, meta) = subagents::meta(path, agent).map_or((None, None), |(call, meta)| (Some(call), Some(meta)));
    let start = HostAgentStart {
        id: agent.to_string(),
        call,
        kind: meta.as_ref().and_then(|meta| meta.kind.clone()),
        task: meta.as_ref().and_then(|meta| meta.task.clone()),
        background: meta.is_some_and(|meta| meta.background),
        ..Default::default()
    };
    let unavailable = (!read.problems.is_empty()).then(|| {
        format!(
            "{} part(s) of its record could not be read: {}",
            read.problems.len() + read.problems_omitted,
            transcript::listed(&read.problems, read.problems_omitted)
        )
    });
    record.agent = Some(start);
    record.unavailable = unavailable;
    Ok(())
}
