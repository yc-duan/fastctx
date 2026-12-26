//! A presence report and its counters can outlive a directory delta. Keep
//! the field choices made when cutting each view, including when its source
//! was offline and had no values to show.

use super::{Apart, View};
use fastctx_types::access::Rights;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Fields {
    pub(super) reach: bool,
    pub(super) own: bool,
    pub(super) desktop: bool,
    pub(super) others: bool,
    pub(super) withheld: bool,
    pub(super) counters: Rights,
}

#[derive(Clone)]
pub(crate) struct Projection {
    pub(crate) view: View,
    fields: Arc<[Fields]>,
    // A newly hidden peer can disappear from every other peer's path list.
    apart: Option<Arc<Apart>>,
}

impl Projection {
    pub(super) fn new(view: View, fields: Vec<Fields>, apart: Apart) -> Self {
        Self { view, fields: fields.into(), apart: apart.any().then(|| Arc::new(apart)) }
    }

    /// A different audience for live fields needs a whole view with a
    /// fresh presence watermark. A delta alone would let an earlier report
    /// restore the old fields. A change of labels or limits does not.
    pub(crate) fn needs_baseline(&self, before: &Self) -> bool {
        if self.apart != before.apart {
            return true;
        }
        if self.view.members.len() == before.view.members.len()
            && self.view.members.iter().zip(&before.view.members).all(|(a, b)| a.name == b.name && a.key == b.key)
        {
            return self.fields != before.fields;
        }
        let old: HashMap<_, _> = before
            .view
            .members
            .iter()
            .zip(before.fields.iter())
            .map(|(member, fields)| (&member.name, (member.key, fields)))
            .collect();
        self.view.members.iter().zip(self.fields.iter()).any(|(member, fields)| {
            old.get(&member.name).is_some_and(|(key, was)| *key != member.key || *was != fields)
        })
    }
}
