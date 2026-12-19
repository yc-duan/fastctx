//! A single writer batches ready operations without delaying an idle caller.

use super::{Error, ErrorKind, Result};
use crate::{
    guard,
    integrity::Damage,
    metrics::Metrics,
    queue::{Admission, Queue},
};
use rusqlite::{Connection, TransactionBehavior};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(super) type Job = Box<dyn Work>;
pub(super) trait Work: Send {
    fn apply(&mut self, connection: &Connection) -> bool;
    /// Why the operation failed, once applied.
    fn failure(&self) -> Option<&Error>;
    /// Fails the applied operation with why its changes were refused.
    fn refuse(&mut self, why: Error);
    /// Whether its commit reaches the disk before it is answered. A relaxed
    /// one is committed and seen at once, and reaches the disk with the next
    /// durable commit (`Database::settle_now`).
    fn durable(&self) -> bool;
    /// Whether it is one of a run given together whose next is coming
    /// (`Database::write_many_now_at`): the batch waits for it a moment and
    /// is not cut for time before it, so one disk synchronization serves
    /// the run.
    fn more(&self) -> bool {
        false
    }
    /// Its savepoint was kept: what it wrote stands in the transaction,
    /// refused by no guard, though not yet committed.
    fn stood(&mut self) {}
    fn finish(self: Box<Self>, commit_error: Option<Error>);
}

/// How long a batch waits for the next of a run (`Work::more`).
const RUN_WAIT: Duration = Duration::from_millis(2);
/// How long past its two milliseconds a batch goes on taking the next of a
/// run: checked between writes, so a write begun before it ends finishes
/// first — others in the batch wait about this long more for its commit.
const RUN_MOST: Duration = Duration::from_millis(50);

