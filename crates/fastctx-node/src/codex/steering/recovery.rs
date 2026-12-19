//! A previous node may have accepted a steer before it knew how to track
//! admission, or settled a turn while leaving a newer node's markers alone.
//! Limit recovery to unfinished handovers and existing receipt markers.

use std::{collections::BTreeMap, io};

use fastctx_storage::Priority;
use fastctx_types::{layout::ConversationDir, residents::Notice, session::Speaker};

use crate::{delivery::Handover, records};

/// Only inspect user submissions in turns with multiple accepted batches.
/// Older hosts also sent tool outputs, which have no client message id and
/// must never be replayed based on the absence of a user message.
pub(crate) fn resume(directory: &ConversationDir, thread: &str, active: &[Handover]) -> io::Result<()> {
    let mut turns = BTreeMap::<String, Vec<&Handover>>::new();
    for handover in active {
        if let Some(turn) = &handover.turn {
            turns.entry(turn.clone()).or_default().push(handover);
        }
    }
    let mut possible = Vec::new();
    for (turn, batches) in turns {
        if batches.len() < 2 {
            continue;
        }
        for batch in batches {
            if !batch.inputs.is_empty()
                && batch.inputs.iter().all(|p| {
                    matches!(
                        p.delivery.notice,
                        Notice::Words { from: Speaker::User { .. }, .. } | Notice::Attached { .. }
                    )
                })
            {
                possible.push((turn.clone(), batch.id.clone()));
            }
        }
    }

    // Only the indexed prefix for this conversation is visited. Never
    // reconstruct handovers from the transcript or scan historical turns.
    let marked = records::read(directory, |rows| {
        let mut statement = rows.connection().prepare_cached(
            "SELECT DISTINCT CAST(arrival AS TEXT) FROM conversation_records
             WHERE conversation=?1 AND family=?2",
        )?;
        Ok(statement
            .query_map((rows.conversation(), super::FAMILY), |row| row.get::<_, String>(0))?
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?)
    })?;
    possible.retain(|(turn, _)| !marked.contains(turn));
    if marked.is_empty() && possible.is_empty() {
        return Ok(());
    }
    let thread = thread.to_owned();
    records::write_at(directory, Priority::Normal, (possible.len() + marked.len()) * 256, move |rows| {
        for (turn, id) in &possible {
            super::record(rows, id, turn, &thread)?;
        }
        // A pre-marker terminal worker could already have dropped its work
        // key. Only an actual terminal can be scheduled for settlement.
        rows.connection().execute(
            "INSERT OR IGNORE INTO terminal_work(conversation, turn)
             SELECT r.conversation, CAST(r.arrival AS TEXT) FROM conversation_records r
             WHERE r.conversation=?1 AND r.family=?2
               AND EXISTS (SELECT 1 FROM conversation_records e WHERE e.conversation=r.conversation
                   AND e.family=?3 AND e.identity=CAST(r.arrival AS TEXT))",
            (rows.conversation(), super::FAMILY, crate::delivery::terminals::FAMILY),
        )?;
        Ok(())
    })
}
