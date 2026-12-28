//! A thread's resume, unsubscribe and removal must be ordered together.
//! A turn on a different, already loaded thread needs none of that work.

use fastctx_platform::doing::{Mutex, Rank};
use fastctx_platform::leases::{Lease, Registry};
use tokio::sync::{Semaphore, SemaphorePermit};

pub(super) struct Loading {
    gates: Registry<String, Mutex<()>>,
    cold: Semaphore,
}

impl Default for Loading {
    fn default() -> Self {
        // Replaying a long thread can be memory intensive. Let a second
        // thread make progress without admitting an entire login at once.
        Self { gates: Registry::default(), cold: Semaphore::new(2) }
    }
}

impl Loading {
    pub(super) fn gate(&self, thread: &str) -> Lease<String, Mutex<()>> {
        self.gates.get_or_insert_with(&thread.to_owned(), || {
            Mutex::new(Rank::CODEX_LOADING, "loading a Codex thread", thread, ())
        })
    }

    pub(super) async fn resuming(&self) -> SemaphorePermit<'_> {
        self.cold.acquire().await.expect("the resume semaphore is never closed")
    }
}
