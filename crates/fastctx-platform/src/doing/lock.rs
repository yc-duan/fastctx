//! Tokio's mutex and read-write lock, each knowing its place in the order of
//! locks and telling the registry who waits for it and who holds it.

use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::sync::Arc;
use std::time::Duration;

use super::Rank;
use super::registry::{self, Hold, Wait};
use crate::readings::Timing;

/// A tokio lock is held across awaits: it keeps one kind of work to one
/// task at a time, so it is never one over many units held briefly
/// (`super::sync`); how long it is held is timed all the same.
struct Identity {
    id: u64,
    rank: Rank,
    name: &'static str,
    subject: Arc<str>,
    held: &'static Timing,
}

impl Identity {
    fn new(rank: Rank, name: &'static str, subject: Arc<str>) -> Self {
        Self { id: registry::next(), rank, name, subject, held: registry::holds(name) }
    }

    /// The lock, taken at `at` in the code: a task that said nothing it does
    /// is told by where it took it.
    fn lock_at(&self, at: Option<&'static Location<'static>>) -> registry::Lock<'_> {
        registry::Lock {
            id: self.id,
            rank: self.rank,
            name: self.name,
            subject: &self.subject,
            held: self.held,
            shared: false,
            at,
        }
    }
}

/// A mutex of a place in the order of locks: `name` says which lock it is,
/// `subject` whose, as in `speaking(claude-26bf)`.
pub struct Mutex<T: ?Sized> {
    identity: Identity,
    inner: Arc<tokio::sync::Mutex<T>>,
}

impl<T> Mutex<T> {
    pub fn new(rank: Rank, name: &'static str, subject: impl Into<Arc<str>>, value: T) -> Self {
        Self { identity: Identity::new(rank, name, subject.into()), inner: Arc::new(tokio::sync::Mutex::new(value)) }
    }
}

impl<T: ?Sized> Mutex<T> {
    #[track_caller]
    pub fn lock(&self) -> impl Future<Output = MutexGuard<'_, T>> + '_ {
        self.lock_at(Location::caller())
    }

    /// As `lock`, taken at `at` in the code: what takes it for its caller
    /// names where it was asked for.
    pub async fn lock_at(&self, at: &'static Location<'static>) -> MutexGuard<'_, T> {
        let wait = Wait::begin(self.identity.lock_at(Some(at)), true);
        let guard = self.inner.lock().await;
        MutexGuard { guard, _hold: wait.held() }
    }

    /// As `lock`, waiting at most `within`.
    #[track_caller]
    pub fn lock_within(&self, within: Duration) -> impl Future<Output = Result<MutexGuard<'_, T>, Busy>> + '_ {
        self.lock_within_at(within, Location::caller())
    }

    /// As `lock_within`, taken at `at` in the code.
    pub async fn lock_within_at(
        &self,
        within: Duration,
        at: &'static Location<'static>,
    ) -> Result<MutexGuard<'_, T>, Busy> {
        tokio::time::timeout(within, self.lock_at(at))
            .await
            .map_err(|_| Busy { doing: registry::keeping(self.identity.id).filter(|label| super::said(label)) })
    }

    #[track_caller]
    pub fn try_lock(&self) -> Result<MutexGuard<'_, T>, tokio::sync::TryLockError> {
        let guard = self.inner.try_lock()?;
        Ok(MutexGuard { guard, _hold: registry::taken(self.identity.lock_at(Some(Location::caller())), true) })
    }

    /// As `try_lock`, held by a guard that owns its share of the mutex.
    #[track_caller]
    pub fn try_lock_owned(&self) -> Result<OwnedMutexGuard<T>, tokio::sync::TryLockError> {
        let guard = self.inner.clone().try_lock_owned()?;
        Ok(OwnedMutexGuard { guard, _hold: registry::taken(self.identity.lock_at(Some(Location::caller())), true) })
    }

    /// As `lock`, held by a guard that owns its share of the mutex, so it
    /// can outlive the borrow it was taken from.
    #[track_caller]
    pub fn lock_owned(&self) -> impl Future<Output = OwnedMutexGuard<T>> + '_ {
        let at = Location::caller();
        async move {
            let wait = Wait::begin(self.identity.lock_at(Some(at)), true);
            let guard = self.inner.clone().lock_owned().await;
            OwnedMutexGuard { guard, _hold: wait.held() }
        }
    }
}

