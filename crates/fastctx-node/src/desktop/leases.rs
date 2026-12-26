//! Session references live only while a turn is using one desktop. A
//! persistent preference never keeps a process, screenshot or input seat.

use super::{Service, routing};
use crate::{Node, placement};
use fastctx_net::{directory::View, link::Link, sign::PublicKey};
use fastctx_types::{
    MachineName, ResidentId,
    access::{HubAccount, HubId},
    desktop::{Issue, Operation},
};
use jiff::Timestamp;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Pair {
    account_opened: Timestamp,
    local_since: Timestamp,
    other_since: Timestamp,
    key: PublicKey,
}

impl Pair {
    pub(super) fn live(view: &View, scope: &HubAccount, other: &MachineName) -> Option<Self> {
        let account = view.account(&scope.account)?;
        let local = view.me()?;
        let peer = view.member(other)?;
        if account.locked
            || [local, peer]
                .iter()
                .any(|m| !m.online || m.managed || !m.kind.is_computer() || !placement::owned(Some(m), &scope.account))
        {
            return None;
        }
        Some(Self {
            account_opened: account.opened,
            local_since: local.since?,
            other_since: peer.since?,
            key: peer.key,
        })
    }
}

#[derive(Clone)]
pub(super) struct Grant {
    pub scope: HubAccount,
    pub pair: Pair,
    pub machine: MachineName,
    pub id: String,
    pub turn: String,
    idle: Arc<Semaphore>,
    revision: u32,
}

impl Grant {
    pub(super) fn live(&self, view: &View) -> bool {
        Pair::live(view, &self.scope, &self.machine).as_ref() == Some(&self.pair)
    }
}

pub(super) struct CallSlot {
    pub binding: Grant,
    pub previous: Option<Grant>,
    pub opening: bool,
    _busy: OwnedSemaphorePermit,
}

impl Service {
    pub(crate) fn revision(&self, id: &ResidentId) -> Option<u32> {
        self.grants.lock().get(id).map(|g| g.revision)
    }

    pub(super) fn current(&self, id: &ResidentId) -> Option<Grant> {
        self.grants.lock().get(id).cloned()
    }

    pub(super) fn take(&self, id: &ResidentId, key: &str) -> Option<Grant> {
        let mut held = self.grants.lock();
        if held.get(id).is_some_and(|g| g.id == key) { held.remove(id) } else { None }
    }

    /// Reserve before switching. Never queue an input behind another
    /// command, replay an input, or let a handle open a different target.
    pub(super) fn reserve(
        &self,
        id: &ResidentId,
        scope: HubAccount,
        machine: MachineName,
        pair: Pair,
        turn: String,
        list: bool,
    ) -> Result<CallSlot, Issue> {
        let mut held = self.grants.lock();
        let old = held.get(id);
        if old.is_some_and(|g| g.scope != scope) {
            return Err(Issue::Denied);
        }
        let same = old.filter(|g| g.machine == machine && g.pair == pair && g.turn == turn);
        if same.is_none() && !list {
            return Err(Issue::ObserveAgain);
        }
        let idle = old.map_or_else(|| Arc::new(Semaphore::new(1)), |g| g.idle.clone());
        let permit = idle.clone().try_acquire_owned().map_err(|_| Issue::Busy)?;
        if let Some(active) = same {
            return Ok(CallSlot { binding: active.clone(), previous: None, opening: false, _busy: permit });
        }
        let binding = Grant {
            scope,
            machine,
            pair,
            turn,
            idle,
            id: super::fresh().map_err(|_| Issue::Unavailable)?,
            revision: self.changes.fetch_add(1, std::sync::atomic::Ordering::Relaxed).wrapping_add(1),
        };
        let previous = held.insert(id.clone(), binding.clone());
        Ok(CallSlot { binding, previous, opening: true, _busy: permit })
    }

    pub(crate) fn directory(&self, node: &Node, hub: &HubId, link: &Link) {
        let view = link.view();
        let mut ended = Vec::new();
        self.grants.lock().retain(|id, g| {
            if &g.scope.hub != hub || g.live(&view) {
                return true;
            }
            ended.push(id.clone());
            false
        });
        for id in ended {
            node.residents.pending_changed(&id);
        }
        #[cfg(windows)]
        self.station.directory(hub, &view);
    }
}

/// Only retire this turn. A later turn may already be opening a fresh worker.
pub(crate) fn turn_ended(node: &Arc<Node>, id: &ResidentId, turn: &str) {
    if let Some(active) = node.desktop.current(id).filter(|g| g.turn == turn) {
        failed(node, id, &active);
    }
}

pub(crate) fn retire(node: &Arc<Node>, id: &ResidentId) {
    let grant = node.desktop.grants.lock().remove(id);
    if let Some(grant) = grant {
        node.residents.pending_changed(id);
        release_later(node, id, grant);
    }
}

pub(super) fn release_later(node: &Arc<Node>, id: &ResidentId, grant: Grant) {
    let (node, id) = (Arc::clone(node), id.clone());
    fastctx_platform::task::spawn(async move {
        // Only a release is safe to repeat. Each attempt is bound to the
        // same turn and cannot cancel a successor on that computer.
        for _ in 0..2 {
            let release = routing::send(&node, &id, &grant, Operation::Release { grant: grant.id.clone() });
            if matches!(
                tokio::time::timeout(std::time::Duration::from_secs(5), release).await,
                Ok(Ok(fastctx_types::desktop::Answer::Closed))
            ) {
                break;
            }
        }
    });
}

pub(super) fn failed(node: &Arc<Node>, id: &ResidentId, g: &Grant) {
    if let Some(removed) = node.desktop.take(id, &g.id) {
        node.residents.pending_changed(id);
        release_later(node, id, removed);
    }
}
