//! Starting work on the kind of thread it belongs on, and timing each slice
//! an asynchronous task takes of its thread (`specs/world-engine.md`,
//! 线程的三种角色).

use std::future::Future;
use std::panic::Location;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use tokio::task::JoinHandle;

use crate::readings::{self, Timing};
use crate::roles::{self, Role};

/// A task that keeps its thread this long at once is noted
/// (`specs/world-foundation.md`, 地基的数字).
pub const SLOW_POLL: Duration = Duration::from_millis(50);
/// How often a watched runtime is handed a tick to run.
const TICK: Duration = Duration::from_millis(100);
/// Ticks a runtime may leave unrun before it counts as held up.
const HELD_UP: Duration = Duration::from_secs(1);
/// Ticks waiting at most; past it the runtime is surely held up.
const QUEUED: usize = 64;

static POLLS: LazyLock<&'static Timing> = LazyLock::new(|| readings::timing("tasks.poll"));
/// Tasks that stopped on a fault, and of them those that had run long.
static FAULTS: LazyLock<&'static readings::Counter> = LazyLock::new(|| readings::counter("tasks.faults"));
static LOST: LazyLock<&'static readings::Counter> = LazyLock::new(|| readings::counter("tasks.lasting_lost"));
/// How long a task has run when it counts as one that serves something for
/// as long as the process runs, not one piece of work.
const LASTING: Duration = Duration::from_secs(60);

/// The runtime a task starts on from a thread that is in none.
static HOME: OnceLock<tokio::runtime::Handle> = OnceLock::new();

/// Names the runtime that work started from a thread outside any runtime
/// runs on: the process's main one, said once as it starts. A thread the
/// process starts for work that blocks may reach code that starts a task;
/// with no runtime to start it on, that thread panicked there.
pub fn home(runtime: tokio::runtime::Handle) {
    let _ = HOME.set(runtime);
}

/// The runtime this thread is in, or else the process's main one.
#[track_caller]
fn runtime() -> tokio::runtime::Handle {
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => runtime,
        Err(outside) => match HOME.get() {
            Some(home) => home.clone(),
            None => panic!("{outside}"),
        },
    }
}

/// A task's future with its type let go. The runtime's machinery for a task
/// is generic in what it runs: spawned as itself, each of the node's
/// thousands of futures had a copy of it compiled, the largest share of the
/// node's code (codex-a92eb3c2's count of its instances); spawned so, one
/// copy serves every task with the same output.
type Erased<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Work for the blocking pool with its type let go, as `Erased` is.
type ErasedWork<R> = Box<dyn FnOnce() -> R + Send + 'static>;

/// Starts `future` as a task whose every slice on its thread is timed; a
/// slow slice names the task by what it said it does, or by where it was
/// started.
#[track_caller]
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let future: Erased<F::Output> = Box::pin(future);
    runtime().spawn(Timed::new(future, Location::caller()))
}

/// Starts `future` on the runtime `handle` names, timed as `spawn` times it.
#[track_caller]
pub fn spawn_on<F>(handle: &tokio::runtime::Handle, future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let future: Erased<F::Output> = Box::pin(future);
    handle.spawn(Timed::new(future, Location::caller()))
}

/// `future`, timed as `spawn` times a task, for a set of tasks to start
/// (`tokio::task::JoinSet::spawn`).
#[track_caller]
pub fn timed<F: Future>(future: F) -> impl Future<Output = F::Output> {
    Timed::new(Box::pin(future), Location::caller())
}

/// Starts `future` as a task the process cannot go on without, as the one
/// that builds a service while it starts. Where it stops on a fault the
/// process ends, as it would had the fault fallen on its main thread, and
/// whatever keeps the process starts it anew. Left running, the process
/// would serve with part of itself never built, and take in work that
/// nothing in it then does. Unless `stays`, told the fault, says the
/// process goes on: as where starting anew has not helped.
#[track_caller]
pub fn spawn_vital<F, S>(what: &'static str, future: F, stays: S) -> JoinHandle<()>
where
    F: Future<Output = ()> + Send + 'static,
    S: FnOnce(&str) -> bool + Send + 'static,
{
    spawn(async move {
        if let Err(fault) = guarded(future).await {
            if stays(&fault) {
                crate::process_log::line(&format!(
                    "{what} stopped on a fault, and the process goes on without what it left undone: {fault}"
                ));
                return;
            }
            let said =
                format!("{what} stopped on a fault, and the process ends for its keeper to start it anew: {fault}");
            crate::process_log::line(&said);
            crate::process_log::flush(Duration::from_millis(500));
            eprintln!("{said}");
            std::process::exit(101);
        }
    })
}

/// What `work` comes to, or the words of its panic. A loop that serves many
/// units does each one's piece of work so: a fault in one is told and the
/// loop goes on, where it ended the loop, and with it the serving of them
/// all until the process started again.
pub fn guarded<F: Future>(work: F) -> impl Future<Output = Result<F::Output, String>> {
    Guarded(Box::pin(work))
}

struct Guarded<F>(Pin<Box<F>>);

impl<F: Future> Future for Guarded<F> {
    type Output = Result<F::Output, String>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let work = &mut self.0;
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work.as_mut().poll(context))) {
            Ok(Poll::Ready(output)) => Poll::Ready(Ok(output)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(panic) => Poll::Ready(Err(said(panic.as_ref()))),
        }
    }
}

