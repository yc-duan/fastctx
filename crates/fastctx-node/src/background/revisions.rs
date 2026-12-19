//! Each plan revision occupies at most one place, including while it is
//! running or backing off. A directory refresh can list that same work again.

use fastctx_types::account_records::{Metadata, Watched};
use jiff::Timestamp;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use tokio::time::Instant;

const DELAYS: [u64; 3] = [15, 90, 600];

#[derive(Default)]
pub(super) struct Queue {
    order: BTreeSet<(Instant, String)>,
    latest: BTreeMap<String, Revision>,
    active: Option<Active>,
}

struct Active {
    key: String,
    version: u64,
    refreshed: bool,
}

pub(super) struct Revision {
    pub head: Metadata,
    due: Instant,
    failures: usize,
}

impl Queue {
    fn retain(&mut self, pending: &BTreeSet<&String>) {
        self.latest.retain(|key, _| pending.contains(key));
        self.order.retain(|(_, key)| pending.contains(key));
    }

    fn covers(&mut self, head: &Metadata) -> bool {
        if let Some(active) = &mut self.active
            && active.key == head.key
            && active.version >= head.version
        {
            active.refreshed |= active.version == head.version;
            return true;
        }
        self.latest.get(&head.key).is_some_and(|r| r.head.version >= head.version)
    }

    fn remove(&mut self, key: &str) {
        if let Some(old) = self.latest.remove(key) {
            self.order.remove(&(old.due, old.head.key));
        }
    }

    pub fn take(&mut self, event: Watched, since: Timestamp, drawings: &mut Self) {
        let entries = match event {
            Watched::Current { entries } => {
                let retained = entries.iter().map(|e| &e.key).collect();
                self.retain(&retained);
                drawings.retain(&retained);
                entries
            }
            Watched::Changed { metadata } => vec![metadata],
            Watched::Reload => return,
        };
        for head in entries {
            if self.covers(&head) || drawings.covers(&head) {
                continue;
            }
            self.remove(&head.key);
            drawings.remove(&head.key);
            if !head.deleted && head.at >= since {
                self.insert(Revision { head, due: Instant::now() + Duration::from_millis(1200), failures: 0 });
            }
        }
    }

    fn insert(&mut self, item: Revision) {
        self.order.insert((item.due, item.head.key.clone()));
        self.latest.insert(item.head.key.clone(), item);
    }

    pub fn draw(&mut self, head: Metadata) {
        if !self.covers(&head) {
            self.remove(&head.key);
            self.insert(Revision { head, due: Instant::now(), failures: 0 });
        }
    }

    pub fn due(&self) -> Option<Instant> {
        if self.active.is_some() {
            return None;
        }
        self.order.first().map(|entry| entry.0)
    }

    pub fn pop(&mut self) -> Option<Revision> {
        let (_, key) = self.order.pop_first()?;
        let item = self.latest.remove(&key)?;
        self.active = Some(Active { key, version: item.head.version, refreshed: false });
        Some(item)
    }

    /// Access may have been restored while the old turn was stopping.
    pub fn finish(&mut self) -> bool {
        self.active.take().is_some_and(|item| item.refreshed)
    }

    /// Recheck a source that became available again while the turn
    /// stopped, without granting another set of attempts.
    pub fn recheck(&mut self, mut item: Revision) {
        if !self.latest.contains_key(&item.head.key) {
            item.due = Instant::now() + Duration::from_millis(1200);
            self.insert(item);
        }
    }

    pub fn retry(&mut self, mut item: Revision) -> bool {
        if self.latest.contains_key(&item.head.key) {
            return false;
        }
        if let Some(seconds) = DELAYS.get(item.failures) {
            item.due = Instant::now() + Duration::from_secs(*seconds);
            item.failures += 1;
            self.insert(item);
            true
        } else {
            // Keep the revision off the timer until a new save, assignment
            // or connection. A listing refresh must not renew the budget.
            self.latest.insert(item.head.key.clone(), item);
            false
        }
    }
}
