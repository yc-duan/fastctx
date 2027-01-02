//! User input is always returned for review. Background notices that did
//! not reach Codex can travel again without a new action by the user.

use crate::{Node, delivery, speech};
use fastctx_types::{
    ResidentId,
    residents::{Notice, PendingState},
    session::{Happened, SessionEvent, Speaker},
};
use std::{io, sync::Arc};

pub(super) async fn missing(
    node: &Arc<Node>,
    id: &ResidentId,
    handover: delivery::Handover,
    certain: bool,
) -> io::Result<()> {
    let Some(turn) = handover.turn else { return Err(io::Error::other("unbound steering record")) };
    let mut user = Vec::new();
    let mut notify = Vec::new();
    for mut pending in handover.inputs {
        if matches!(pending.delivery.notice, Notice::Words { from: Speaker::User { .. }, .. } | Notice::Attached { .. })
        {
            user.push(pending.delivery);
        } else if certain && pending.reply_to().is_empty() {
            // A new attempt has a different id. Replaying this repair after
            // a restart finds exactly that attempt or its durable receipt.
            pending.delivery.id = speech::fixed_id("retry", &[pending.delivery.id.as_str(), &turn]);
            pending.state = PendingState::Waiting;
            pending.since = None;
            notify.push(pending);
        } else {
            let key = format!("uncertain:{}", pending.delivery.id);
            let event = SessionEvent {
                at: jiff::Timestamp::now(),
                happened: Happened::DeliveryUncertain {
                    delivery: pending.delivery.id,
                    why: "Codex stopped before confirming this notification.".into(),
                },
            };
            let kept = event.clone();
            if delivery::local(&node.world.conversation(id), move |directory| delivery::event(directory, &key, &kept))
                .await?
            {
                node.watchers.publish(id, &event);
            }
        }
    }
    if !notify.is_empty() {
        delivery::local(&node.world.conversation(id), move |directory| {
            for pending in notify {
                crate::inbox::keep(directory, &pending)?;
            }
            Ok(())
        })
        .await?;
        crate::lifecycle::retry::kick(node, id);
        fastctx_platform::readings::counter("codex.steering.notices_restored").add(1);
    }
    if user.is_empty() {
        return super::observed(node, id, &turn, handover.id.as_str()).await;
    }
    let count = user.len() as u64;
    crate::composer::returned::restore(node, id, handover.id, user, certain).await.map_err(io::Error::other)?;
    fastctx_platform::readings::counter("codex.steering.drafts_restored").add(count);
    Ok(())
}