/// A panic's own words.
pub fn said(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|said| (*said).to_string()))
        .unwrap_or_else(|| "a panic".to_string())
}

/// Runs `work` on the runtime's blocking pool, as doing what the current
/// task does, on a thread that may block.
pub fn spawn_blocking<F, R>(work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let account = crate::cost::current();
    let work: ErasedWork<R> = Box::new(crate::doing::carried(move || {
        let _role = roles::scoped(Role::Blocking);
        charged_blocking(account, work)
    }));
    runtime().spawn_blocking(work)
}

/// Runs `work`, charging how long it takes to `account`.
fn charged_blocking<R>(account: Option<&'static crate::cost::Account>, work: impl FnOnce() -> R) -> R {
    let _entered = crate::cost::enter(account);
    let began = Instant::now();
    let done = work();
    // The work is done: a fault in the charging of it does not lose it.
    let _ = unmeasured(|| crate::cost::blocked(began.elapsed()));
    done
}

/// What `measure` comes to, or nothing where it stops on a fault: measuring
/// work must not be able to end the work it measures.
fn unmeasured<T>(measure: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(measure)).ok()
}

/// What `work` returns, done on the blocking pool as `spawn_blocking` does
/// it: for a task that must reach storage or files. A panic in it goes on in
/// the task that waits, as it would have there.
pub async fn blocking<F, R>(work: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    match spawn_blocking(work).await {
        Ok(value) => value,
        Err(error) => match error.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(_) => panic!("the runtime stopped before the blocking work ran"),
        },
    }
}

/// Runs `work` to its end on a thread that may block, with what it awaits:
/// for asynchronous work that reaches storage throughout and waits only
/// briefly. Work that may wait long keeps its thread meanwhile; it reaches
/// storage through `blocking` instead. On such a thread already, it runs
/// where it is.
///
/// The work is put on the heap as this is called, and what is returned holds
/// only a pointer to it. Held by value, by the future awaiting it or by
/// `block_on` on its thread's stack, each such step nested in another adds
/// the whole of the inner one to the outer, until one future takes a
/// thread's whole stack.
pub fn on_blocking<F>(work: F) -> impl Future<Output = F::Output> + Send + 'static
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let work = Box::pin(work);
    async move {
        if roles::current().may_block() {
            return work.await;
        }
        let runtime = tokio::runtime::Handle::current();
        blocking(move || runtime.block_on(work)).await
    }
}

/// Runs `work` on the blocking pool of the runtime `handle` names, as
/// `spawn_blocking` runs it on the current one's.
pub fn spawn_blocking_on<F, R>(handle: &tokio::runtime::Handle, work: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let account = crate::cost::current();
    let work: ErasedWork<R> = Box::new(crate::doing::carried(move || {
        let _role = roles::scoped(Role::Blocking);
        charged_blocking(account, work)
    }));
    handle.spawn_blocking(work)
}

/// A task's future (`P`, pinned on the heap), timed slice by slice.
struct Timed<P> {
    future: P,
    started_at: &'static Location<'static>,
    /// What its slices are charged to: what started it was charged to, or,
    /// from its first slice, where it was started.
    account: Option<&'static crate::cost::Account>,
    /// When its first slice began.
    began: Option<Instant>,
}

impl<P> Timed<P> {
    fn new(future: P, started_at: &'static Location<'static>) -> Self {
        Self { future, started_at, account: crate::cost::passed_on(), began: None }
    }
}

/// A task that stops on a fault is told of once, with where it was started
/// and how long it had run: one that had run long was serving something,
/// which nothing serves until the process starts again.
fn stopped(started_at: &Location<'_>, ran: Duration) {
    FAULTS.add(1);
    crate::conduct::stir();
    if ran >= LASTING {
        LOST.add(1);
        crate::conduct::lost(&format!("a task started at {}:{}", started_at.file(), started_at.line()), ran);
    }
    crate::process_log::line(&format!(
        "a task started at {}:{} stopped on a fault after {} s{}",
        started_at.file(),
        started_at.line(),
        ran.as_secs(),
        if ran >= LASTING { "; what it served is not served until the process starts again" } else { "" }
    ));
}