pub struct MutexGuard<'a, T: ?Sized> {
    guard: tokio::sync::MutexGuard<'a, T>,
    _hold: Hold,
}

impl<T: ?Sized> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T: ?Sized> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

pub struct OwnedMutexGuard<T: ?Sized> {
    guard: tokio::sync::OwnedMutexGuard<T>,
    _hold: Hold,
}

impl<T: ?Sized> OwnedMutexGuard<T> {
    /// Attributes this owned guard to the task it was moved into, so waits
    /// and lock-order diagnostics follow the task doing the protected work.
    pub fn adopt(&self) {
        self._hold.adopt();
    }
}

impl<T: ?Sized> Deref for OwnedMutexGuard<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T: ?Sized> DerefMut for OwnedMutexGuard<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

/// A read-write lock of a place in the order of locks. Tokio's is fair: once
/// a writer waits, readers that come after it wait for it too.
pub struct RwLock<T: ?Sized> {
    identity: Identity,
    inner: Arc<tokio::sync::RwLock<T>>,
}

impl<T> RwLock<T> {
    pub fn new(rank: Rank, name: &'static str, subject: impl Into<Arc<str>>, value: T) -> Self {
        Self { identity: Identity::new(rank, name, subject.into()), inner: Arc::new(tokio::sync::RwLock::new(value)) }
    }
}

impl<T: ?Sized> RwLock<T> {
    #[track_caller]
    pub fn read(&self) -> impl Future<Output = RwLockReadGuard<'_, T>> + '_ {
        self.read_at(Location::caller())
    }

