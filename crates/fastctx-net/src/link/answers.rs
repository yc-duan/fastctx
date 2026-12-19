//! The calls this machine is answering, each with what stops it: its caller
//! gave it up, the right it was made under was taken back, or the
//! connection it came on ended, so nobody is left to hear the answer. A
//! call is registered as it arrives, before its task starts, so a stop that
//! comes right behind it is never missed.

use fastctx_platform::sync::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use tokio::sync::watch;

use super::{CallOn, Inner};

/// The calls being answered, by the connection each came on and the number
/// it came under there.
#[derive(Default)]
pub(crate) struct Answers {
    calls: Mutex<HashMap<(CallOn, u64), Entry>>,
    serial: AtomicU64,
    /// Stops that came before their call was registered (it waited behind
    /// frames the node was still taking in): the call is stopped as it opens.
    early: Mutex<VecDeque<((CallOn, u64), String)>>,
}

/// How many stops ahead of their calls are kept.
const EARLY: usize = 1024;

struct Entry {
    serial: u64,
    reopenable: bool,
    stop: watch::Sender<Option<String>>,
}

/// A call while it is answered; dropping it takes it out of the register.
pub(crate) struct Answer {
    inner: Weak<Inner>,
    key: (CallOn, u64),
    serial: u64,
    stop: watch::Receiver<Option<String>>,
}

impl Answers {
    pub(super) fn pending_on(&self, on: &CallOn) -> bool {
        self.calls.lock().iter().any(|((came, _), entry)| came == on && !entry.reopenable)
    }

    /// Registers the call `id` that came on `on`.
    pub(crate) fn open(&self, inner: &Arc<Inner>, on: CallOn, id: u64) -> Answer {
        let serial = self.serial.fetch_add(1, Ordering::Relaxed);
        let key = (on, id);
        // The register and the stops ahead of their calls are taken in this
        // one order, calls first, by `open` and `stop` alike: a stop either
        // finds the call registered or leaves its mark before it is.
        let mut calls = self.calls.lock();
        let early = {
            let mut early = self.early.lock();
            early.iter().position(|(stopped, _)| *stopped == key).and_then(|at| early.remove(at)).map(|(_, why)| why)
        };
        let (stop, receiver) = watch::channel(early);
        calls.insert(key.clone(), Entry { serial, stop, reopenable: false });
        Answer { inner: Arc::downgrade(inner), key, serial, stop: receiver }
    }

    /// Stops the call `id` that came on `on`: now if it is answered, or as
    /// it opens if it has not been registered yet.
    pub(crate) fn stop(&self, on: &CallOn, id: u64, why: &str) {
        let key = (on.clone(), id);
        let calls = self.calls.lock();
        if let Some(entry) = calls.get(&key) {
            stop(entry, why);
            return;
        }
        let mut early = self.early.lock();
        if early.len() >= EARLY {
            early.pop_front();
        }
        early.push_back((key, why.to_string()));
    }

    /// Stops every call that came on `on`, which ended.
    pub(crate) fn stop_all(&self, on: &CallOn, why: &str) {
        for (_, entry) in self.calls.lock().iter().filter(|((came, _), _)| came == on) {
            stop(entry, why);
        }
    }
}

/// Tells a call why it stops, unless it was told already.
fn stop(entry: &Entry, why: &str) {
    entry.stop.send_if_modified(|stopped| {
        if stopped.is_some() {
            return false;
        }
        *stopped = Some(why.to_string());
        true
    });
}

impl Answer {
    /// Unknown calls are treated as in flight until the request has been decoded.
    pub(super) fn follows_link(&self, inner: &Inner) {
        if let Some(entry) = inner.answers.calls.lock().get_mut(&self.key)
            && entry.serial == self.serial
        {
            entry.reopenable = true;
        }
    }

    /// Why the call is to stop, once it is.
    pub(crate) fn stopped(&self) -> Option<String> {
        self.stop.borrow().clone()
    }

    /// Resolves once the call is to stop, with why.
    pub(crate) async fn stopping(&mut self) -> String {
        loop {
            if let Some(why) = self.stop.borrow_and_update().clone() {
                return why;
            }
            // Its entry was replaced by another call under the same number
            // on the same connection: nothing stops this one any more.
            if self.stop.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        let Some(inner) = self.inner.upgrade() else { return };
        let mut calls = inner.answers.calls.lock();
        if calls.get(&self.key).is_some_and(|entry| entry.serial == self.serial) {
            calls.remove(&self.key);
        }
    }
}
