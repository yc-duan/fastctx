//! Folding a database's log into it beside its writer (design §28.43): a
//! commit does not wait for a checkpoint. SQLite's own folds the log inside
//! the commit that takes it past its threshold, about one commit in a
//! hundred of a busy stream, and that commit waited twenty milliseconds more
//! for it. The writer's connection keeps a log hook instead: past the
//! threshold it wakes a thread of this database, which folds what it can
//! with its own connection without stopping the writer or any reader
//! (PASSIVE). Past four times the threshold, if folding cannot keep up,
//! the writer folds it itself, as SQLite's own would at the threshold. A
//! reader holding an old snapshot holds the log back from either, as it
//! would SQLite's own. The thread runs only while there is folding to do;
//! its connection is closed before it is gone, and the writer waits for it
//! to be gone before it lets the file go, unwinding too. Short idle
//! gaps use the same passive worker. Truncation needs the writer lock,
//! so reserve it for a quiet database or shutdown.

use fastctx_platform::sync::{Condvar, Mutex};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How long the thread waits for more to fold before it ends.
const LINGER: Duration = Duration::from_secs(10);

#[derive(Default)]
struct State {
    wanted: bool,
    closed: bool,
    worker: Option<JoinHandle<()>>,
}

struct Shared {
    path: PathBuf,
    state: Mutex<State>,
    woken: Condvar,
    checkpoint: &'static fastctx_platform::readings::Timing,
}

impl Shared {
    fn want(self: &Arc<Self>) {
        let mut state = self.state.lock();
        if state.closed {
            return;
        }
        state.wanted = true;
        if state.worker.is_some() {
            // Running, or leaving: one leaving starts another for this.
            self.woken.notify_one();
            return;
        }
        self.start(&mut state);
    }

    /// Starts a thread while `state` is held. Not started, the writer's own
    /// fold at four times the threshold still folds the log.
    fn start(self: &Arc<Self>, state: &mut State) {
        let shared = self.clone();
        state.worker = std::thread::Builder::new().name("sqlite-checkpoint".into()).spawn(move || shared.work()).ok();
    }

    fn work(self: Arc<Self>) {
        let connection = rusqlite::Connection::open_with_flags(
            &self.path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()
        .filter(|connection| {
            // The log is put on the disk before the database is written from
            // it, and the database after, as a commit in full would have it.
            connection.busy_timeout(Duration::ZERO).is_ok()
                && connection.pragma_update(None, "synchronous", "FULL").is_ok()
        });
        loop {
            let mut state = self.state.lock();
            if !state.wanted && !state.closed {
                state = self.woken.wait_timeout(state, LINGER).0;
            }
            if state.closed || !state.wanted {
                break;
            }
            state.wanted = false;
            drop(state);
            if let Some(connection) = &connection {
                // Busy — another fold under way, the writer's truncation —
                // is no matter: the next commit past the threshold asks again.
                let started = Instant::now();
                let _ = connection.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |row| row.get::<_, i64>(0));
                self.checkpoint.record(started.elapsed());
            }
        }
        // Closed before the thread is known to be gone: whoever waits for it
        // waits for the connection too.
        drop(connection);
        let mut state = self.state.lock();
        if state.wanted && !state.closed {
            // Asked again while it was leaving.
            self.start(&mut state);
        } else {
            state.worker = None;
        }
    }
}

/// Ends the thread when the writer's connection lets its hook go.
struct Closing(Arc<Shared>);

impl Drop for Closing {
    fn drop(&mut self) {
        let mut state = self.0.state.lock();
        state.closed = true;
        self.0.woken.notify_one();
    }
}

/// Held by the writer's thread past its connection: dropped, it closes the
/// folding and waits for its thread to be gone, then lets `held` go — the
/// file's keeper, which says no other handle of this process has the file.
pub(crate) struct Ending<K> {
    shared: Arc<Shared>,
    held: Option<K>,
}

