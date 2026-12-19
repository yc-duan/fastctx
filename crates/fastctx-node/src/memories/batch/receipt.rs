//! The first words of a new turn are durable before the host publishes
//! the turn's timeline. Read them early only when the two newest user
//! receipts prove that the reader would skip nothing between turns.

use super::{BYTE_BUDGET, Batch, Cursor, Happened, Node, Speaker, Target, Timestamp, Window};
use crate::session_record::search;
use fastctx_platform::{readings::counter, task};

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
        let mut users = history.recent("user", "", since, 2).ok()?.into_iter();
        let (_, event) = users.next()?;
        let Happened::Heard {
            delivery: Some(id),
            turn: Some(turn),
            from: Some(Speaker::User { .. }),
            notice: None,
            text,
            ..
        } = &event.happened
        else {
            return None;
        };
        if Some(id) != target.position.input.as_ref()
            || Some(turn) != target.running.as_ref()
            || event.at < since
            || text.len() > BYTE_BUDGET
        {
            return None;
        }
        let previous = match users.next().map(|(_, e)| e.happened) {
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
