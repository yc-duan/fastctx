//! One lazily built directory index per immutable link view. Slow readers
//! may finish using their original view without pinning other views.

use super::Link;
use crate::directory::View;
use crate::directory_index::Index;
use fastctx_platform::sync::Mutex;
use std::sync::{Arc, OnceLock, Weak};

#[derive(Default)]
pub(super) struct Cache(Mutex<Entry>);

#[derive(Default)]
struct Entry {
    view: Weak<View>,
    index: Arc<OnceLock<Arc<Index>>>,
}

impl Cache {
    /// The new view changed only fields that the directory index does not read.
    pub(super) fn inherit(&self, previous: &Weak<View>, next: &Arc<View>) {
        let mut entry = self.0.lock();
        if entry.view.ptr_eq(previous) {
            entry.view = Arc::downgrade(next);
        }
    }

    pub(super) fn get(&self, view: &Arc<View>) -> Arc<Index> {
        let index = {
            let mut entry = self.0.lock();
            if !entry.view.ptr_eq(&Arc::downgrade(view)) {
                *entry = Entry { view: Arc::downgrade(view), index: Arc::default() };
            }
            entry.index.clone()
        };
        index.get_or_init(|| Arc::new(Index::new(view))).clone()
    }
}

impl Link {
    /// Use together with `view`, even if a newer view arrives during this call.
    pub fn view_index(&self, view: &Arc<View>) -> Arc<Index> {
        self.inner.history_catalogs.index.get(view)
    }
}