    /// As `read`, taken at `at` in the code: what takes it for its caller
    /// names where it was asked for.
    pub async fn read_at(&self, at: &'static Location<'static>) -> RwLockReadGuard<'_, T> {
        let wait = Wait::begin(self.identity.lock_at(Some(at)), false);
        let guard = self.inner.read().await;
        RwLockReadGuard { guard, _hold: wait.held() }
    }

    #[track_caller]
    pub fn write(&self) -> impl Future<Output = RwLockWriteGuard<'_, T>> + '_ {
        self.write_at(Location::caller())
    }

    /// As `write`, taken at `at` in the code.
    pub async fn write_at(&self, at: &'static Location<'static>) -> RwLockWriteGuard<'_, T> {
        let wait = Wait::begin(self.identity.lock_at(Some(at)), true);
        let guard = self.inner.write().await;
        RwLockWriteGuard { guard, _hold: wait.held() }
    }

    /// As `read`, held by a guard that owns its share of the lock.
    #[track_caller]
    pub fn read_owned(&self) -> impl Future<Output = OwnedRwLockReadGuard<T>> + '_ {
        self.read_owned_at(Location::caller())
    }

    /// As `read_owned`, taken at `at` in the code.
    pub async fn read_owned_at(&self, at: &'static Location<'static>) -> OwnedRwLockReadGuard<T> {
        let wait = Wait::begin(self.identity.lock_at(Some(at)), false);
        let guard = self.inner.clone().read_owned().await;
        OwnedRwLockReadGuard { _guard: guard, _hold: wait.held() }
    }

    /// As `write`, held by a guard that owns its share of the lock.
    #[track_caller]
    pub fn write_owned(&self) -> impl Future<Output = OwnedRwLockWriteGuard<T>> + '_ {
        self.write_owned_at(Location::caller())
    }

    /// As `write_owned`, taken at `at` in the code.
    pub async fn write_owned_at(&self, at: &'static Location<'static>) -> OwnedRwLockWriteGuard<T> {
        let wait = Wait::begin(self.identity.lock_at(Some(at)), true);
        let guard = self.inner.clone().write_owned().await;
        OwnedRwLockWriteGuard { _guard: guard, _hold: wait.held() }
    }

    /// As `read`, waiting at most `within`.
    #[track_caller]
    pub fn read_within(&self, within: Duration) -> impl Future<Output = Result<RwLockReadGuard<'_, T>, Busy>> + '_ {
        self.read_within_at(within, Location::caller())
    }

    /// As `read_within`, taken at `at` in the code.
    pub async fn read_within_at(
        &self,
        within: Duration,
        at: &'static Location<'static>,
    ) -> Result<RwLockReadGuard<'_, T>, Busy> {
        tokio::time::timeout(within, self.read_at(at)).await.map_err(|_| self.busy())
    }

    /// As `write`, waiting at most `within`.
    #[track_caller]
    pub fn write_within(&self, within: Duration) -> impl Future<Output = Result<RwLockWriteGuard<'_, T>, Busy>> + '_ {
        self.write_within_at(within, Location::caller())
    }

    /// As `write_within`, taken at `at` in the code.
    pub async fn write_within_at(
        &self,
        within: Duration,
        at: &'static Location<'static>,
    ) -> Result<RwLockWriteGuard<'_, T>, Busy> {
        tokio::time::timeout(within, self.write_at(at)).await.map_err(|_| self.busy())
    }

    fn busy(&self) -> Busy {
        Busy { doing: registry::keeping(self.identity.id).filter(|label| super::said(label)) }
    }

    #[track_caller]
    pub fn try_write(&self) -> Result<RwLockWriteGuard<'_, T>, tokio::sync::TryLockError> {
        let guard = self.inner.try_write()?;
        Ok(RwLockWriteGuard { guard, _hold: registry::taken(self.identity.lock_at(Some(Location::caller())), true) })
    }

    /// Whether a writer holds it or waits for it: what reads it at length
    /// gives way then. Takes nothing.
    pub fn writer_waits(&self) -> bool {
        self.inner.try_read().is_err()
    }

    /// Reads at once, or not at all: not while it is held to write or a
    /// writer waits for it.
    #[track_caller]
    pub fn try_read(&self) -> Result<RwLockReadGuard<'_, T>, tokio::sync::TryLockError> {
        let guard = self.inner.try_read()?;
        Ok(RwLockReadGuard { guard, _hold: registry::taken(self.identity.lock_at(Some(Location::caller())), false) })
    }

    /// As `try_read`, held by a guard that owns its share of the lock.
    #[track_caller]
    pub fn try_read_owned(&self) -> Result<OwnedRwLockReadGuard<T>, tokio::sync::TryLockError> {
        let guard = self.inner.clone().try_read_owned()?;
        Ok(OwnedRwLockReadGuard {
            _guard: guard,
            _hold: registry::taken(self.identity.lock_at(Some(Location::caller())), false),
        })
    }
}

/// A lock not taken in the time it was waited for.
#[derive(Clone, Debug)]
pub struct Busy {
    /// What the task keeping it was doing then, as it said (`super::doing`).
    pub doing: Option<Arc<str>>,
}

/// A share of a read-write lock held to read, owning its share of the lock.
pub struct OwnedRwLockReadGuard<T: ?Sized> {
    _guard: tokio::sync::OwnedRwLockReadGuard<T>,
    _hold: Hold,
}

/// A read-write lock held alone, owning its share of the lock.
pub struct OwnedRwLockWriteGuard<T: ?Sized> {
    _guard: tokio::sync::OwnedRwLockWriteGuard<T>,
    _hold: Hold,
}

pub struct RwLockReadGuard<'a, T: ?Sized> {
    guard: tokio::sync::RwLockReadGuard<'a, T>,
    _hold: Hold,
}

impl<T: ?Sized> Deref for RwLockReadGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

pub struct RwLockWriteGuard<'a, T: ?Sized> {
    guard: tokio::sync::RwLockWriteGuard<'a, T>,
    _hold: Hold,
}

impl<T: ?Sized> Deref for RwLockWriteGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T: ?Sized> DerefMut for RwLockWriteGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}