impl<P: Future + Unpin> Future for Timed<P> {
    type Output = P::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<P::Output> {
        let began = *self.began.get_or_insert_with(Instant::now);
        // What is measured before the slice, and kept through it. A fault in
        // the measuring leaves this slice unmeasured and the task as it was.
        let measured = unmeasured(|| {
            roles::running_tasks();
            let account = match self.account {
                Some(account) => account,
                None => {
                    let at = self.started_at;
                    *self.account.insert(crate::cost::started_at(at))
                }
            };
            let entered = crate::cost::enter(Some(account));
            (account, entered, Instant::now(), roles::in_place_so_far(), crate::cost::elsewhere_so_far())
        });
        let polled =
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Pin::new(&mut self.future).poll(cx))) {
                Ok(polled) => polled,
                Err(fault) => {
                    let _ = unmeasured(|| stopped(self.started_at, began.elapsed()));
                    std::panic::resume_unwind(fault)
                }
            };
        if let Some((account, _entered, started, blocked, elsewhere)) = measured {
            let started_at = self.started_at;
            let _ = unmeasured(|| {
                // What blocked in place held no other task up.
                let took = started.elapsed().saturating_sub(roles::in_place_so_far().saturating_sub(blocked));
                crate::cost::slice(
                    account,
                    took.saturating_sub(crate::cost::elsewhere_so_far().saturating_sub(elsewhere)),
                );
                POLLS.record(took);
                if took >= SLOW_POLL {
                    let task = match crate::doing::said_label() {
                        Some(label) => label.to_string(),
                        None => format!("a task started at {}:{}", started_at.file(), started_at.line()),
                    };
                    crate::conduct::slow_poll(&task, took);
                }
            });
        }
        polled
    }
}

/// How far a watched runtime has run (`watch`).
#[derive(Clone)]
pub struct Watched(Arc<AtomicU64>);

impl Watched {
    /// How many ticks the runtime has run since it was first watched: a
    /// count that stands still says its tasks get no thread.
    pub fn ran(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Keeps measuring how long the tasks of the current runtime, named
/// `runtime`, wait for a thread. A thread of its own hands the runtime a
/// timestamped tick every `TICK`, and a task records how long each waited to
/// be run: the timer's own slack is not counted, only the waiting. The same
/// thread sees a runtime fall behind while it is still held up, and writes
/// the scene down then, while the tasks it waits on still hold what they
/// hold.
pub fn watch(runtime: &'static str) -> Watched {
    let name: &'static str = Box::leak(format!("runtime.{runtime}.waited").into_boxed_str());
    let waited = readings::timing(name);
    let (ticks, mut arriving) = tokio::sync::mpsc::channel::<Instant>(QUEUED);
    let run = Arc::new(AtomicU64::new(0));
    let counted = run.clone();
    let watched = Watched(run.clone());
    tokio::spawn(async move {
        while let Some(handed) = arriving.recv().await {
            // A tick is counted however its measuring went: one left
            // uncounted would stand for a runtime that fell behind.
            let _ = unmeasured(|| waited.record(handed.elapsed()));
            counted.fetch_add(1, Ordering::Relaxed);
        }
    });
    let lag = crate::health::Lag::claim();
    let watching = std::thread::Builder::new().name(format!("watch-{runtime}")).spawn(move || {
        let mut handed: u64 = 0;
        // Since when the runtime has left ticks unrun, and whether the scene
        // of this time is written down.
        let mut behind: Option<(Instant, bool)> = None;
        loop {
            std::thread::sleep(TICK);
            match ticks.try_send(Instant::now()) {
                Ok(()) => handed += 1,
                Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => return,
                Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {}
            }
            // A fault in telling of it loses that telling alone.
            let told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let unrun = handed.saturating_sub(run.load(Ordering::Relaxed));
                if unrun > 1 {
                    let (since, written) = behind.get_or_insert_with(|| {
                        let since = Instant::now() - TICK;
                        if let Some(lag) = lag {
                            lag.fell_behind(since);
                        }
                        (since, false)
                    });
                    if !*written && since.elapsed() >= HELD_UP {
                        *written = true;
                        crate::scene::capture(format!(
                            "the {runtime} runtime's tasks have waited {} ms for a thread",
                            since.elapsed().as_millis()
                        ));
                    }
                } else if let Some((since, _)) = behind.take() {
                    if let Some(lag) = lag {
                        lag.caught_up(since.elapsed());
                    }
                    if since.elapsed() >= HELD_UP {
                        crate::conduct::held_up(runtime, since.elapsed());
                    }
                }
            }));
            if told.is_err() {
                behind = None;
            }
        }
    });
    if let Err(error) = watching {
        eprintln!("watching the {runtime} runtime: {error}");
    }
    watched
}
