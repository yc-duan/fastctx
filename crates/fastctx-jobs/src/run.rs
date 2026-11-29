//! Running jobs: each kind takes its due jobs a few at once, one of a unit
//! at a time, and records how each run ended.
//!
//! Taking a job and recording its end do not wait for the disk. A machine
//! that loses its power then finds the job as it was asked for, which
//! reached the disk with what asked for it, and runs it again: a job's work
//! is done again unharmed, as it is after any failure.

use crate::table::{ASIDE, RUNNING, WAITING, now};
use crate::{Jobs, Outcome, Registered, Taken};
use fastctx_storage::rusqlite::{Connection, OptionalExtension, params};
use fastctx_storage::{Database, Result};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The first wait after a failure; it doubles with each failure in a row.
pub(crate) const BACKOFF: Duration = Duration::from_millis(250);
/// The longest wait between tries.
pub(crate) const BACKOFF_AT_MOST: Duration = Duration::from_secs(60);
/// How long a runner with nothing due sleeps when no one stirs it. Submitting
/// stirs the kind's runners (`crate::stirred`) and a runner holding a later
/// job sleeps until it falls due, so this only bounds a stir that was lost.
pub(crate) const IDLE: Duration = Duration::from_secs(15 * 60);
/// How many due jobs are looked at, at most, for those whose units are free.
const LOOKED_AT: usize = 256;
/// Bytes a bookkeeping write retains, beyond a payload.
const WRITE_BYTES: usize = 512;

struct Next {
    id: i64,
    taken: Taken,
}

/// The jobs taken, and when the earliest job not yet due is, when none was taken.
type Looked = (Vec<Next>, Option<i64>);

impl Jobs {
    /// Starts running jobs, on the runtime this is called in. Jobs a stopped
    /// process left running are waiting again first; where that cannot be
    /// written nothing is started, and starting may be tried again.
    pub async fn start(self: &Arc<Self>) -> Result<()> {
        assert!(!self.started.swap(true, Ordering::AcqRel), "jobs are started once");
        let waiting_again = self
            .database
            .write(WRITE_BYTES, |db| {
                db.execute("UPDATE jobs SET state = ?1 WHERE state = ?2", params![WAITING, RUNNING])?;
                Ok(())
            })
            .await;
        if let Err(error) = waiting_again {
            self.started.store(false, Ordering::Release);
            return Err(error);
        }
        // From here a kind that is registered starts its own runner.
        let runtime = self.runtime.get_or_init(tokio::runtime::Handle::current);
        let kinds: Vec<_> = self.kinds.lock().values().cloned().collect();
        for registered in kinds {
            serve_once(runtime, self.database.clone(), registered);
        }
        self.start_unkept(runtime);
        Ok(())
    }
}

/// Does a short piece of bookkeeping that must be done for the queue to go
/// on, again where it stopped on a fault: left undone, a unit would stay
/// busy or a kind's runner end, and no later job of theirs run. A piece
/// that keeps stopping is let stop, with what it stopped on.
pub(crate) fn surely<T>(mut piece: impl FnMut() -> T) -> T {
    let mut stopped = 0;
    loop {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(&mut piece)) {
            Ok(done) => return done,
            Err(fault) if stopped == 3 => std::panic::resume_unwind(fault),
            Err(_) => stopped += 1,
        }
    }
}

/// Runs a job taken, and says what the run came to. The run is a task of
/// its own, so one that panics fails as any run fails and its end is
/// recorded. Awaited where it was taken it took that task with it: the job
/// stayed running and its unit busy until the process started again, and no
/// later job of the unit ran.
pub(crate) async fn carried(registered: &Registered, taken: Taken) -> Outcome {
    let kind = registered.kind;
    let attempt = taken.attempt;
    let began = std::time::Instant::now();
    let mut running = fastctx_platform::task::spawn((registered.run)(taken));
    let outcome = match tokio::time::timeout(kind.within, &mut running).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(stopped)) => Outcome::Failed(format!("{} stopped on a fault: {}", kind.name, fault(stopped))),
        Err(_) => {
            // Its unit is free for the next run only once this one is gone.
            running.abort();
            let _ = running.await;
            Outcome::Failed(format!("{} did not finish within {:?}", kind.name, kind.within))
        }
    };
    registered.measures.ran.record(began.elapsed());
    if matches!(outcome, Outcome::Failed(_)) {
        registered.measures.failed.add(1);
        if attempt >= kind.tries {
            registered.measures.set_aside.add(1);
        }
    }
    outcome
}

