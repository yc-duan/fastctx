//! An Antigravity fork's own record: what its source's turns showed, as the
//! World alone keeps it, carried over without holding the whole of it.

use std::sync::Arc;

use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::session::{Happened, SessionEvent};

use crate::Node;

/// How many of the source's events are taken at a time into the fork's
/// record, each page's reading let go before its events are written.
const SEED_PAGE: usize = 64;

/// Carries `parent`'s record into `child`'s, the attachments the source's
/// words brought held for the fork first, as before any of the record that
/// names them. The record is read through twice as of the same latest event:
/// once for the words, once into the fork's record a page at a time.
pub(super) fn carry(node: &Arc<Node>, parent: &ResidentId, child: &ResidentId) -> Result<(), Failure> {
    let source = node.world.conversation(parent);
    let mut heard = Vec::new();
    let through = crate::session_record::each_through(&source, None, &mut |event| {
        if inherited(&event) && matches!(event.happened, Happened::Heard { .. }) {
            heard.push(event);
        }
        Ok(())
    })
    .map_err(|error| Failure::new(error.to_string()))?;
    crate::attachments::inherit(node, parent, child, &heard)?;
    drop(heard);
    let mut seeding = crate::claude::fork_history::Seeding::new(node, child)?;
    // The fork's record is in the same database: writing it within a page's
    // reading would hold that reading open across every write, and the
    // database's log could not be checkpointed while the record is carried.
    let (mut after, mut through) = (0, Some(through));
    loop {
        let page = crate::session_record::page(&source, after, through, SEED_PAGE)
            .map_err(|error| Failure::new(error.to_string()))?;
        through = Some(page.latest);
        if page.events.is_empty() {
            break;
        }
        after = page.next;
        for (_, event) in page.events {
            if inherited(&event) {
                seeding.take(&event)?;
            }
        }
        if after >= page.latest {
            break;
        }
    }
    seeding.finish()
}

/// Whether an event of its source belongs in a fork's record: what the
/// source's turns said and did, not what was said of the source itself, as
/// its forks, title, menus and context, nor a control of it under way.
fn inherited(event: &SessionEvent) -> bool {
    match &event.happened {
        Happened::Heard { turn, .. } | Happened::Changed { turn, .. } | Happened::Health { turn, .. } => turn.is_some(),
        Happened::TurnStarted { .. }
        | Happened::TurnEnded { .. }
        | Happened::Began { .. }
        | Happened::Grew { .. }
        | Happened::Updated { .. }
        | Happened::Finished { .. }
        | Happened::Steps { .. } => true,
        _ => false,
    }
}
