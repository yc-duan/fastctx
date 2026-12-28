//! One business handoff per immutable letter identity, shared by every hub.
//! Its receipt settles once the place its letter came at is acknowledged to
//! that hub (`fastctx_storage::receipts`); legacy files carry no such proof.

use fastctx_platform::sync::Mutex;
use fastctx_storage::{
    Database,
    receipts::{self, Key},
};
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Weak};
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

pub(super) const KEEP: Duration = Duration::from_secs(7 * 86400);
type Gates = HashMap<PathBuf, Weak<Gate>>;
static ACTIVE: LazyLock<Mutex<Gates>> = LazyLock::new(Default::default);

struct Gate {
    path: PathBuf,
    lock: Arc<AsyncMutex<()>>,
}

impl Drop for Gate {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock();
        if active.get(&self.path).is_some_and(|gate| std::ptr::eq(gate.as_ptr(), self)) {
            active.remove(&self.path);
        }
        if active.is_empty() {
            *active = HashMap::new();
        }
    }
}

pub(crate) struct Handoff {
    path: PathBuf,
    database: Database,
    key: Key,
    _held: OwnedMutexGuard<()>,
    _gate: Arc<Gate>,
}

pub(super) fn key(id: &str) -> Key {
    Key::new("letter-business", "", id)
}

impl Handoff {
    pub async fn begin(node: &crate::Node, identity: &super::Identity) -> Self {
        let path = node.world.path().join("letter-receipts").join(identity.id.as_str());
        let gate = {
            let mut active = ACTIVE.lock();
            match active.get(&path).and_then(Weak::upgrade) {
                Some(gate) => gate,
                None => {
                    let gate = Arc::new(Gate { path: path.clone(), lock: Arc::new(AsyncMutex::new(())) });
                    active.insert(path.clone(), Arc::downgrade(&gate));
                    gate
                }
            }
        };
        let held = gate.lock.clone().lock_owned().await;
        Self { path, database: node.database.clone(), key: key(identity.id.as_str()), _held: held, _gate: gate }
    }

    pub async fn finished(&self) -> io::Result<bool> {
        let key = self.key.clone();
        if self
            .database
            .read(move |connection| receipts::get(connection, &key))
            .await
            .map_err(io::Error::other)?
            .is_some()
        {
            return Ok(true);
        }
        let (database, path) = (self.database.clone(), self.path.clone());
        fastctx_platform::task::spawn_blocking(move || super::migrate::prepare(&database, &path))
            .await
            .map_err(io::Error::other)??;
        let key = self.key.clone();
        self.database
            .read(move |connection| receipts::get(connection, &key).map(|value| value.is_some()))
            .await
            .map_err(io::Error::other)
    }

    pub(crate) fn stamp(&self, received: Option<&receipts::Reference>) -> Stamp {
        Stamp { key: self.key.clone(), received: received.cloned() }
    }

    pub async fn finish(&self, received: Option<&receipts::Reference>) -> io::Result<()> {
        let stamp = self.stamp(received);
        self.database.write(stamp.bytes(), move |db| stamp.record(db)).await.map_err(io::Error::other)
    }
}

/// The business receipt, optionally installed together with the change
/// that accepts the letter. The handoff owner keeps its gate until commit.
pub(crate) struct Stamp {
    key: Key,
    received: Option<receipts::Reference>,
}

impl Stamp {
    pub(crate) fn bytes(&self) -> usize {
        self.key.bytes() + 8 + self.received.as_ref().map_or(0, |r| r.authority.len() + 16)
    }

    pub(crate) fn record(&self, db: &fastctx_storage::rusqlite::Connection) -> fastctx_storage::Result<()> {
        receipts::put(
            db,
            &self.key,
            b"accepted",
            KEEP,
            false,
            self.received.as_ref(),
            jiff::Timestamp::now().as_millisecond(),
        )
    }
}