/// Starts a kind's runner unless it was started.
pub(crate) fn serve_once(runtime: &tokio::runtime::Handle, database: Database, registered: Arc<Registered>) {
    if !registered.served.swap(true, Ordering::AcqRel) {
        let _entered = runtime.enter();
        // The places outlive a runner made again after a fault: the runs it
        // began go on holding theirs.
        let places = Arc::new(Semaphore::new(registered.kind.at_once));
        fastctx_platform::lasting::spawn(move || serve(database.clone(), registered.clone(), places.clone()));
    }
}

async fn serve(database: Database, registered: Arc<Registered>, places: Arc<Semaphore>) {
    loop {
        let first = places.clone().acquire_owned().await.expect("the places are never closed");
        // Only this loop takes places, so those free now stay free until it does.
        let most = 1 + places.available_permits();
        registered.measures.looked.add(1);
        let looked = {
            let registered = registered.clone();
            database.write_relaxed(WRITE_BYTES, move |db| look(db, &registered, most)).await
        };
        match looked {
            Ok((taken, due)) if taken.is_empty() => {
                drop(first);
                let wait = match due {
                    Some(due) => Duration::from_millis((due - now()).clamp(1, IDLE.as_millis() as i64) as u64),
                    None => IDLE,
                };
                let _ = tokio::time::timeout(wait, registered.stirred.notified()).await;
            }
            Ok((taken, _)) => {
                let mut first = Some(first);
                for next in taken {
                    let place = match first.take() {
                        Some(place) => place,
                        None => places.clone().acquire_owned().await.expect("the places are never closed"),
                    };
                    fastctx_platform::task::spawn(run(database.clone(), registered.clone(), next, place));
                }
            }
            Err(_) => {
                drop(first);
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

/// Takes the earliest due jobs, `most` at most, each of a unit no job of the
/// kind runs for, and each the first asked for of those its unit waits on:
/// a unit's jobs of one kind run in the order they were asked for, whatever
/// the clock said as each was, and one that waits to be tried again keeps
/// the ones asked for after it waiting. One set aside keeps none.
fn look(db: &Connection, registered: &Registered, most: usize) -> Result<Looked> {
    let kind = registered.kind.name;
    let at = now();
    // A kind that paces its jobs looks further: one it keeps waiting is not
    // taken, and must not hide one behind it that may begin.
    let limit = if registered.kind.ready.is_some() { LOOKED_AT } else { (most * 8).min(LOOKED_AT) };
    // The units a job of the kind runs for are not looked at: those waiting
    // on them would fill what is looked at, and hide one free behind them.
    let busy_units: Vec<String> = registered.busy.lock().iter().cloned().collect();
    let busy_units = serde_json::to_string(&busy_units).unwrap_or_else(|_| "[]".to_string());
    let due: Vec<(i64, String, String, Vec<u8>, u32, i64)> = db
        .prepare_cached(
            "SELECT id, key, unit, payload, tries, due FROM jobs AS job \
             WHERE kind = ?1 AND state = ?2 AND due <= ?3 AND NOT EXISTS (\
                 SELECT 1 FROM jobs AS earlier WHERE earlier.kind = job.kind AND earlier.unit = job.unit \
                 AND earlier.state = ?2 AND earlier.id < job.id) \
             AND job.unit NOT IN (SELECT value FROM json_each(?5)) \
             ORDER BY due, id LIMIT ?4",
        )?
        .query_map(params![kind, WAITING, at, limit as i64, busy_units], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
        })?
        .collect::<fastctx_storage::rusqlite::Result<_>>()?;
    let looked = due.len();
    let mut taken = Vec::new();
    // The earliest a job due now that the kind keeps waiting may begin.
    let mut resting: Option<i64> = None;
    {
        let mut busy = registered.busy.lock();
        let mut take = db.prepare_cached("UPDATE jobs SET state = ?2, tries = tries + 1 WHERE id = ?1")?;
        let mut defer = db.prepare_cached("UPDATE jobs SET due = ?2 WHERE id = ?1 AND due < ?2")?;
        for (id, key, unit, payload, tries, was_due) in due {
            if taken.len() == most {
                break;
            }
            if busy.contains(&unit) {
                continue;
            }
            if let Some(wait) = registered.kind.ready.and_then(|ready| ready(&payload)) {
                let begins = at.saturating_add(i64::try_from(wait.as_millis()).unwrap_or(i64::MAX)).max(at + 1);
                resting = Some(resting.map_or(begins, |resting| resting.min(begins)));
                // Due from when it may begin: it leaves the head of the queue
                // until then, so one behind it that may begin now is taken
                // (codex-8cc17361), and it is written once, not each look.
                defer.execute(params![id, begins])?;
                continue;
            }
            take.execute(params![id, RUNNING])?;
            registered.measures.waited.record(Duration::from_millis((at - was_due).max(0) as u64));
            busy.insert(unit.clone());
            taken.push(Next { id, taken: Taken { key, unit, payload, attempt: tries + 1 } });
        }
    }
    if !taken.is_empty() {
        return Ok((taken, None));
    }
    // Every one looked at kept waiting, and more may be due behind them:
    // looked at again at once, those kept waiting due later now.
    if resting.is_some() && looked == limit {
        return Ok((taken, Some(at)));
    }
    // Looked at as of the same time as the jobs due, so one falling due
    // between the two is not missed (codex-955b2bcb).
    let earliest: Option<i64> = db
        .prepare_cached("SELECT MIN(due) FROM jobs WHERE kind = ?1 AND state = ?2 AND due > ?3")?
        .query_row(params![kind, WAITING, at], |row| row.get(0))?;
    let earliest = match (earliest, resting) {
        (Some(due), Some(resting)) => Some(due.min(resting)),
        (due, resting) => due.or(resting),
    };
    Ok((taken, earliest))
}

async fn run(database: Database, registered: Arc<Registered>, next: Next, place: OwnedSemaphorePermit) {
    let Next { id, taken } = next;
    let (unit, attempt) = (taken.unit.clone(), taken.attempt);
    let kind = registered.kind;
    let outcome = carried(&registered, taken).await;
    // A run's end that is not recorded leaves the job running until the
    // process starts again, so it is written until it is.
    let mut wait = BACKOFF;
    loop {
        let outcome = outcome.clone();
        match database.write_relaxed(WRITE_BYTES, move |db| finish(db, id, &outcome, attempt, kind.tries)).await {
            Ok(()) => break,
            Err(_) => {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(BACKOFF_AT_MOST);
            }
        }
    }
    surely(|| registered.busy.lock().remove(&unit));
    drop(place);
    registered.stirred.notify_one();
}

/// What a run that did not come to its end stopped on.
fn fault(stopped: tokio::task::JoinError) -> String {
    match stopped.try_into_panic() {
        Ok(panic) => panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|said| (*said).to_string()))
            .unwrap_or_else(|| "a panic".to_string()),
        Err(_) => "the run was let go".to_string(),
    }
}

/// Records how a run ended. What was asked for while it ran comes first: the
/// job waits again with that payload, whatever the run came to.
fn finish(db: &Connection, id: i64, outcome: &Outcome, attempt: u32, tries: u32) -> Result<()> {
    let asked: Option<Option<Vec<u8>>> =
        db.prepare_cached("SELECT again FROM jobs WHERE id = ?1")?.query_row([id], |row| row.get(0)).optional()?;
    let Some(asked) = asked else { return Ok(()) };
    if let Some(payload) = asked {
        db.prepare_cached(
            "UPDATE jobs SET payload = ?2, again = NULL, state = ?3, due = ?4, tries = 0, failure = NULL \
             WHERE id = ?1",
        )?
        .execute(params![id, payload, WAITING, now()])?;
        return Ok(());
    }
    match outcome {
        Outcome::Done => {
            db.prepare_cached("DELETE FROM jobs WHERE id = ?1")?.execute([id])?;
        }
        Outcome::Again { after } => {
            db.prepare_cached("UPDATE jobs SET state = ?2, due = ?3, tries = 0, failure = NULL WHERE id = ?1")?
                .execute(params![id, WAITING, now() + after.as_millis() as i64])?;
        }
        Outcome::Failed(reason) if attempt >= tries => {
            db.prepare_cached("UPDATE jobs SET state = ?2, failure = ?3 WHERE id = ?1")?
                .execute(params![id, ASIDE, reason])?;
        }
        Outcome::Failed(reason) => {
            let wait = BACKOFF.saturating_mul(1u32 << (attempt - 1).min(16)).min(BACKOFF_AT_MOST);
            db.prepare_cached("UPDATE jobs SET state = ?2, due = ?3, failure = ?4 WHERE id = ?1")?.execute(params![
                id,
                WAITING,
                now() + wait.as_millis() as i64,
                reason
            ])?;
        }
    }
    Ok(())
}
