//! Serialise listings separately so node startup cannot delay a ping,
//! a cancellation, or the completion of an already running tool.

use crate::{Output, Session, protocol::Protocol, relayed::Relayed, tools};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

struct Request {
    protocol: Protocol,
    id: Value,
    meta: Option<Value>,
}

pub(super) struct Listings {
    queue: mpsc::Sender<Request>,
    worker: JoinHandle<()>,
}

impl Listings {
    pub fn start(session: Arc<Session>, output: Output, relayed: Option<Arc<Relayed>>, writes_off: bool) -> Self {
        let (queue, mut requests) = mpsc::channel::<Request>(4);
        let worker = tokio::spawn(async move {
            while let Some(request) = requests.recv().await {
                let meta = request.meta.as_ref();
                let relayed_tools = async {
                    match &relayed {
                        Some(relayed) => relayed.tools().await,
                        None => Vec::new(),
                    }
                };
                let within = session.machines_wait(meta);
                let (machines, relayed_tools) =
                    tokio::join!(session.machines_to_list(meta, &output, within), relayed_tools);
                let mut tools = tools::definitions(writes_off, session.woken(), session.codex(meta), machines.as_ref());
                if let Some(listed) = tools.as_array_mut() {
                    listed.extend(relayed_tools);
                }
                output.send(&request.protocol.response(&request.id, json!({ "tools": tools }), true)).await;
                if relayed.as_ref().is_some_and(|relayed| relayed.answered()) {
                    output.send(&tools::list_changed()).await;
                }
                session.watch_tools(&output, meta);
            }
        });
        Self { queue, worker }
    }

    pub async fn request(&self, id: Value, meta: Option<Value>, protocol: Protocol) -> anyhow::Result<()> {
        self.queue
            .send(Request { protocol, id, meta })
            .await
            .map_err(|_| anyhow::anyhow!("the tool listing task stopped"))
    }

    pub async fn finish(self, connected: bool) -> Result<(), tokio::task::JoinError> {
        drop(self.queue);
        if !connected {
            self.worker.abort();
        }
        match self.worker.await {
            Err(error) if error.is_cancelled() => Ok(()),
            other => other,
        }
    }
}
