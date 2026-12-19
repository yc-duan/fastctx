//! Positions in the transcript, without inserting synthetic host items.
use super::{Item, Transcript};
use jiff::Timestamp;

impl Item {
    fn started(&self) -> Option<Timestamp> {
        match self {
            Self::Heard { at, .. } => *at,
            Self::Tool { at, .. } | Self::Prose { at, .. } | Self::Activity { at, .. } => Some(*at),
            _ => None,
        }
    }
}

impl Transcript {
    pub(crate) fn first_time(&self) -> Option<Timestamp> {
        self.items.iter().find_map(Item::started)
    }

    /// Both inputs are in reading order. An updated tool or a growing
    /// message keeps the moment it first appeared.
    pub(crate) fn plan_positions(&self, times: impl Iterator<Item = Timestamp>) -> Vec<usize> {
        let mut index = 0;
        times
            .map(|at| {
                while index < self.items.len() && self.items[index].started().is_none_or(|start| start <= at) {
                    index += 1;
                }
                index
            })
            .collect()
    }
}