thread_local! {
    static WRITER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this thread is a database's writer.
pub(super) fn on_writer() -> bool {
    WRITER.with(std::cell::Cell::get)
}

struct Operation<T, F, C, R> {
    _permit: Admission,
    durable: bool,
    more: bool,
    stood: Option<Box<dyn FnOnce() + Send>>,
    write: Option<F>,
    committed: C,
    reply: R,
    result: Option<Result<T>>,
}

pub(super) fn job<T, F, C, R>(permit: Admission, durable: bool, write: F, committed: C, reply: R) -> Job
where
    T: Send + 'static,
    F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    C: FnOnce(&T) + Send + 'static,
    R: FnOnce(Result<T>) + Send + 'static,
{
    Box::new(Operation {
        _permit: permit,
        durable,
        more: false,
        stood: None,
        write: Some(write),
        committed,
        reply,
        result: None,
    })
}

/// As `job`, one of a run whose next comes after it where `more`; `stood`
/// told once its savepoint is kept (`Work::stood`).
#[allow(clippy::too_many_arguments)]
pub(super) fn job_in_run<T, F, C, R>(
    permit: Admission,
    durable: bool,
    more: bool,
    stood: impl FnOnce() + Send + 'static,
    write: F,
    committed: C,
    reply: R,
) -> Job
where
    T: Send + 'static,
    F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    C: FnOnce(&T) + Send + 'static,
    R: FnOnce(Result<T>) + Send + 'static,
{
    Box::new(Operation {
        _permit: permit,
        durable,
        more,
        stood: Some(Box::new(stood)),
        write: Some(write),
        committed,
        reply,
        result: None,
    })
}

impl<T, F, C, R> Work for Operation<T, F, C, R>
where
    T: Send,
    F: FnOnce(&Connection) -> Result<T> + Send,
    C: FnOnce(&T) + Send,
    R: FnOnce(Result<T>) + Send,
{
    fn apply(&mut self, connection: &Connection) -> bool {
        let write = self.write.take().expect("operation runs once");
        // One operation that panics fails alone: its savepoint is rolled back
        // and the writer goes on with the others.
        let result = catch_unwind(AssertUnwindSafe(|| write(connection)))
            .unwrap_or_else(|_| Err(Error::new("the database operation failed unexpectedly")));
        let success = result.is_ok();
        self.result = Some(result);
        success
    }
    fn failure(&self) -> Option<&Error> {
        self.result.as_ref().and_then(|result| result.as_ref().err())
    }
    fn refuse(&mut self, why: Error) {
        self.result = Some(Err(why));
    }
    fn durable(&self) -> bool {
        self.durable
    }
    fn more(&self) -> bool {
        self.more
    }
    fn stood(&mut self) {
        if let Some(stood) = self.stood.take() {
            stood();
        }
    }
    fn finish(self: Box<Self>, commit_error: Option<Error>) {
        let Self { result, committed, reply, _permit, .. } = *self;
        let result = match result {
            Some(Err(error)) => Err(error),
            result => match commit_error {
                Some(error) => Err(error),
                None => result.expect("a committed operation was executed"),
            },
        };
        if let Ok(value) = &result
            && catch_unwind(AssertUnwindSafe(|| committed(value))).is_err()
        {
            // What a commit tells others is not the caller's to lose: the
            // operation stands, committed.
            eprintln!("a database commit's notification failed unexpectedly");
        }
        reply(result);
    }
}

/// The name of the thread that writes the database at `path`: `sqlw-` and
/// the file's name, as much as a thread's name holds, so that what each
/// database's writer costs can be told apart from outside the process.
pub(super) fn thread_name(path: &std::path::Path) -> String {
    let file = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("database");
    format!("sqlw-{file}").chars().take(15).collect()
}

pub(super) fn run(
    mut connection: Connection,
    queue: Arc<Queue>,
    metrics: Arc<Metrics>,
    damage: Arc<Damage>,
    mut idle: crate::checkpointer::Idle,
    unsettled: Arc<AtomicBool>,
    guard: Option<guard::Shared>,
) {
    fastctx_platform::roles::set(fastctx_platform::roles::Role::Blocking);
    WRITER.with(|writer| writer.set(true));
    // Off again as the writer ends, before its connection closes.
    let _hooked = guard::install(&connection, guard.clone());
    // The writer waits on the disk: one pass the disk keeps longer than a
    // caller waits for its answer is stuck work of this process, told with
    // the rest (`fastctx_platform::doing`).
    let disk = format!("the disk, writing {}", idle.path.file_name().unwrap_or_default().to_string_lossy());
    let mut dirty = true;
    // As the connection was opened; changed only between transactions.
    let mut full = true;
    let mut carried = None;
    loop {
        // What the writer does between batches is its own work too, and a
        // fault in it ends nothing: it took no operation, and waits again.
        let waited = catch_unwind(AssertUnwindSafe(|| {
            let interval = if dirty { Duration::from_secs(1) } else { Duration::from_secs(10) };
            if let Some(first) = carried.take().or_else(|| queue.pop(interval)) {
                return Some(Some(first));
            }
            if dirty && idle.truncate(queue.finished()) {
                let _disk = fastctx_platform::doing::waiting_outside(disk.clone(), super::ANSWER);
                // A busy reader may retain a WAL snapshot. Do not wait for it:
                // another idle pass retries the truncation.
                let _ = connection.busy_timeout(Duration::ZERO);
                let started = Instant::now();
                let checkpoint = {
                    let _maintenance = crate::authorization::maintenance();
                    connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get::<_, i64>(0))
                };
                metrics.readings.checkpoint_idle.record(started.elapsed());
                dirty = !matches!(checkpoint, Ok(0));
                let _ = connection.busy_timeout(super::ADMISSION);
            }
            metrics.sizes(
                std::fs::metadata(&idle.path).map_or(0, |m| m.len()),
                std::fs::metadata(format!("{}-wal", idle.path.display())).map_or(0, |m| m.len()),
            );
            if queue.finished() { None } else { Some(None) }
        }));
        let first = match waited {
            Ok(Some(Some(first))) => first,
            Ok(Some(None)) => continue,
            Ok(None) => return,
            Err(_) => {
                // Not at once: a fault met at every pass would keep a core.
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
        };
        let durable = first.durable();
        let mut batch = vec![first];
        dirty = true;
        if !durable {
            // A reader can see a committed row before the writer gets
            // the result of COMMIT. Mark the barrier before either can
            // happen. Even an unknown outcome may have been published.
            unsettled.store(true, Ordering::Release);
        }
        // What the commit came to once it returned, whether the guard was
        // told of it, and whether the batch stands in the order to answer.
        let mut outcome: Option<Result<()>> = None;
        let (mut told, mut turned) = (false, false);
        let written = catch_unwind(AssertUnwindSafe(|| {
            let waiting = fastctx_platform::doing::waiting_outside(disk.clone(), super::ANSWER);
            let name = idle.path.file_name().unwrap_or_default().to_string_lossy();
            let result = synchronous(&connection, &mut full, durable).and_then(|()| {
                commit(
                    &mut connection,
                    &queue,
                    &metrics,
                    &damage,
                    &mut batch,
                    full,
                    &mut carried,
                    guard.as_ref(),
                    &name,
                )
            });
            outcome = Some(result.clone());
            // Told before any operation of the batch is answered: whoever
            // acts on a commit acts after it is told.
            fastctx_platform::real_order::committed(&name, full, result.is_ok());
            crate::rows::ended(&metrics.readings, result.is_ok());
            // What writing the batch read of the database, as its reads count
            // theirs.
            metrics.read_pages(crate::pages::read_from_file(&connection));
            if let Some(guard) = &guard {
                told = true;
                guard::lock(guard).committed(result.is_ok());
            }
            drop(waiting);
            if let Err(error) = &result {
                damage.notice(error);
            }
            batch.reverse();
            turned = true;
            while let Some(job) = batch.pop() {
                metrics.queue(-1);
                job.finish(result.as_ref().err().cloned());
            }
        }));
        idle.wrote(durable);
        if written.is_err() {
            // The writer's own work faulted, as any code may. That fails the
            // batch in hand and nothing more: a commit that had not returned
            // was rolled back as its transaction was dropped, and each
            // operation left is answered with what the commit came to. Ended
            // there, this thread left every later write to the database
            // unanswered until the process started again.
            let came_to = outcome.unwrap_or_else(|| {
                Err(Error::new("the database's writer stopped on a fault; the batch was not written"))
            });
            crate::rows::ended(&metrics.readings, false);
            if !told && let Some(guard) = &guard {
                let _ = catch_unwind(AssertUnwindSafe(|| guard::lock(guard).committed(came_to.is_ok())));
            }
            unsettled.store(true, Ordering::Release);
            if !turned {
                batch.reverse();
            }
            while let Some(job) = batch.pop() {
                metrics.queue(-1);
                let error = came_to.as_ref().err().cloned();
                let _ = catch_unwind(AssertUnwindSafe(move || job.finish(error)));
            }
        }
    }
}

/// Sets how far the next commit goes before it is answered: to the disk for
/// a durable batch, to the log alone for a relaxed one.
fn synchronous(connection: &Connection, full: &mut bool, durable: bool) -> Result<()> {
    if *full == durable {
        return Ok(());
    }
    let _maintenance = crate::authorization::maintenance();
    match connection.pragma_update(None, "synchronous", if durable { "FULL" } else { "NORMAL" }) {
        Ok(()) => {
            *full = durable;
            Ok(())
        }
        // A relaxed batch committed in full loses nothing.
        Err(_) if !durable => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[allow(clippy::too_many_arguments)]
fn commit(
    connection: &mut Connection,
    queue: &Queue,
    metrics: &Metrics,
    damage: &Damage,
    batch: &mut Vec<Job>,
    full: bool,
    carried: &mut Option<Job>,
    guard: Option<&guard::Shared>,
    name: &str,
) -> Result<()> {
    let _control = crate::authorization::transaction_control(true);
    let mut transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let started = Instant::now();
    loop {
        let job = batch.last_mut().expect("a nonempty batch");
        let mut savepoint = transaction.savepoint()?;
        let operation = Instant::now();
        let told = fastctx_platform::real_order::mark();
        guard::begin();
        let business = crate::authorization::transaction_control(false);
        let mut success = job.apply(&savepoint);
        if let Some(why) = guard::refused() {
            job.refuse(why);
            success = false;
        }
        if success && let Some(guard) = guard {
            if let Err(why) = guard::validate(guard, &savepoint) {
                job.refuse(why);
                success = false;
            }
            if let Some(why) = guard::refused() {
                job.refuse(why);
                success = false;
            }
        }
        drop(business);
        if success {
            savepoint.commit()?;
            job.stood();
        } else {
            if let Some(error) = job.failure() {
                damage.notice(error);
            }
            savepoint.rollback()?;
            fastctx_platform::real_order::undo(told);
        }
        crate::rows::stood(success);
        if let Some(guard) = guard {
            let _business = crate::authorization::transaction_control(false);
            guard::lock(guard).ended(success);
        }
        metrics.operation(operation.elapsed(), !success);
        // The next of a run is waited for, the batch not cut for time.
        let more = batch.last().is_some_and(|job| job.more()) && started.elapsed() < RUN_MOST;
        if batch.len() >= 32 || (started.elapsed() >= Duration::from_millis(2) && !more) {
            break;
        }
        match queue.pop(if more { RUN_WAIT } else { Duration::ZERO }) {
            // A durable operation is not committed relaxed: it begins the
            // next batch.
            Some(next) if !full && next.durable() => {
                *carried = Some(next);
                break;
            }
            Some(next) => batch.push(next),
            None => break,
        }
    }
    let flush = Instant::now();
    // A lab fault (plan 3-6 five): the commit refused for want of space,
    // nothing of the batch kept; or kept, and that not told.
    if let Err(fault) = fastctx_platform::lab::fail_at("full-commit", name) {
        drop(transaction);
        return Err(Error::with_kind(ErrorKind::Full, fault.to_string()));
    }
    let result = transaction.commit();
    metrics.commit(flush.elapsed(), full);
    if result.is_ok()
        && let Err(fault) = fastctx_platform::lab::fail_at("commit-unknown", name)
    {
        return Err(Error::with_kind(
            ErrorKind::OutcomeUnknown,
            format!("the database could not confirm its commit, which may or may not stand: {fault}"),
        ));
    }
    result.map_err(|error| {
        // A commit that failed busy or for want of space left nothing behind;
        // any other may have reached the disk before it failed.
        let error = Error::from(error);
        match error.kind() {
            ErrorKind::Busy | ErrorKind::Full => error,
            _ => {
                damage.notice(&error);
                Error::with_kind(
                    ErrorKind::OutcomeUnknown,
                    format!("the database could not confirm its commit, which may or may not stand: {error}"),
                )
            }
        }
    })
}
