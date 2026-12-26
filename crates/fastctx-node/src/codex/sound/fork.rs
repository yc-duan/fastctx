//! A branch only inherits results that survived its cut, never grants.
//! Resolve each item in the parent's durable record. The child pins the
//! originals before publishing playback cards that name them.

use super::{Node, ResidentId, result_id};
use crate::{attachments, delivery, session_record};
use fastctx_types::ipc::Failure;
use fastctx_types::session::{Happened, SessionChange, generated::Sound};

fn failure(error: std::io::Error) -> Failure {
    Failure::new(error.to_string())
}

pub(in crate::codex) fn inherit(
    node: &Node,
    parent: &ResidentId,
    child: &ResidentId,
    original: &str,
    branch: &str,
    items: Vec<(String, String)>,
) -> Result<(), Failure> {
    let source = node.world.conversation(parent);
    let target = node.world.conversation(child);
    for batch in items.chunks(16) {
        let mut pins = attachments::Inherited::default();
        let mut cards = Vec::new();
        for (turn, item) in batch {
            let id = result_id(original, turn, item);
            let key = crate::speech::fixed_id("event", &[id.as_str()]);
            let Some(mut event) = session_record::keyed(&source, key.as_str()).map_err(failure)? else {
                continue;
            };
            let Happened::Changed { turn: Some(recorded), change: SessionChange::Metadata { metadata } } =
                &mut event.happened
            else {
                continue;
            };
            let Some(mut sound) = Sound::read(metadata) else { continue };
            if &*recorded != turn || &sound.item != item || sound.id != id {
                continue;
            }
            for file in &sound.files {
                pins.generated(file.clone());
            }
            sound.id = result_id(branch, turn, item);
            *metadata = sound.metadata();
            cards.push((sound.id, event));
        }
        if !cards.is_empty() {
            pins.keep(node, parent, child)?;
            for (id, event) in cards {
                delivery::event(&target, id.as_str(), &event).map_err(failure)?;
            }
            crate::timeline::attached(node, child);
        }
    }
    Ok(())
}
