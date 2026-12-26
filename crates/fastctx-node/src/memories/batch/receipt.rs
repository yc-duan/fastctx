//! The first words of a new turn are durable before the host publishes
//! the turn's timeline. Read them early only when the two newest input
//! receipts prove that the reader would skip nothing between turns.

use super::{BYTE_BUDGET, Batch, Cursor, Happened, Node, Target, Timestamp, Window};
use crate::session_record::search;
use fastctx_platform::{readings::counter, task};
use fastctx_types::{Address, residents::Origin};
use std::cmp::Reverse;

pub(crate) async fn first(
    node: &std::sync::Arc<Node>,
    target: &Target,
    after: &Cursor,
    since: Timestamp,
) -> Option<Batch> {
    if target.running.is_none()
        || target.position.input.is_none()
        || after.input == target.position.input
        || after.ended != target.position.ended
        || after.turn.is_some() && after.turn != after.ended
        || after.offset != 0
    {
        return None;
    }
    let (node, target, after) = (node.clone(), target.clone(), after.clone());
    task::blocking(move || {
        let home = node.world.conversation(&target.resident);
        // A partial index or a transient read error simply leaves this
        // delivery to the ordinary timeline pass.
        let history = search::indexed(&home).ok()??;
        let (about, _) = node.residents.about(&target.resident)?;
        let mut inputs = history.recent("user", "", since, 2).ok()?;
        if let Origin::Colleague { asked_by, .. } = &about.origin {
            // User and requester can both speak in the same turn. Select
            // from one fence and keep only the newest pair across aliases.
            let machines = node.every_name(&asked_by.machine);
            if machines.len() > 8 {
                return None;
            }
            for machine in machines {
                let address = Address { machine, resident: asked_by.resident.clone() };
                inputs.extend(history.recent("resident", &search::address_key(&address), since, 2).ok()?);
                inputs.sort_unstable_by_key(|(sequence, event)| Reverse((event.at, *sequence)));
                inputs.dedup_by_key(|(sequence, _)| *sequence);
                inputs.truncate(2);
            }
        }
        let mut inputs = inputs.into_iter();
        let (_, event) = inputs.next()?;
        let Happened::Heard { delivery: Some(id), turn: Some(turn), from: Some(from), notice: None, text, .. } =
            &event.happened
        else {
            return None;
        };
        if !crate::memories::authored_input(&node, &about.origin, from)
            || Some(id) != target.position.input.as_ref()
            || Some(turn) != target.running.as_ref()
            || event.at < since
            || text.len() > BYTE_BUDGET
        {
            return None;
        }
        let previous = match inputs.next().map(|(_, e)| e.happened) {
            Some(Happened::Heard { delivery: Some(id), .. }) => Some(id),
            None => None,
            _ => return None,
        };
        if previous != after.input {
            return None;
        }
        let mut window = Window::new(&node, &target, after, since);
        let item = crate::timeline::names::named_base(&fastctx_types::likeness::delivery_name(id));
        if !window.add(event, super::Place { item: item.to_vec(), order: Vec::new() }) {
            return None;
        }
        counter("memories.source.early").add(1);
        Some(window.finish(false))
    })
    .await
}
