//! Diagnostic reads share one short deadline across independent registries.

use crate::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Waits on a blocking worker until the common deadline. A registry whose
/// last holder panicked is read like any other: its state can explain the
/// failed owner.
pub fn snapshot_lock<T>(mutex: &Mutex<T>, deadline: Instant) -> Option<MutexGuard<'_, T>> {
    loop {
        if let Some(guard) = mutex.try_lock() {
            return Some(guard);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        std::thread::sleep(left.min(Duration::from_millis(2)));
    }
}
