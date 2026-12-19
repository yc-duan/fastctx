//! A file published on the strength of a directory check must not
//! straddle a change of authority. Reading a record still takes just a
//! snapshot. An edit of limits alone does not participate in this order.

use super::{Catalog, Snapshot, Store};
use crate::store::BookEdit;
use fastctx_platform::sync::RwLockReadGuard;
use std::{ops::Deref, sync::Arc};

struct Checked<'a> {
    snapshot: Arc<Snapshot>,
    _permission: RwLockReadGuard<'a, ()>,
}

impl Deref for Checked<'_> {
    type Target = Snapshot;

    fn deref(&self) -> &Self::Target {
        &self.snapshot
    }
}

impl Catalog {
    /// Pin before taking the snapshot. A writer that got here first
    /// publishes its decision before this check can observe the catalog.
    pub(crate) fn for_publication(&self) -> impl Deref<Target = Snapshot> + '_ {
        let permission = self.publishing.read();
        Checked { snapshot: self.read(), _permission: permission }
    }
}

impl Store {
    /// Unclassified edits and changes to the set or order of grants
    /// always serialize with record publication. Compare the actual
    /// effects of an existing grant edit, including implicit management.
    pub(crate) fn changes_authority(&self, edit: &BookEdit) -> bool {
        if matches!(edit, BookEdit::Audit | BookEdit::Groups(_) | BookEdit::Tokens) {
            return false;
        }
        if !matches!(edit, &BookEdit::Relations(&["lends", "acting"])) {
            return true;
        }
        let Some(published) = &self.published else { return true };
        let prior = published.load();
        let before = &prior.book.directory;
        let after = &self.book.directory;
        before.acting != after.acting
            || before.assists.len() != after.assists.len()
            || !before
                .assists
                .iter()
                .zip(&after.assists)
                .all(|(left, right)| Arc::ptr_eq(left, right) || crate::manage::same_grant(left, right))
    }
}
