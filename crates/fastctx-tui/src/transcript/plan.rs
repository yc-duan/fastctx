//! A position between transcript items. Never add an item: the caret,
//! search results and the host record all retain their original indices.

use super::{Item, Prose, SendState, Sending, Speaker, Transcript};
use jiff::Timestamp;

impl Transcript {
    pub(crate) fn plan_position(&self, saved: Timestamp) -> Option<usize> {
        let mut end = self.items.len();
        let mut owner = None;
        let mut boundary = self.items.len();
        let mut newer = None;
        for (i, item) in self.items.iter().enumerate().rev() {
            let Item::Heard { from, at, turn, sending, .. } = item else { continue };
            if matches!(from, Some(Speaker::World)) || matches!(sending, Some(Sending { state: SendState::Failed, .. }))
            {
                continue;
            }
            if at.is_some_and(|at| at > saved) {
                if turn.is_none() || turn.as_ref() != newer {
                    boundary = end;
                    newer = turn.as_ref();
                }
                end = i;
                continue;
            }
            owner = turn.as_ref();
            if owner.is_some() && owner == newer {
                // A later user message steered the same turn.
                end = boundary;
            }
            break;
        }
        if end == 0 || (owner.is_none() && end < self.items.len()) {
            return None;
        }
        while let Some(Item::Ended { turn, .. }) = end.checked_sub(1).and_then(|i| self.items.get(i)) {
            if owner.is_some_and(|id| id != turn) {
                break;
            }
            end -= 1;
        }
        fn activity(item: &Item) -> Option<&str> {
            match item {
                Item::Tool { turn, .. }
                | Item::Activity { turn, .. }
                | Item::Prose { turn, kind: Prose::Thinking, .. } => Some(turn),
                _ => None,
            }
        }
        let tail = self.items.get(end.checked_sub(1)?)?;
        if let Some(current) = activity(tail) {
            // Tools remain individually readable. Only the position of the
            // card treats consecutive actions of the same turn as one.
            if owner.is_none_or(|id| id == current) {
                while end > 0 && activity(&self.items[end - 1]) == Some(current) {
                    end -= 1;
                }
            }
        } else if matches!(tail,Item::Prose{kind:Prose::Message,turn,..} if owner.is_none_or(|id|id==turn))
            || matches!(tail, Item::Command { .. })
        {
            end -= 1;
        }
        Some(end)
    }
}
