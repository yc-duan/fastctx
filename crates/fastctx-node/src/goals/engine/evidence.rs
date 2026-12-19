//! A wait for a colleague or a remote job can take a full
//! network timeout. Recheck the local decision before using its answer.
use super::generation;
use crate::Node;
use crate::data::places::Using;
use fastctx_platform::doing::{Mutex, MutexGuard};
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::turn_evidence::TurnEvidence;
use std::sync::Arc;

type Guards<'a> = (MutexGuard<'a, ()>, Using);

pub(super) async fn read<'a>(
    node: &Arc<Node>,
    id: &ResidentId,
    gate: &'a Mutex<()>,
    held: Guards<'a>,
    turn: Option<String>,
) -> Result<(MutexGuard<'a, ()>, Using, Option<TurnEvidence>), Failure> {
    let state = || {
        let view = node
            .goals
            .views
            .lock()
            .get(id)
            .map(|v| (v.account.clone(), v.version, v.pending.clone(), v.goal.as_ref().map(|g| g.id.clone())));
        let now = node.residents.now(id).map(|n| (n.turn, n.last_turn, n.activity, n.since));
        (view, now, node.residents.availability(id), generation(node, id))
    };
    let before = state();
    drop(held);
    let result = crate::turn_evidence::snapshot(node, id, turn, false).await;
    let action = gate.lock().await;
    let room = node.places.using(id.as_str()).await;
    if node.residents.active(id).is_err() || before != state() {
        return Ok((action, room, None));
    }
    Ok((action, room, Some(result?)))
}
