//! Coalesce identical requests. A newer directory always invalidates a
//! running publication, even if its final topic was already on the wire.

use fastctx_platform::sync::Mutex;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, watch};

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Need {
    #[default]
    None,
    Check,
    Verify,
    Refresh,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Ready {
    pub version: Option<u64>,
}

#[derive(Default)]
struct Scope {
    serial: u64,
    notified: bool,
    need: Need,
    ready: Option<Ready>,
    after: Option<Instant>,
    checked: Option<Instant>,
    failures: u8,
    priority: bool,
    announced: Option<u64>,
    waiting: BTreeSet<fastctx_types::ResidentId>,
}

impl Scope {
    fn refresh(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.need = Need::Refresh;
        self.ready = None;
        self.announced = None;
        self.after = None;
        self.failures = 0;
    }
}

#[derive(Clone)]
pub(super) struct Job {
    pub key: String,
    pub serial: u64,
    pub need: Need,
    pub prior: Option<Ready>,
    pub announced: Option<u64>,
}

#[derive(Default)]
pub(in crate::memories) struct Copies {
    scopes: Mutex<BTreeMap<String, Scope>>,
    wake: Notify,
    done: watch::Sender<u64>,
}

impl Copies {
    /// A reconnect uses one account inventory, not one directory download
    /// per project. A live hint always takes precedence over this snapshot.
    pub fn initial(&self, key: &str, known: Option<u64>) {
        let mut scopes = self.scopes.lock();
        let scope = scopes.entry(key.to_owned()).or_insert_with(|| {
            let mut item = Scope::default();
            item.refresh();
            item
        });
        if !scope.notified && scope.checked.is_none() {
            scope.announced = known;
        }
    }

    /// Reissue a directory only to a conversation that was actually waiting.
    pub fn advertise(&self, key: &str, id: &fastctx_types::ResidentId) -> bool {
        let mut scopes = self.scopes.lock();
        let Some(scope) = scopes.get_mut(key) else { return false };
        if scope.ready.is_some() {
            return true;
        }
        scope.waiting.insert(id.clone());
        false
    }
    pub fn take_waiting(&self, key: &str) -> BTreeSet<fastctx_types::ResidentId> {
        let mut scopes = self.scopes.lock();
        scopes.get_mut(key).filter(|s| s.ready.is_some()).map(|s| std::mem::take(&mut s.waiting)).unwrap_or_default()
    }

    pub(in crate::memories) fn want(&self, key: &str) {
        let mut scopes = self.scopes.lock();
        let scope = scopes.entry(key.to_owned()).or_insert_with(|| {
            let mut item = Scope::default();
            item.refresh();
            item
        });
        if scope.ready.is_none() {
            scope.priority = true;
            self.wake.notify_one();
        }
    }

    pub(in crate::memories) fn changed(&self, key: Option<&str>, runner: bool) {
        let mut scopes = self.scopes.lock();
        if let Some(key) = key {
            if runner {
                scopes.entry(key.to_owned()).or_default();
            }
            let Some(scope) = scopes.get_mut(key) else { return };
            scope.notified = true;
            let earliest = scope.after.filter(|_| scope.need == Need::Refresh && scope.failures == 0);
            scope.refresh();
            // A burst of writes needs one settled directory. The first
            // notification fixes the deadline, so new ones cannot starve it.
            let ms = fastctx_net::sign::random::<1>().map_or(250, |n| 150 + u64::from(n[0]));
            scope.after = Some(earliest.unwrap_or_else(|| Instant::now() + Duration::from_millis(ms)));
        } else {
            for scope in scopes.values_mut() {
                scope.refresh();
            }
        }
        self.wake.notify_one();
    }

    pub(super) fn check(&self, thorough: bool, path: Option<&str>) {
        let mut scopes = self.scopes.lock();
        for (key, scope) in scopes.iter_mut() {
            if path.is_some_and(|k| k != key) {
                continue;
            }
            if scope.ready.is_none() {
                continue;
            }
            let direct = path.is_some();
            scope.need = scope.need.max(if thorough { Need::Verify } else { Need::Check });
            if direct || thorough {
                scope.after = None;
                scope.priority |= direct;
            } else if scope.after.is_none() {
                scope.after = scope.checked.map(|at| at + Duration::from_secs(10));
            }
        }
        self.wake.notify_one();
    }

    pub(super) fn ready(&self, key: &str) -> Option<Ready> {
        self.scopes.lock().get(key)?.ready
    }

    pub(super) fn valid(&self, job: &Job) -> bool {
        self.scopes.lock().get(&job.key).is_some_and(|scope| scope.serial == job.serial)
    }

    fn pop(&self) -> Result<Job, Option<Duration>> {
        let now = Instant::now();
        let mut scopes = self.scopes.lock();
        let mut until = None;
        for scope in scopes.values_mut() {
            if let Some(after) = scope.after.filter(|at| *at > now) {
                let gap = after - now;
                until = Some(until.map_or(gap, |d: Duration| d.min(gap)));
            }
        }
        let Some((key, scope)) = scopes
            .iter_mut()
            .filter(|(_, s)| s.need != Need::None && s.after.is_none_or(|at| at <= now))
            .min_by_key(|(_, s)| (!s.priority, s.checked))
        else {
            return Err(until);
        };
        scope.priority = false;
        scope.after = None;
        Ok(Job {
            key: key.clone(),
            serial: scope.serial,
            prior: scope.ready,
            announced: scope.announced.take(),
            need: std::mem::take(&mut scope.need),
        })
    }

    pub(super) async fn next(&self) -> Job {
        loop {
            match self.pop() {
                Ok(job) => return job,
                Err(None) => self.wake.notified().await,
                Err(Some(delay)) => {
                    let _ = tokio::time::timeout(delay.min(Duration::from_secs(3600)), self.wake.notified()).await;
                }
            }
        }
    }

    pub(super) fn finish(&self, job: &Job, ready: Option<Ready>) -> bool {
        let mut scopes = self.scopes.lock();
        let Some(scope) = scopes.get_mut(&job.key).filter(|s| s.serial == job.serial) else { return false };
        scope.checked = Some(Instant::now());
        scope.ready = ready;
        if ready.is_some() {
            scope.failures = 0;
        } else {
            scope.need = Need::Refresh;
            scope.failures = (scope.failures + 1).min(6);
            scope.after = Some(Instant::now() + Duration::from_secs(1 << (scope.failures - 1)));
        }
        drop(scopes);
        self.done.send_modify(|n| *n = n.wrapping_add(1));
        ready.is_some() && job.prior.is_none()
    }

    pub(super) fn forget(&self, key: &str) {
        self.scopes.lock().remove(key);
        self.done.send_modify(|n| *n = n.wrapping_add(1));
    }

    pub(super) fn changes(&self) -> watch::Receiver<u64> {
        self.done.subscribe()
    }
}
