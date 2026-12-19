//! Keep cancellation handles only for outstanding requests. The budget
//! covers both payload size and the number of runnable requests.

use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::{AbortHandle, JoinSet};

const MEMORY: usize = fastctx_types::contract::REQUEST_BYTES;
const MINIMUM: usize = MEMORY / 128;

struct Running {
    handle: AbortHandle,
    relayed: bool,
}

pub(super) struct Pending {
    work: JoinSet<()>,
    running: HashMap<String, Running>,
    available: Arc<Semaphore>,
}

impl Pending {
    pub fn new() -> Self {
        Self { work: JoinSet::new(), running: HashMap::new(), available: Arc::new(Semaphore::new(MEMORY)) }
    }

    /// Reject before dispatch instead of blocking the host's cancellation
    /// notifications behind a full set of long-running calls.
    pub fn reserve(&self, key: &str, bytes: usize) -> Result<OwnedSemaphorePermit, &'static str> {
        if self.running.get(key).is_some_and(|task| !task.handle.is_finished()) {
            return Err("not run: another request with this id is still active");
        }
        self.available
            .clone()
            .try_acquire_many_owned(bytes.max(MINIMUM) as u32)
            .map_err(|_| "not run: too many outstanding tool calls; wait for a reply and try again")
    }

    pub fn start(
        &mut self,
        key: String,
        relayed: bool,
        space: OwnedSemaphorePermit,
        work: impl Future<Output = ()> + Send + 'static,
    ) {
        let handle = self.work.spawn(async move {
            let _space = space;
            work.await;
        });
        self.running.insert(key, Running { handle, relayed });
    }

    pub fn cancel(&mut self, id: &Value) {
        if let Some(task) = self.running.remove(&id.to_string()) {
            task.handle.abort();
        }
    }

    pub fn busy(&self) -> bool {
        !self.work.is_empty()
    }

    pub async fn completed(&mut self) -> Option<Value> {
        let (id, failed) = match self.work.join_next_with_id().await? {
            Ok((id, ())) => (id, false),
            Err(error) => {
                if error.is_panic() {
                    eprintln!("fastctx serve: a tool request stopped unexpectedly: {error}");
                }
                (error.id(), error.is_panic())
            }
        };
        // A cancelled request ID may already have been reused. Match the
        // actual task that exited, including when several end together.
        let mut request = None;
        self.running.retain(|key, task| {
            if task.handle.id() != id {
                return true;
            }
            if failed {
                request = serde_json::from_str(key).ok();
            }
            false
        });
        request
    }

    pub async fn close(mut self, connected: bool) {
        for task in self.running.values() {
            if !connected || task.relayed {
                task.handle.abort();
            }
        }
        while self.work.join_next().await.is_some() {}
    }
}
