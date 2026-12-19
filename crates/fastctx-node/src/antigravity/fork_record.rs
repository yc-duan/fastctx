//! An Antigravity fork's own record: what its source's turns showed, as the
//! World alone keeps it, carried over without holding the whole of it.

use std::sync::Arc;

use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::session::{Happened, SessionEvent};

use crate::Node;

/// Carries `parent`'s record into `child`'s, the attachments the source's
/// words brought held for the fork first, as before any of the record that
/// names them. The record is read through twice as of the same latest event:
/// once for the words, once into the fork's record a page at a time.
pub(super) fn carry(node: &Arc<Node>, parent: &ResidentId, child: &ResidentId) -> Result<(), Failure> {
    let source = node.world.conversation(parent);
    let mut files = crate::attachments::Inherited::default();
    let through = crate::session_record::each_through(&source, None, &mut |event| {
        if inherited(&event) && matches!(event.happened, Happened::Heard { .. }) {
            files.observe(node, parent, event);
        }
        Ok(())
    })
    .map_err(|error| Failure::new(error.to_string()))?;
    files.keep(node, parent, child)?;
    let mut seeding = crate::claude::fork_history::Seeding::new(node, child)?;
    seeding.inherit(&source, through, |event| inherited(event))?;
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
