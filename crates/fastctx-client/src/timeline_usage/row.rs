//! One allocation per counted item. The entry in the hash table and the
//! time-ordered view refer to the same row. Only the item defines identity:
//! a corrected event may move, disappear, or stop contributing to usage.

use super::events::{Fact, WhatCounted};
use super::meters::Point;
use std::borrow::Borrow;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

enum Place {
    Timeline { order: [u8; 8], item: [u8; 32] },
    Other { order: Box<[u8]>, item: Box<[u8]> },
}

pub(super) struct Row {
    place: Place,
    pub fact: Fact,
}

impl Row {
    pub fn new(item: Vec<u8>, order: Vec<u8>, fact: Fact) -> Arc<Self> {
        let place = match (order.as_slice().try_into(), item.as_slice().try_into()) {
            (Ok(order), Ok(item)) => Place::Timeline { order, item },
            _ => Place::Other { order: order.into_boxed_slice(), item: item.into_boxed_slice() },
        };
        Arc::new(Self { place, fact })
    }

    pub fn place(&self) -> (&[u8], &[u8]) {
        match &self.place {
            Place::Timeline { order, item } => (order, item),
            Place::Other { order, item } => (order, item),
        }
    }

    pub fn item(&self) -> &[u8] {
        self.place().1
    }

    pub fn footprint(&self) -> usize {
        let extra = match &self.place {
            Place::Timeline { .. } => 0,
            Place::Other { order, item } => order.len() + item.len() + 32,
        };
        let snapshot = match &self.fact.kind {
            WhatCounted::Request(_) => size_of::<Point>(),
            _ => size_of::<usize>(),
        };
        // Arc counters and allocation overhead. Variable-length text and
        // the hash table are accounted for separately.
        size_of::<Self>() + 32 + extra + snapshot
    }
}

pub(super) struct Indexed(pub Arc<Row>);

impl Borrow<[u8]> for Indexed {
    fn borrow(&self) -> &[u8] {
        self.0.item()
    }
}

impl PartialEq for Indexed {
    fn eq(&self, other: &Self) -> bool {
        self.0.item() == other.0.item()
    }
}

impl Eq for Indexed {}

impl Hash for Indexed {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.item().hash(state);
    }
}
