//! What one of the host's own agents in a resident's conversation did, as
//! its host keeps it (`world-gui.md`, 对话): a conversation's history tells
//! that an agent started and how it ended, and the agent's own record is
//! read here, on the machine its conversation lives on, when the user opens
//! it. Claude Code keeps each subagent's record beside its session's;
//! Codex keeps each agent it spawned as a thread of its own.

mod claude;
mod page;
mod record;

use crate::timeline::spill::Spill;
use fastctx_types::access::Written;
pub(crate) use record::{Projection, Record};
use std::sync::Arc;

use fastctx_types::ipc::Failure;
use fastctx_types::session::{AgentActivity, AgentWindow, HostAgentStart};
use fastctx_types::{Address, ResidentId};

use crate::Node;

/// How many agents deep a Codex agent may be spawned under the
/// conversation's own thread and still be one of its own: Codex refuses a
/// spawn deeper than its `agent_max_depth`, 1 by default; this bounds the
/// walk up through spawners a reply names, not what Codex allows.
const DEEPEST: usize = 16;

/// What the agent `agent` of the resident's conversation did, on whichever
/// machine the resident lives.
pub(crate) async fn read(
    node: &Arc<Node>,
    resident: ResidentId,
    machine: Option<Written>,
    agent: String,
    window: Option<AgentWindow>,
) -> Result<(Address, AgentActivity), Failure> {
    let local = machine.is_none() && node.residents.about(&resident).is_some();
    let machine = match machine {
        Some(machine) => machine,
        None if node.residents.about(&resident).is_some() => node.machine().into(),
        None => crate::colleagues::find_for(node, &fastctx_types::access::Acting::Here, &resident).await?,
    };
    if local || node.is_here(&machine) {
        let activity = here(node, &resident, &agent, window).await?;
        return Ok((Address { machine: machine.name, resident }, activity));
    }
    let call = fastctx_types::remote::RemoteCall::AgentActivity { resident: resident.clone(), agent, window };
    let written = &machine;
    match node
        .call(&fastctx_types::access::Acting::Here, written, fastctx_types::access::Purpose::Agents, call)
        .await
        .map_err(|failure| Failure::new(failure.to_string()))?
    {
        Ok(fastctx_types::remote::RemoteReply::AgentActivity { activity }) => {
            Ok((Address { machine: machine.name, resident }, *activity))
        }
        Ok(_) => Err(Failure::new(format!("{machine} answered something other than an agent's record"))),
        Err(failure) => Err(failure),
    }
}

/// What the agent `agent` of a resident of this machine did.
pub(crate) async fn here(
    node: &Arc<Node>,
    resident: &ResidentId,
    agent: &str,
    window: Option<AgentWindow>,
) -> Result<AgentActivity, Failure> {
    let events = record(node, resident, agent, page::Selection::new(window)).await?;
    fastctx_platform::task::blocking(move || events.finish()).await.map_err(Failure::new)
}

pub(crate) async fn record<P: Projection>(
    node: &Arc<Node>,
    resident: &ResidentId,
    agent: &str,
    output: P,
) -> Result<Record<P>, Failure> {
    let (about, _) = node
        .residents
        .about(resident)
        .ok_or_else(|| Failure::new(format!("no resident {resident} lives on {}", node.machine())))?;
    // Only its host knows what an agent did.
    crate::logins::workbench::works(node, &about)?;
    let record = Record::new(Spill::new(node.world.assets().join(crate::assets::SPILL), resident.as_str()), output);
    match about.host.agent.as_str() {
        "claude" => claude::read(node, resident, agent, record).await,
        "codex" => {
            let thread =
                about.session.clone().ok_or_else(|| Failure::new(format!("{resident} has no Codex thread yet")))?;
            let codex = node.codex.of(node, &about)?;
            let owner = Address { machine: node.machine(), resident: resident.clone() };
            codex_agent(&codex, &thread, agent, &owner, record).await
        }
        other => Err(Failure::new(format!("{other} keeps no agents of its own the World can read"))),
    }
}

/// What a thread Codex spawned for the conversation's thread `thread` did:
/// its own history, once it is known to be one of the conversation's own,
/// spawned by its thread or by an agent of it.
async fn codex_agent<P: Projection>(
    codex: &Arc<fastctx_hosts::codex::CodexHost>,
    thread: &str,
    agent: &str,
    owner: &Address,
    mut record: Record<P>,
) -> Result<Record<P>, Failure> {
    let failed = |error: String| Failure::new(format!("asking Codex about its agent {agent}: {error}"));
    let spawned = codex.spawned_by(agent).await.map_err(failed)?;
    let Some(spawned) = spawned else {
        return Err(Failure::new(format!("{agent} is not an agent of this conversation")));
    };
    let mut parent = spawned.parent.clone();
    let mut depth = 1;
    while parent != thread {
        depth += 1;
        let above = codex.spawned_by(&parent).await.map_err(failed)?;
        match above {
            Some(above) if depth <= DEEPEST => parent = above.parent,
            _ => return Err(Failure::new(format!("{agent} is not an agent of this conversation"))),
        }
    }
    if !codex.visit(agent, owner, &mut record).await.map_err(failed)? {
        // A thread stored before paginated history needs the host's
        // includeTurns response. Apply the same viewer boundaries.
        let events = codex.history(agent, owner).await.map_err(failed)?;
        record = fastctx_platform::task::blocking(move || {
            record.restart();
            for event in events {
                record.append(event)?;
            }
            Ok::<_, String>(record)
        })
        .await
        .map_err(failed)?;
    }
    record.agent = Some(HostAgentStart {
        id: agent.to_string(),
        parent: (spawned.parent != thread).then(|| spawned.parent.clone()),
        kind: spawned.role,
        name: spawned.nickname,
        model: spawned.model,
        background: true,
        ..Default::default()
    });
    Ok(record)
}
