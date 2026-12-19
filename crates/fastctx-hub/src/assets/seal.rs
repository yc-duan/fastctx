//! A grant, checkpoint or publication must exclude recovery until it
//! commits. Reading the current seal, however, must not queue behind an
//! unrelated grant waiting for disk. An adjustment which cannot change
//! membership or access also needs only to exclude recovery.

use fastctx_platform::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

#[derive(Default)]
pub(super) struct Seal {
    order: Mutex<()>,
    value: RwLock<Option<String>>,
}

pub(crate) struct Held<'a> {
    value: RwLockReadGuard<'a, Option<String>>,
    _order: Option<MutexGuard<'a, ()>>,
}

impl std::ops::Deref for Held<'_> {
    type Target = Option<String>;
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl Seal {
    pub fn hold(&self) -> Held<'_> {
        let order = self.order.lock();
        Held { value: self.value.read(), _order: Some(order) }
    }

    pub fn limits(&self) -> Held<'_> {
        Held { value: self.value.read(), _order: None }
    }

    pub fn change(&self) -> RwLockWriteGuard<'_, Option<String>> {
        self.value.write()
    }

    pub fn current(&self) -> Option<String> {
        self.value.read().clone()
    }
}
