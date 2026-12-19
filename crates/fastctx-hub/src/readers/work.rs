//! Cancelling an asynchronous reader cannot release capacity still occupied by disk I/O.

use super::Reading;
use crate::outq::Outq;
use std::{future::Future, sync::Arc};
use tokio::{task::JoinError, time::Instant};

tokio::task_local! {
    static PERMIT: Arc<Reading>;
}

pub(crate) async fn run<T>(
    permit: Arc<Reading>,
    out: &Outq,
    deadline: Instant,
    work: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    PERMIT
        .scope(permit, async {
            tokio::select! {
                biased;
                () = out.closed() => Err("the reader's connection closed".into()),
                () = tokio::time::sleep_until(deadline) => Err("the hub read did not finish within 55 seconds".into()),
                answer = work => answer,
            }
        })
        .await
}

/// A whole inventory still occupies the reader's budget until its bytes
/// are ready for the bounded output queue, even when its caller disconnects.
pub(crate) async fn finish(
    out: &Outq,
    id: u64,
    answer: Result<fastctx_net::wire::Told, String>,
    permit: Option<Arc<Reading>>,
) {
    let out = out.clone();
    let queued = Instant::now();
    fastctx_platform::task::blocking(move || {
        let _permit = permit;
        fastctx_platform::readings::timing("hub.answer.thread").record(queued.elapsed());
        let _ = out.answer(id, answer);
    })
    .await;
}

pub(crate) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, JoinError> {
    let Ok(permit) = PERMIT.try_with(Arc::clone) else {
        return fastctx_platform::task::spawn_blocking(work).await;
    };
    let queued = Instant::now();
    let task = fastctx_platform::task::spawn_blocking(move || {
        let _permit = permit;
        let began = Instant::now();
        fastctx_platform::readings::timing("hub.read.thread").record(queued.elapsed());
        let result = work();
        fastctx_platform::readings::timing("hub.read.work").record(began.elapsed());
        result
    });
    let _abort = Abort(task.abort_handle());
    task.await
}

struct Abort(tokio::task::AbortHandle);

impl Drop for Abort {
    fn drop(&mut self) {
        self.0.abort();
    }
}
