//! Work none of whose commits waits for the disk.
//!
//! A commit that waits for the disk costs a synchronization of the log, and
//! a chain of small writes, each waiting for its own, costs one for every
//! link. Some chains need none: what they write is told to nothing outside
//! this machine's own records, and is made again from its source where a
//! machine that lost its power lost the last of it. Whoever runs such a
//! chain runs it under `unwaited`, and every blocking write the thread makes
//! meanwhile commits as `Database::write_relaxed_now_at` does: seen at once,
//! kept when the process stops, taken to the disk by the database's next
//! durable commit or its next idle moment. The records of one database stay
//! true to each other whatever is lost, as a log loses only its end.

use std::cell::Cell;

thread_local! {
    static UNWAITED: Cell<bool> = const { Cell::new(false) };
}

/// Runs `work` with every blocking write this thread makes in it committed
/// without waiting for the disk.
pub fn unwaited<T>(work: impl FnOnce() -> T) -> T {
    struct Restored(bool);
    impl Drop for Restored {
        fn drop(&mut self) {
            UNWAITED.with(|unwaited| unwaited.set(self.0));
        }
    }
    let _restored = Restored(UNWAITED.with(|unwaited| unwaited.replace(true)));
    work()
}

/// Runs `work` with every blocking write this thread makes in it waiting
/// for the disk, inside `unwaited` work too: what it writes is told outside
/// this machine. Its commit takes every earlier one of the database with it.
pub fn waited<T>(work: impl FnOnce() -> T) -> T {
    struct Restored(bool);
    impl Drop for Restored {
        fn drop(&mut self) {
            UNWAITED.with(|unwaited| unwaited.set(self.0));
        }
    }
    let _restored = Restored(UNWAITED.with(|unwaited| unwaited.replace(false)));
    work()
}

/// Whether this thread's writes do not wait for the disk now.
pub(crate) fn asked() -> bool {
    UNWAITED.with(Cell::get)
}
