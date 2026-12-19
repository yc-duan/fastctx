//! Locks that outlive a holder's panic.
//!
//! The standard library's `Mutex` and `RwLock` poison themselves when a
//! holder panics, and refuse every holder after it. Taken with an `expect`,
//! as they were throughout the World, one fault then stopped everything that
//! shares the lock until the process started anew: a search of a folder that
//! panicked while it kept its record left a machine unable to add, remove or
//! scan its agents' logins.
//!
//! The locks here are the standard ones, given to the next holder whatever
//! became of the last, as the ranked locks (`crate::doing`) and the
//! runtime's are. What a panic left behind the lock is the next holder's to
//! use: a holder changes what it guards in one step, or builds the new value
//! aside and puts it in whole. The panic itself is logged where it happens;
//! here each lock found left so is counted (`left`).
//!
//! `Condvar` waits on these locks the same way. The guards are the standard
//! library's own.

// The World's locks are made of the standard library's.
#![allow(clippy::disallowed_types)]

use std::fmt;
use std::panic::Location;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, TryLockError};
use std::time::Duration;

pub use std::sync::{MutexGuard, RwLockReadGuard, RwLockWriteGuard, WaitTimeoutResult};

/// Locks found left by a holder that panicked, since the process started.
static LEFT: AtomicU64 = AtomicU64::new(0);

/// How many times a lock was found left by a holder that panicked.
pub fn left() -> u64 {
    LEFT.load(Ordering::Relaxed)
}

/// Counts a lock found left by a holder that panicked.
fn found_left() {
    LEFT.fetch_add(1, Ordering::Relaxed);
    crate::conduct::stir();
}

/// The name of the file that takes a lock, for a drill to choose where a
/// holder panics (`crate::lab::panic_at`).
fn taker(at: &Location<'_>) -> String {
    at.file().rsplit(['/', '\\']).next().unwrap_or_default().to_string()
}

