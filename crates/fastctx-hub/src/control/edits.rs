//! Updates to an existing assistance keep the order of their connection.
//! They cannot end the asking session. Reads continue against the last
//! committed catalog even while another connection owns the writer.

use super::{Change, Hub, Out, Outq, Question, Refusal, Up, transport};
use fastctx_platform::task;
use std::sync::Arc;
use tokio::{sync::Semaphore, task::JoinHandle};

/// Waiting for the single catalog writer must not occupy the entire
/// blocking pool during a burst across many connections.
static ADMITTED: Semaphore = Semaphore::const_new(8);

#[derive(Default)]
pub(super) struct Edits {
    tail: Option<JoinHandle<()>>,
}

impl Edits {
    pub fn ordered(frame: &Up) -> bool {
        matches!(
            frame,
            Up::Ask {
                question: Question::Manage { change: Change::Assist { assisting: true, edit: Some(_), .. }, .. },
                ..
            }
        )
    }

    /// The request keeps its per-member and shared question permits,
    /// as well as its input byte budget, until it has a real answer.
    pub fn submit(
        &mut self,
        hub: &Arc<Hub>,
        out: &Outq,
        input: Option<transport::Input>,
        work: impl FnOnce() -> Result<(), Refusal> + Send + 'static,
    ) {
        let prior = self.tail.take();
        let held = crate::moving::Moving::hold(hub);
        let queue = out.clone();
        self.tail = Some(task::spawn(async move {
            let (_held, _input) = (held, input);
            if let Some(prior) = prior {
                let _ = prior.await;
            }
            let _place = ADMITTED.acquire().await.expect("permanent semaphore");
            match task::spawn_blocking(work).await {
                Ok(Ok(())) => {}
                Ok(Err(reason)) => {
                    let _ = queue.send(Out::End(reason));
                }
                Err(_) => queue.shut(),
            }
        }));
    }

    pub async fn finish(&mut self) {
        if let Some(prior) = self.tail.take() {
            let _ = prior.await;
        }
    }
}
