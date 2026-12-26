//! The host sees a local grant, never the private organizer's grant.
//! Closing a turn drops every unanswered tool request with the stream.
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::{ipc::Failure, memories::archive_tools};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};

pub(super) struct Call {
    pub name: String,
    pub input: Value,
    pub reply: oneshot::Sender<Result<String, String>>,
}

#[derive(Default)]
pub(in crate::background) struct Tools(Mutex<HashMap<String, (bool, mpsc::Sender<Call>)>>);

pub(super) struct Lease {
    node: Weak<Node>,
    key: String,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(node) = self.node.upgrade() {
            node.background.tools.0.lock().remove(&self.key);
        }
    }
}
impl Lease {
    pub fn bind(node: &Arc<Node>, key: &str, dream: bool, calls: mpsc::Sender<Call>) -> Self {
        node.background.tools.0.lock().insert(key.into(), (dream, calls));
        Self { node: Arc::downgrade(node), key: key.into() }
    }
}

pub(crate) async fn tool(node: &Arc<Node>, key: &str, name: String, input: Value) -> Result<String, Failure> {
    let expired = || Failure::refused("this organizer is no longer active");
    let (dream, calls) = node.background.tools.0.lock().get(key).cloned().ok_or_else(expired)?;
    if !archive_tools(dream).contains(&name.as_str()) {
        return Err(expired());
    }
    let (reply, answer) = oneshot::channel();
    calls.try_send(Call { name, input, reply }).map_err(|_| expired())?;
    tokio::time::timeout(Duration::from_secs(50), answer)
        .await
        .map_err(|_| expired())?
        .map_err(|_| expired())?
        .map_err(Failure::not_run)
}
