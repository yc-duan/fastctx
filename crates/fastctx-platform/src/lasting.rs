//! Tasks that serve something for as long as the process runs: a loop that
//! follows changes, a listener, a sweep on a timer. Where one stops on a
//! fault it is made again from its start, after a rest that doubles while it
//! keeps faulting, so that a fault costs the pass it fell on rather than the
//! service until the process starts again. What such a task keeps between
//! its passes is made again with it; what must outlive it, as the receiving
//! end of a channel, is shared with the task that is made next.

use std::future::Future;
use std::panic::Location;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use tokio::task::JoinHandle;

use crate::readings;

/// The rest before a task that stopped on a fault is made again, at first and
/// at most.
const FIRST_REST: Duration = Duration::from_secs(1);
const LONGEST_REST: Duration = Duration::from_secs(60);
/// A task that served this long before its fault is made again after the
/// first rest, whatever came before.
const SETTLED: Duration = Duration::from_secs(600);

static RESTARTED: LazyLock<&'static readings::Counter> = LazyLock::new(|| readings::counter("tasks.restarted"));

/// Starts the task `make` makes, one that serves something for as long as
/// the process runs, and makes it again each time it stops on a fault: the
/// fault is told, with where the task was started, and counted. It ends when
/// the task made ends of itself, as when what it served has gone.
#[track_caller]
pub fn spawn<M, F>(make: M) -> JoinHandle<()>
where
    M: FnMut() -> F + Send + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let at = Location::caller();
    crate::task::spawn(made_again(at, make))
}

/// Starts such a task on the runtime `handle` names, as `spawn` does.
#[track_caller]
pub fn spawn_on<M, F>(handle: &tokio::runtime::Handle, make: M) -> JoinHandle<()>
where
    M: FnMut() -> F + Send + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let at = Location::caller();
    crate::task::spawn_on(handle, made_again(at, make))
}

/// What each task made again takes over from the one before it, as the
/// receiving end of a channel: each holds it whole for as long as it runs,
/// and a task that stops on a fault lets it go with what was in it.
pub struct Carried<T>(Arc<tokio::sync::Mutex<T>>);

impl<T> Clone for Carried<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Carried<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(tokio::sync::Mutex::new(value)))
    }

    /// The value, for as long as the guard is kept.
    pub async fn hold(&self) -> tokio::sync::OwnedMutexGuard<T> {
        self.0.clone().lock_owned().await
    }
}

/// Whether a task that stops on a fault is made again; a machine that asks
/// for the earlier way has it end there instead, its fault told as any
/// task's is (`crate::task`).
static REMAKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Has the tasks of this process made again after a fault, or not, from now
/// on; the process says so as it starts.
pub fn remaking(on: bool) {
    REMAKING.store(on, std::sync::atomic::Ordering::Relaxed);
}

async fn made_again<M, F>(at: &'static Location<'static>, mut make: M)
where
    M: FnMut() -> F,
    F: Future<Output = ()>,
{
    let mut rest = FIRST_REST;
    loop {
        let began = Instant::now();
        let Err(fault) = crate::task::guarded(async { make().await }).await else { return };
        if !REMAKING.load(std::sync::atomic::Ordering::Relaxed) {
            // The earlier way: the fault ends the task, as it would have
            // ended a task that was not made again.
            std::panic::panic_any(fault);
        }
        let ran = began.elapsed();
        if ran >= SETTLED {
            rest = FIRST_REST;
        }
        RESTARTED.add(1);
        crate::conduct::restarted(at, ran);
        crate::process_log::line(&format!(
            "a task started at {}:{} stopped on a fault after {} s, and is made again in {} s: {fault}",
            at.file(),
            at.line(),
            ran.as_secs(),
            rest.as_secs()
        ));
        tokio::time::sleep(rest).await;
        rest = (rest * 2).min(LONGEST_REST);
    }
}
