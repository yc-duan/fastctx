//! One bounded rendezvous with the active turn. The opaque grant is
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

struct Binding {
    grant: String,
    sender: mpsc::Sender<Invocation>,
}

#[derive(Default)]
pub(super) struct Inbox(Mutex<Option<Binding>>);

pub(super) struct Open {
    library: Arc<Library>,
    sender: mpsc::Sender<Invocation>,
    pub receive: mpsc::Receiver<Invocation>,
}
impl Drop for Open {
    fn drop(&mut self) {
        let mut current = self.library.inbox.0.lock();
        if current.as_ref().is_some_and(|binding| binding.sender.same_channel(&self.sender)) {
            *current = None;
        }
    }
}

impl Inbox {
    pub fn bind(library: &Arc<Library>, grant: &str) -> Open {
        let (sender, receive) = mpsc::channel(4);
        *library.inbox.0.lock() = Some(Binding { grant: grant.to_owned(), sender: sender.clone() });
        Open { library: library.clone(), sender, receive }
    }

    pub fn accepts(&self, grant: &str) -> bool {
        self.0.lock().as_ref().is_some_and(|b| b.grant == grant)
    }
}

pub(crate) async fn tool(node: &Arc<Node>, grant: String, name: String, input: Value) -> Result<String, Failure> {
    let closed = || Failure::refused("this memory turn has ended");
    if grant.len() != 64
        || !fastctx_types::memories::TOOLS.contains(&name.as_str())
        || fastctx_types::json_size(&input).map_or(true, |size| size > 64 * 1024)
    {
        return Err(Failure::refused("invalid archive tool request"));
    }
    let library = node.memories.assigned(&grant).ok_or_else(closed)?;
    if !library.current(node) || !library.runner() {
        return Err(closed());
    }
    let (reply, answer) = oneshot::channel();
    {
        let guard = library.inbox.0.lock();
        let binding = guard.as_ref().filter(|b| b.grant == grant).ok_or_else(closed)?;
        binding.sender.try_send(Invocation { name, input, reply }).map_err(|_| closed())?;
    }
    let text = tokio::time::timeout(Duration::from_secs(45), answer)
        .await
        .map_err(|_| Failure::new("the archive did not respond in time"))?
        .map_err(|_| closed())?
        .map_err(Failure::not_run)?;
    if !library.current(node) || !library.runner() {
        return Err(closed());
    }
    Ok(text)
}
