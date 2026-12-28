//! Codex probes registered environments on resume, even if the turn that
//! added them is gone. Keep the endpoint responsive for this app-server's
//! lifetime, not the files. Each new lease replaces the endpoint and token.

use fastctx_platform::sync::Mutex;
use std::sync::{Arc, Weak};

pub(super) struct Endpoint(pub(super) tokio::task::JoinHandle<()>);

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Default)]
struct Entry {
    busy: bool,
    endpoint: Option<Endpoint>,
}

type Pool = Mutex<Vec<Entry>>;

#[derive(Default)]
pub(in crate::codex) struct Readers(Arc<Pool>);

pub(super) struct Slot {
    pool: Weak<Pool>,
    pub(super) index: usize,
}

impl Readers {
    pub(super) fn take(&self) -> Result<Slot, String> {
        let mut entries = self.0.lock();
        let index = match entries.iter().position(|entry| !entry.busy) {
            Some(index) => index,
            None if entries.len() < 64 => {
                entries.push(Entry::default());
                entries.len() - 1
            }
            None => return Err("too many turns are using media references at once".into()),
        };
        entries[index].busy = true;
        Ok(Slot { pool: Arc::downgrade(&self.0), index })
    }

    pub(super) fn register(&self, slot: &Slot, endpoint: Endpoint) {
        self.0.lock()[slot.index].endpoint = Some(endpoint);
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.upgrade() {
            pool.lock()[self.index].busy = false;
        }
    }
}
