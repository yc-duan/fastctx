//! What work costs, by what it was done for (`specs/world-engine.md`, 量与告警):
//! how long its tasks held a task thread, how long it blocked (in place, or
//! on the blocking pool), how many bytes it read from files, how many times
//! it read the database, and how many times it wrote it and waited for the
//! disk to have it. Work begun for a call is charged to the call's
//! kind and who asked, and so is every task it starts and every blocking
//! closure it hands over; a task started for nothing in particular is charged
//! to where it was started, and each task it starts to where that one was.
//! The sums are counters, `cost.<what>.task_us`, `.blocking_us`, `.read_bytes`,
//! `.database_reads`, `.database_writes` and `.disk_waits`: what costs most is
//! read off a node's readings.

use crate::sync::Mutex;
use std::cell::Cell;
use std::collections::HashMap;
use std::future::Future;
use std::panic::Location;
use std::pin::Pin;
use std::sync::LazyLock;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use crate::readings::{self, Counter};

/// Accounts kept, enough for every kind of call from every machine of a
/// large network; past it, the rest share `other`.
const ACCOUNTS: usize = 4096;

pub struct Account {
    task: &'static Counter,
    blocking: &'static Counter,
    read: &'static Counter,
    reads: &'static Counter,
    writes: &'static Counter,
    waits: &'static Counter,
    /// Whether the tasks started under it are charged to it too: a call's
    /// are; a long-lived worker's own tasks are charged where they start.
    passed_on: bool,
}

thread_local! {
    static CHARGED: Cell<Option<&'static Account>> = const { Cell::new(None) };
    /// The time this thread's slices spent in work charged to an account of
    /// its own (`charged`), which the slice around it leaves out.
    static ELSEWHERE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// The account named `what`, kept for the process, passed on to the tasks
/// started under it.
pub fn account(what: &str) -> &'static Account {
    named(what, true)
}

fn named(what: &str, passed_on: bool) -> &'static Account {
    static KEPT: LazyLock<Mutex<HashMap<String, &'static Account>>> = LazyLock::new(Default::default);
    let mut kept = KEPT.lock();
    if let Some(account) = kept.get(what) {
        return account;
    }
    let what = if kept.len() < ACCOUNTS { what } else { "other" };
    if let Some(account) = kept.get(what) {
        return account;
    }
    let counter = |measure: &str| readings::counter(Box::leak(format!("cost.{what}.{measure}").into_boxed_str()));
    let made: &'static Account = Box::leak(Box::new(Account {
        task: counter("task_us"),
        blocking: counter("blocking_us"),
        read: counter("read_bytes"),
        reads: counter("database_reads"),
        writes: counter("database_writes"),
        waits: counter("disk_waits"),
        passed_on,
    }));
    kept.insert(what.to_string(), made);
    made
}

/// The account of a task started at `at` for nothing in particular.
pub(crate) fn started_at(at: &'static Location<'static>) -> &'static Account {
    static AT: LazyLock<Mutex<HashMap<usize, &'static Account>>> = LazyLock::new(Default::default);
    let key = std::ptr::from_ref(at) as usize;
    if let Some(account) = AT.lock().get(&key) {
        return account;
    }
    let made = named(&format!("task at {}:{}", at.file(), at.line()), false);
    AT.lock().insert(key, made);
    made
}

/// The account work on this thread is charged to now.
pub fn current() -> Option<&'static Account> {
    CHARGED.with(Cell::get)
}

/// The account a task started now is charged to: the call's under way, if
/// any.
pub(crate) fn passed_on() -> Option<&'static Account> {
    current().filter(|account| account.passed_on)
}

/// Charges what this thread does to `account` until the result is dropped.
pub(crate) fn enter(account: Option<&'static Account>) -> Entered {
    Entered(CHARGED.with(|charged| charged.replace(account)))
}

pub(crate) struct Entered(Option<&'static Account>);

impl Drop for Entered {
    fn drop(&mut self) {
        CHARGED.with(|charged| charged.set(self.0));
    }
}

/// How long this thread's slices have spent in work charged on its own.
pub(crate) fn elsewhere_so_far() -> Duration {
    ELSEWHERE.with(Cell::get)
}

/// A slice of a task, `took` long, charged to `account`; a slice around it
/// leaves it out.
pub(crate) fn slice(account: &Account, took: Duration) {
    account.task.add(micros(took));
    ELSEWHERE.with(|so_far| so_far.set(so_far.get() + took));
}

/// Blocking work, `took` long, charged to the current account.
pub(crate) fn blocked(took: Duration) {
    if let Some(account) = current() {
        account.blocking.add(micros(took));
    }
}

/// A read of a database, charged to the current account.
pub fn database_read() {
    if let Some(account) = current() {
        account.reads.add(1);
    }
}

/// A write of a database, charged to the current account, and whether its
/// commit waits for the disk: what asks for the disk most is read off these.
pub fn database_write(waits: bool) {
    if let Some(account) = current() {
        account.writes.add(1);
        if waits {
            account.waits.add(1);
        }
    }
}

/// Bytes read from a file, charged to the current account.
pub(crate) fn read(bytes: usize) {
    if let Some(account) = current() {
        account.read.add(u64::try_from(bytes).unwrap_or(u64::MAX));
    }
}

fn micros(took: Duration) -> u64 {
    u64::try_from(took.as_micros()).unwrap_or(u64::MAX)
}

/// `future`, each of its slices charged to `account`, with every task it
/// starts and every blocking closure it hands over, rather than to the task
/// that awaits it.
pub fn charged<F: Future>(account: &'static Account, future: F) -> Charged<F> {
    Charged { future: Box::pin(future), account }
}

pub struct Charged<F: Future> {
    future: Pin<Box<F>>,
    account: &'static Account,
}

impl<F: Future> Future for Charged<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        let _entered = enter(Some(self.account));
        let started = Instant::now();
        let (blocked, elsewhere) = (crate::roles::in_place_so_far(), elsewhere_so_far());
        let polled = self.future.as_mut().poll(cx);
        let took = started.elapsed().saturating_sub(crate::roles::in_place_so_far().saturating_sub(blocked));
        let own = took.saturating_sub(elsewhere_so_far().saturating_sub(elsewhere));
        slice(self.account, own);
        polled
    }
}
