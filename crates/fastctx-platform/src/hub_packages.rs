//! Coordination between a hub and either process that can automatically
//! restart it. The file carries no state: an exit releases it immediately.

use crate::{FileLock, sync::Mutex};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

const FILE: &str = "package-transfers.lock";
const MAXIMUM: Duration = Duration::from_secs(180);

/// One OS handle covers all transfers in this serving process, including
/// queued ones. A handoff reserves the same handle before restarting.
pub struct Transfers {
    path: PathBuf,
    active: Mutex<Weak<FileLock>>,
}

impl Transfers {
    pub fn new(directory: &Path) -> Self {
        Self { path: directory.join(FILE), active: Mutex::new(Weak::new()) }
    }

    pub fn begin(&self) -> io::Result<Option<Arc<FileLock>>> {
        let mut active = self.active.lock();
        if let Some(held) = active.upgrade() {
            return Ok(Some(held));
        }
        let Some(lock) = FileLock::try_acquire(&self.path)? else { return Ok(None) };
        let held = Arc::new(lock);
        *active = Arc::downgrade(&held);
        Ok(Some(held))
    }
}

/// An automatic restart prefers an idle interval. Continuous arrivals or
/// a stalled reader do not postpone an upgrade indefinitely. A manual stop
/// never waits for package traffic.
pub struct Restart {
    path: PathBuf,
    began: Instant,
    reserved: Option<FileLock>,
}

impl Restart {
    pub fn new(directory: &Path) -> Self {
        Self { path: directory.join(FILE), began: Instant::now(), reserved: None }
    }

    /// Keep this object alive through the switch. An older hub has no
    /// coordination file. Do not create one as a different service user.
    pub fn ready(&mut self) -> io::Result<bool> {
        if self.reserved.is_none() && self.path.try_exists()? {
            self.reserved = FileLock::try_acquire(&self.path)?;
            return Ok(self.reserved.is_some() || self.expired());
        }
        Ok(true)
    }

    pub fn expired(&self) -> bool {
        self.reserved.is_none() && self.began.elapsed() >= MAXIMUM
    }
}
