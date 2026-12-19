//! For a large handover, release an interrupted reservation before retrying.
//! A missing last input alone cannot distinguish a withdrawal from delivery.

use super::{Change, Handover, update};
use crate::{inbox, records};
use fastctx_storage::{Error, Priority};
use fastctx_types::layout::ConversationDir;
use std::io;

pub(super) const BATCH_BYTES: usize = 64 * 1024;
const BATCH_INPUTS: usize = 16;

pub(super) fn stage(directory: &ConversationDir, handover: &mut Handover) -> io::Result<()> {
    if let Err(error) = claim(directory, handover) {
        // No call to the host is possible yet. If the disk is unavailable,
        // the active head survives and startup finishes releasing the inputs.
        update(directory, handover, Change::Refused)?;
        return Err(error);
    }
    Ok(())
}

fn claim(directory: &ConversationDir, handover: &Handover) -> io::Result<()> {
    // Keep one oversized input on its own. The writer receives only
    // ids and checks each inbox row again inside the same transaction.
    let mut inputs = handover.inputs.iter().peekable();
    while inputs.peek().is_some() {
        let mut keys = Vec::new();
        let mut bytes = 0;
        while keys.len() < BATCH_INPUTS
            && let Some(input) = inputs.peek()
        {
            let size = fastctx_types::json_size(*input)?;
            if !keys.is_empty() && bytes + size > BATCH_BYTES {
                break;
            }
            bytes += size;
            keys.push(input.delivery.id.clone());
            inputs.next();
        }
        let last = inputs.peek().is_none().then(|| (handover.id.clone(), handover.revision.clone()));
        let charge = 512 + keys.iter().map(|key| key.as_str().len() + 32).sum::<usize>();
        records::write_at(directory, Priority::Interactive, charge, move |rows| {
            for key in &keys {
                inbox::sending_in(rows, key)?;
            }
            if let Some((id, revision)) = last {
                let started = rows.connection().execute(
                    "UPDATE handover_heads SET attempting=1 WHERE conversation=?1 AND identity=?2 AND revision=?3 \
                     AND active=1 AND attempting=0 AND turn IS NULL AND unresolved IS NULL",
                    (rows.conversation(), id.as_str(), revision),
                )?;
                if started != 1 {
                    return Err(Error::new("the handover changed while preparing its inputs"));
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}
