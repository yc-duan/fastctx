//! A connection owns its subscription tasks. A worker can stop before
//! sending anything, so its join result, not a message from the worker,
//! tells the connection when to close that subscription.

use fastctx_types::ipc::Failure;
use std::collections::HashMap;
use tokio::task::{AbortHandle, Id, JoinSet};

#[derive(Default)]
pub(crate) struct Tasks {
    running: JoinSet<Result<(), Failure>>,
    subscriptions: HashMap<Id, u64>,
}

impl Tasks {
    #[track_caller]
    pub(crate) fn start(
        &mut self,
        subscription: u64,
        work: impl Future<Output = Result<(), Failure>> + Send + 'static,
    ) -> AbortHandle {
        let task = self.running.spawn(fastctx_platform::task::timed(work));
        self.subscriptions.insert(task.id(), subscription);
        task
    }

    /// Include aborted workers until the runtime has released their state.
    pub(crate) fn len(&self) -> usize {
        self.running.len()
    }

    /// Cancelled subscriptions were removed by the caller, which has
    /// already taken responsibility for their last packet.
    pub(crate) async fn next(&mut self) -> Option<(u64, Result<(), Failure>)> {
        let (task, result) = match self.running.join_next_with_id().await? {
            Ok(ended) => ended,
            Err(error) => (error.id(), Err(Failure::new("the watch task stopped unexpectedly"))),
        };
        let id = self.subscriptions.remove(&task).expect("registered watch task");
        Some((id, result))
    }
}
