//! Only a node started for an editor window has this lifetime. Other local
//! interfaces can join it. The connection itself is the lease, so a crashed
//! extension host cannot leave an orphan or a stale file to clean up.

use crate::Node;
use fastctx_types::{ipc::Peer, node_lifetime::NodeLifetime, residents::Activity};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

pub(crate) struct Windows(Option<watch::Sender<usize>>);

pub(crate) struct Client(watch::Sender<usize>);

impl Drop for Client {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

impl Windows {
    pub(crate) fn new(lifetime: &NodeLifetime) -> Self {
        let scoped = !lifetime.supervised && lifetime.starter.as_ref().is_some_and(|who| who.window);
        Self(scoped.then(|| watch::channel(0).0))
    }

    pub(crate) fn connected(&self, peer: &Peer) -> Option<Client> {
        let users = self.0.as_ref()?;
        if !matches!(peer, Peer::Command { resident: None, session: None }) {
            return None;
        }
        users.send_modify(|count| *count += 1);
        Some(Client(users.clone()))
    }

    pub(crate) fn follow(&self, node: &Arc<Node>) {
        let Some(users) = self.0.clone() else { return };
        let node = node.clone();
        fastctx_platform::lasting::spawn(move || finish(node.clone(), users.subscribe()));
    }
}

async fn finish(node: Arc<Node>, mut users: watch::Receiver<usize>) {
    // Give the initial IPC handshake time to finish. Once connected, a
    // window reload or a change of views needs only a short grace period.
    let mut grace = Duration::from_secs(45);
    loop {
        if *users.borrow_and_update() > 0 {
            grace = Duration::from_secs(8);
            if users.changed().await.is_err() {
                return;
            }
            continue;
        }
        if tokio::time::timeout(grace, users.changed()).await.is_ok() {
            continue;
        }
        if node.handoff.yielding() || fastctx_platform::disk::is_there(node.world.node_service()) {
            return;
        }
        // Non-Codex hosts may be finishing a turn without holding one of
        // the local connections counted above.
        if node.residents.everyone().any(|r| {
            r.removed.is_none() && r.now.as_ref().is_some_and(|n| n.turn.is_some() || n.activity == Activity::Busy)
        }) {
            continue;
        }
        if *users.borrow() == 0 {
            crate::handoff::close_editor(node);
            return;
        }
    }
}