/// A mutual exclusion lock, as `std::sync::Mutex` is, that the next holder
/// takes even when the last one panicked.
pub struct Mutex<T: ?Sized>(std::sync::Mutex<T>);

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self(std::sync::Mutex::new(value))
    }

    /// What the lock guards, the lock itself let go.
    pub fn into_inner(self) -> T {
        self.0.into_inner().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: ?Sized> Mutex<T> {
    /// Blocks this thread until the lock is taken.
    #[track_caller]
    pub fn lock(&self) -> MutexGuard<'_, T> {
        let guard = self.lock_spared();
        let at = Location::caller();
        crate::lab::panic_at("held", || taker(at));
        guard
    }

    /// For a lock whose holder can be on the disk. A contended waiter on
    /// the work runtime hands off its other tasks before parking. Keep the
    /// ordinary fast path for in-memory locks, including the runtime's own
    /// measurements.
    #[track_caller]
    pub fn lock_for_io(&self) -> MutexGuard<'_, T> {
        let guard =
            self.try_lock().unwrap_or_else(|| crate::roles::in_place("waiting for file access", || self.lock_spared()));
        let at = Location::caller();
        crate::lab::panic_at("held", || taker(at));
        guard
    }

    /// Takes the lock as `lock` does, but is never where a drill makes its
    /// holder panic (`crate::lab::panic_at`): for the registry of waits and
    /// holds (`crate::doing`), which a panic there would leave telling of a
    /// wait long over as stuck, and for code the system calls, where a panic
    /// cannot unwind and ends the process.
    pub fn lock_spared(&self) -> MutexGuard<'_, T> {
        match self.0.lock() {
            Ok(guard) => guard,
            Err(left) => {
                self.0.clear_poison();
                found_left();
                left.into_inner()
            }
        }
    }

    /// The lock, if no one holds it now.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        match self.0.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(left)) => {
                self.0.clear_poison();
                found_left();
                Some(left.into_inner())
            }
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// What the lock guards, from the only reference to the lock.
    pub fn get_mut(&mut self) -> &mut T {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: Default> Default for Mutex<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> From<T> for Mutex<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for Mutex<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A lock of many readers or one writer, as `std::sync::RwLock` is, that the
/// next holder takes even when a writer panicked.
pub struct RwLock<T: ?Sized>(std::sync::RwLock<T>);

impl<T> RwLock<T> {
    pub const fn new(value: T) -> Self {
        Self(std::sync::RwLock::new(value))
    }

    /// What the lock guards, the lock itself let go.
    pub fn into_inner(self) -> T {
        self.0.into_inner().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: ?Sized> RwLock<T> {
    /// Blocks this thread until the lock is taken for reading.
    pub fn read(&self) -> RwLockReadGuard<'_, T> {
        match self.0.read() {
            Ok(guard) => guard,
            Err(left) => {
                self.0.clear_poison();
                found_left();
                left.into_inner()
            }
        }
    }

    /// Blocks this thread until the lock is taken for writing.
    #[track_caller]
    pub fn write(&self) -> RwLockWriteGuard<'_, T> {
        let guard = match self.0.write() {
            Ok(guard) => guard,
            Err(left) => {
                self.0.clear_poison();
                found_left();
                left.into_inner()
            }
        };
        let at = Location::caller();
        crate::lab::panic_at("held", || taker(at));
        guard
    }

    /// The lock for reading, if no writer holds it now.
    pub fn try_read(&self) -> Option<RwLockReadGuard<'_, T>> {
        match self.0.try_read() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(left)) => {
                self.0.clear_poison();
                found_left();
                Some(left.into_inner())
            }
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// The lock for writing, if no one holds it now.
    pub fn try_write(&self) -> Option<RwLockWriteGuard<'_, T>> {
        match self.0.try_write() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(left)) => {
                self.0.clear_poison();
                found_left();
                Some(left.into_inner())
            }
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// What the lock guards, from the only reference to the lock.
    pub fn get_mut(&mut self) -> &mut T {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: Default> Default for RwLock<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> From<T> for RwLock<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for RwLock<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A condition to wait for under a `Mutex` of this module, as
/// `std::sync::Condvar` is. A waiter woken after another holder panicked
/// takes the lock like any next holder; the lock counts it when next taken.
#[derive(Debug, Default)]
pub struct Condvar(std::sync::Condvar);

impl Condvar {
    pub const fn new() -> Self {
        Self(std::sync::Condvar::new())
    }

    /// Gives the lock back and waits to be notified, then holds it again.
    pub fn wait<'a, T>(&self, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
        self.0.wait(guard).unwrap_or_else(PoisonError::into_inner)
    }

    /// As `wait`, again while `condition` holds of what the lock guards.
    pub fn wait_while<'a, T, F>(&self, guard: MutexGuard<'a, T>, condition: F) -> MutexGuard<'a, T>
    where
        F: FnMut(&mut T) -> bool,
    {
        self.0.wait_while(guard, condition).unwrap_or_else(PoisonError::into_inner)
    }

    /// As `wait`, for `most` at the longest; the result says whether the
    /// time ran out.
    pub fn wait_timeout<'a, T>(
        &self,
        guard: MutexGuard<'a, T>,
        most: Duration,
    ) -> (MutexGuard<'a, T>, WaitTimeoutResult) {
        self.0.wait_timeout(guard, most).unwrap_or_else(PoisonError::into_inner)
    }

    /// As `wait_while`, for `most` at the longest.
    pub fn wait_timeout_while<'a, T, F>(
        &self,
        guard: MutexGuard<'a, T>,
        most: Duration,
        condition: F,
    ) -> (MutexGuard<'a, T>, WaitTimeoutResult)
    where
        F: FnMut(&mut T) -> bool,
    {
        self.0.wait_timeout_while(guard, most, condition).unwrap_or_else(PoisonError::into_inner)
    }

    pub fn notify_one(&self) {
        self.0.notify_one();
    }

    pub fn notify_all(&self) {
        self.0.notify_all();
    }
}
