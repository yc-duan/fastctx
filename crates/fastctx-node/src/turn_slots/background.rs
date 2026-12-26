//! A background turn uses a real login slot but never jumps ahead of
//! waiting conversations or inserts a pretend resident into their queue.
use super::{Defaults, Node, hard, running, wake};
use fastctx_types::AgentName;
use std::{
    path::Path,
    sync::{Arc, Weak},
    time::Instant,
};

pub(crate) struct Reservation {
    node: Weak<Node>,
    key: String,
    result: Option<bool>,
}

pub(crate) fn reserve(node: &Arc<Node>, agent: &AgentName, dir: &Path) -> Option<Reservation> {
    let defaults = Defaults::of(node);
    let hard = hard(node, agent, dir, &defaults);
    let key = format!("{agent}-{}", crate::homes::key(dir));
    let mut slots = node.turn_slots.0.lock();
    let login = slots.entry(key.clone()).or_default();
    if let Some(limit) = login.limit(hard) {
        let mut busy = running(node, &key, &defaults, None);
        login.unqueued(&mut busy);
        login.prune(Instant::now(), &busy);
        if busy.len() + login.starting.len() + login.background + login.waiting.len() >= limit as usize {
            return None;
        }
    }
    login.background += 1;
    Some(Reservation { node: Arc::downgrade(node), key, result: None })
}

impl Reservation {
    pub(crate) fn reported(mut self, completed: bool, refused: bool) {
        if completed || refused {
            self.result = Some(completed);
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let Some(node) = self.node.upgrade() else { return };
        let defaults = (self.result == Some(false)).then(|| Defaults::of(&node));
        let mut slots = node.turn_slots.0.lock();
        let Some(login) = slots.get_mut(&self.key) else { return };
        if let Some(completed) = self.result {
            let count = defaults.as_ref().map_or(0, |d| running(&node, &self.key, d, None).len());
            login.feedback(&node, &self.key, count + login.background, !completed, completed, Instant::now());
        }
        login.background -= 1;
        let next = login.order().into_iter().next();
        if next.is_none() && login.found.is_none() && login.starting.is_empty() && login.background == 0 {
            slots.remove(&self.key);
        }
        drop(slots);
        if let Some(id) = next {
            wake(&node, vec![id]);
        }
    }
}