/// A pause between two user actions can be shorter than a device sync.
/// Let the existing checkpoint thread sync a relaxed tail in that gap.
/// A durable write or explicit settle retains its own full barrier.
pub(super) struct Idle {
    pub path: PathBuf,
    background: Option<Arc<Shared>>,
    last: Option<Instant>,
    relaxed: bool,
}

impl<K> Ending<K> {
    pub(super) fn idle(&self, inside: bool) -> Idle {
        Idle {
            path: self.shared.path.clone(),
            background: (!inside).then(|| self.shared.clone()),
            last: None,
            relaxed: false,
        }
    }
}

impl Idle {
    pub(super) fn wrote(&mut self, durable: bool) {
        self.last = Some(Instant::now());
        self.relaxed |= !durable;
    }

    pub(super) fn truncate(&mut self, closing: bool) -> bool {
        let Some(worker) = &self.background else { return true };
        if closing || self.last.is_none_or(|at| at.elapsed() >= LINGER) {
            return true;
        }
        if std::mem::take(&mut self.relaxed) {
            worker.want();
        }
        false
    }
}

impl<K> Drop for Ending<K> {
    fn drop(&mut self) {
        loop {
            let worker = {
                let mut state = self.shared.state.lock();
                state.closed = true;
                self.shared.woken.notify_one();
                state.worker.take()
            };
            let Some(worker) = worker else { break };
            let _ = worker.join();
        }
        drop(self.held.take());
    }
}

/// Folding left to SQLite, inside the commit past the threshold (`Shape::
/// fold_inside`): no hook and no thread, only `held` let go as the writer's
/// thread ends.
pub(crate) fn inside<K>(path: &Path, readings: &crate::readings::Readings, held: K) -> Ending<K> {
    let shared = Arc::new(Shared {
        path: path.to_path_buf(),
        state: Mutex::new(State::default()),
        woken: Condvar::new(),
        checkpoint: readings.checkpoint,
    });
    Ending { shared, held: Some(held) }
}

/// Puts the log hook on the writer's `connection` of the database at `path`,
/// folding past `threshold` pages beside it; what the writer's thread holds
/// until it ends, `held` let go after the folding thread is gone. An error
/// leaves the connection not to be used: SQLite may keep a hook whose state
/// was freed (`wal_hook` sets the hook before it hands over its closure).
/// Each commit tells the hook how many pages the log holds: what it grew by
/// is counted in `log_pages`, the whole of it after the log began anew.
pub(crate) fn install<K>(
    connection: &mut rusqlite::Connection,
    path: &Path,
    threshold: u32,
    readings: &crate::readings::Readings,
    held: K,
) -> rusqlite::Result<Ending<K>> {
    let ending = inside(path, readings, held);
    let logged = readings.log_pages;
    let inline = readings.checkpoint_inline;
    let (closing, threshold) = (Closing(ending.shared.clone()), i32::try_from(threshold.max(1)).unwrap_or(i32::MAX));
    let hard = threshold.saturating_mul(4);
    let mut held_before: std::ffi::c_int = 0;
    connection.wal_hook(Some(move |wal: &mut rusqlite::hooks::Wal, pages: std::ffi::c_int| {
        // A busy reader can keep a checkpoint from resetting the log.
        // Request another pass only as another threshold's worth fills.
        // Waking on every commit makes a slow disk sync the same busy
        // pages repeatedly. The writer's hard limit is unchanged.
        let crossed = pages < held_before || pages / threshold > held_before / threshold;
        let grew = if pages >= held_before { pages - held_before } else { pages };
        logged.add(u64::try_from(grew).unwrap_or(0));
        held_before = pages;
        if pages >= hard {
            // An error here would report a commit that took place as failed:
            // a fold that does not happen now happens at the next one.
            let started = Instant::now();
            let _ = wal.checkpoint_v2(rusqlite::wal::CheckpointMode::PASSIVE);
            inline.record(started.elapsed());
        } else if pages >= threshold && crossed {
            closing.0.want();
        }
        Ok(())
    }))?;
    Ok(ending)
}
