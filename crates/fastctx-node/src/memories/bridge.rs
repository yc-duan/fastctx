//! Independent inboxes for active organizers. Each opaque grant is
//! process-local and has no authority once the registration is dropped.

use super::{Library, Node};
use fastctx_platform::sync::Mutex;
use fastctx_types::ipc::Failure;
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc, oneshot};

pub(super) struct Invocation {
    pub name: String,
    pub input: Value,
    pub reply: oneshot::Sender<Result<String, String>>,
}

#[derive(Default)]
pub(super) struct Inbox(Mutex<std::collections::BTreeMap<String, mpsc::Sender<Invocation>>>);

pub(super) struct Open {
    library: Arc<Library>,
    grant: String,
    sender: mpsc::Sender<Invocation>,
    pub receive: mpsc::Receiver<Invocation>,
}
impl Drop for Open {
    fn drop(&mut self) {
        let mut current = self.library.inbox.0.lock();
        if current.get(&self.grant).is_some_and(|sender| sender.same_channel(&self.sender)) {
            current.remove(&self.grant);
        }
    }
}

impl Inbox {
    pub fn bind(library: &Arc<Library>, grant: &str) -> Open {
        let (sender, receive) = mpsc::channel(4);
        library.inbox.0.lock().insert(grant.to_owned(), sender.clone());
        Open { library: library.clone(), grant: grant.to_owned(), sender, receive }
    }

    pub fn accepts(&self, grant: &str) -> bool {
        self.0.lock().contains_key(grant)
    }
}

pub(crate) async fn tool(node: &Arc<Node>, grant: String, name: String, input: Value) -> Result<String, Failure> {
    let closed = || Failure::refused("this organizer is no longer active");
    if name == "run"
        || grant.len() != 64
        || !fastctx_types::memories::TOOLS.contains(&name.as_str())
        || fastctx_types::json_size(&input).map_or(true, |size| size > fastctx_types::memories::TOOL_BYTES)
    {
        return Err(Failure::refused("invalid archive tool request"));
    }
    let Some(library) = node.memories.assigned(&grant) else {
        return crate::background::tool(node, &grant, name, input).await;
    };
    if !library.current(node) || !(library.runner() || library.dream.accepts(&grant, &name)) {
        return Err(closed());
    }
    let (reply, answer) = oneshot::channel();
    {
        let guard = library.inbox.0.lock();
        let sender = guard.get(&grant).ok_or_else(closed)?;
        sender.try_send(Invocation { name: name.clone(), input, reply }).map_err(|_| closed())?;
    }
    let text = tokio::time::timeout(Duration::from_secs(45), answer)
        .await
        .map_err(|_| Failure::new("the archive did not respond in time"))?
        .map_err(|_| closed())?
        .map_err(Failure::not_run)?;
    if !library.current(node) || !(library.runner() || library.dream.accepts(&grant, &name)) {
        return Err(closed());
    }
    Ok(text)
}
