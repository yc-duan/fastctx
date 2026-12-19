//! Asset work is admitted before taking a blocking thread. Catalogs and
//! bulk transfers have narrower limits so a reconnect cannot take all the
//! places for a member or the hub. The permit travels with the actual work.

use fastctx_platform::{readings, sync::Mutex};
use fastctx_types::{MachineName, assets::Request};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Single,
    Catalog,
    Transfer,
}

impl Kind {
    pub(crate) fn of(request: &Request) -> Self {
        use Request::*;
        match request {
            Open { .. }
            | Holdings { .. }
            | Cursors { .. }
            | Streams { .. }
            | Changes { .. }
            | Tops { .. }
            | Report { .. }
            | SyncStatus { .. }
            | Permits { .. } => Self::Catalog,
            Frames { .. }
            | TakeMany { .. }
            | Take { .. }
            | Put { .. }
            | Get { .. }
            | Older { .. }
            | Window { .. }
            | HandBack { .. }
            | Succession { .. } => Self::Transfer,
            Answer { .. }
            | Describe { .. }
            | Cleared { .. }
            | Epoch { .. }
            | Takeover { .. }
            | Stage { .. }
            | Challenge { .. }
            | Proof { .. }
            | Begin { .. }
            | Stirred { .. }
            | Vouch { .. } => Self::Single,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Catalog => "catalog",
            Self::Transfer => "transfer",
        }
    }
}

/// How long a request on the control connection waits its turn before its
/// asker is told to ask again: less than an asker waits for its answer.
const WAITS: Duration = Duration::from_secs(40);
/// Members whose turns are kept track of before those with nothing asked
/// are forgotten.
const KEPT: usize = 4096;

struct Budget {
    all: Arc<Semaphore>,
    bulk: Arc<Semaphore>,
    catalogs: Arc<Semaphore>,
}

impl Budget {
    fn new(total: usize, bulk: usize, catalogs: usize) -> Self {
        let capacity = |count| Arc::new(Semaphore::new(count));
        Self { all: capacity(total), bulk: capacity(bulk), catalogs: capacity(catalogs) }
    }
}

pub(crate) struct Work {
    hub: Budget,
    each: Mutex<HashMap<MachineName, Arc<Budget>>>,
}

impl Default for Work {
    fn default() -> Self {
        // The former fixed ceiling of 48 allowed many more busy workers
        // than a small hub could schedule during a reconnect (2026-12-16).
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        let memory = fastctx_platform::memory::physical().unwrap_or(2 << 30);
        let total = (cores.saturating_mul(4)).clamp(8, 48).min((memory / (96 << 20)).max(6) as usize);
        let bulk = total * 2 / 3;
        let catalogs = cores.clamp(1, 8).min(bulk / 2);
        Self { hub: Budget::new(total, bulk, catalogs), each: Mutex::default() }
    }
}

/// A pair of permits, first the member's and then the hub's.
type Pair = (OwnedSemaphorePermit, OwnedSemaphorePermit);

pub(crate) struct Turn {
    _member: Arc<Budget>,
    _all: Pair,
    _bulk: Option<Pair>,
    _catalog: Option<Pair>,
    kind: Kind,
    admitted: Instant,
}

impl Turn {
    pub(crate) fn began(&self) {
        readings::timing_of("hub.assets.thread", self.kind.label()).record(self.admitted.elapsed());
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        readings::timing_of("hub.assets.held", self.kind.label()).record(self.admitted.elapsed());
    }
}

async fn pair(member: &Arc<Semaphore>, hub: &Arc<Semaphore>) -> Pair {
    let first = member.clone().acquire_owned().await.expect("never closed");
    let second = hub.clone().acquire_owned().await.expect("never closed");
    (first, second)
}

impl Work {
    fn of(&self, member: &MachineName) -> Arc<Budget> {
        let mut each = self.each.lock();
        if each.len() >= KEPT {
            each.retain(|_, one| Arc::strong_count(one) > 1);
        }
        each.entry(member.clone()).or_insert_with(|| Arc::new(Budget::new(6, 4, 1))).clone()
    }

    pub(crate) async fn wait(&self, member: &MachineName, kind: Kind) -> Turn {
        let asked = Instant::now();
        let device = self.of(member);
        let catalog = if kind == Kind::Catalog { Some(pair(&device.catalogs, &self.hub.catalogs).await) } else { None };
        let bulk = if kind == Kind::Single { None } else { Some(pair(&device.bulk, &self.hub.bulk).await) };
        let all = pair(&device.all, &self.hub.all).await;
        readings::timing_of("hub.assets.wait", kind.label()).record(asked.elapsed());
        Turn { _member: device, _all: all, _bulk: bulk, _catalog: catalog, kind, admitted: Instant::now() }
    }

    /// `member`'s turn, within the wait and by `by` at the latest, or why
    /// none came in time.
    pub(crate) async fn turn_by(
        &self,
        member: &MachineName,
        kind: Kind,
        by: std::time::Instant,
    ) -> Result<Turn, String> {
        let latest = by.min(std::time::Instant::now() + WAITS);
        if std::time::Instant::now() >= latest {
            return Err("the hub has as much asset work as it takes at once; ask again shortly".to_string());
        }
        tokio::time::timeout_at(latest.into(), self.wait(member, kind))
            .await
            .map_err(|_| "the hub has as much asset work as it takes at once; ask again shortly".to_string())
    }
}
