//! A turn can end between the host accepting a steer and recording it.
//! Keep the original words separate from any new input the user has typed.

use super::{Entry, Node, ResidentId, document::Document, load, publish};
use fastctx_types::{
    NoticeId,
    composer::{Draft, Returned},
    ipc::Failure,
    residents::{Delivery, Notice},
    session::Speaker,
};
use std::sync::Arc;

pub(crate) async fn restore(
    node: &Arc<Node>,
    resident: &ResidentId,
    handover: NoticeId,
    words: Vec<Delivery>,
    certain: bool,
) -> Result<(), Failure> {
    let reason = if certain {
        "Codex did not receive this message before the turn stopped. Send it again when ready."
    } else {
        "Codex could not confirm this message. Check the conversation before sending it again."
    };
    let mut entries = Vec::with_capacity(words.len());
    for delivery in words {
        let (from, draft) = match delivery.notice {
            Notice::Words { from: Speaker::User { machine }, text, .. } => {
                (machine, Draft { text, ..Draft::default() })
            }
            Notice::Attached { message, text } => {
                (message.from, Draft { text, attachments: message.attachments, ..Draft::default() })
            }
            _ => return Err(super::failure("only a user's words can be returned to the composer")),
        };
        entries.push(Entry {
            id: crate::speech::fixed_id("returned", &[delivery.id.as_str()]),
            from,
            document: Document::from_view(draft)?,
            editors: Default::default(),
            error: Some(reason.into()),
            submitted: None,
            command: false,
            returned: Some(if certain { Returned::NotRecorded } else { Returned::Unconfirmed }),
        });
    }
    let cell = node.composers.cell(resident);
    let mut cell = cell.lock().await;
    load(node, resident, &mut cell).await?;
    let mut next = cell.take().expect("loaded");
    entries.retain(|entry| !next.queue.iter().any(|other| other.id == entry.id));
    let at = next.queue.iter().take_while(|entry| entry.returned.is_some()).count();
    next.queue.splice(at..at, entries);
    next.held = Some(reason.into());
    next.returned.push(handover);
    publish(node, resident, &mut cell, next).await
}
