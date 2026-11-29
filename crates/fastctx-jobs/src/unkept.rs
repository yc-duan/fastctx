//! Jobs kept in memory alone, for work that needs no record of having been
//! asked for.
//!
//! A job in the table is written three times for one run: as it is asked
//! for, as it is taken, as it ends. That buys one thing, a process that
//! stops still knowing what was asked of it. Some kinds never needed it:
//! what they do is found again from what is recorded elsewhere, and each
//! start of the service asks for it anew (a timeline is brought to its
//! history, waiting controls are drained, waiting words handed over). Those
//! are kept here. They run by the same rules as the table's — a few of a
//! kind at once, one of a unit at a time, again after a failure with a
//! growing wait, set aside when they keep failing, asked for again while
//! one runs running once more — and write nothing.

use crate::run::{BACKOFF, BACKOFF_AT_MOST, IDLE, carried, surely};
use crate::{Job, Jobs, Kind, Outcome, Registered, Run, Taken};
use fastctx_platform::sync::Mutex;
use fastctx_storage::Database;
use fastctx_storage::rusqlite::params;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// When a job asked for is due, as the table's ways of submitting have it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Now, whatever it waited for (`submit`).
    Now,
    /// No sooner than this from now; one waiting for later keeps its time
    /// (`submit_after`).
    After(Duration),
    /// This from now at the latest; one waiting for sooner keeps its time
    /// (`submit_within`).
    Within(Duration),
    /// This from now, unless one waits already, which is left as it is
    /// (`submit_unless_waiting`).
    UnlessWaiting(Duration),
}

/// One kind's jobs in memory and what runs them.
pub(crate) struct Unkept {
    registered: Arc<Registered>,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// By key.
    jobs: HashMap<String, Entry>,
    /// How many were asked for so far: the order of asking.
    asked: u64,
}

struct Entry {
    unit: String,
    payload: Vec<u8>,
    state: State,
    due: Instant,
    /// Runs begun since it was last asked for.
    tries: u32,
    order: u64,
    /// What was asked for while it ran.
    again: Option<Vec<u8>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Running,
    Aside,
}

/// A job taken to be run: which asking of its key it is.
struct Next {
    order: u64,
    taken: Taken,
}

impl Jobs {
    /// Names what runs a kind whose jobs are kept in memory alone, asked for
    /// with `ask_unkept`. Jobs of the kind an earlier release left in the
    /// table are taken out of it and asked for here, once the jobs start.
    pub fn register_unkept(&self, kind: Kind, run: Run) {
        assert!(kind.at_once > 0 && kind.tries > 0, "a kind runs at least one job, at least once");
        assert!(kind.ready.is_none(), "a kind kept in memory paces nothing");
        let unkept = Arc::new(Unkept { registered: self.registered(kind, run), held: Mutex::default() });
        let known = self.unkept.lock().insert(kind.name, unkept.clone());
        assert!(known.is_none(), "the job kind {} is registered twice", kind.name);
        if let Some(runtime) = self.runtime.get() {
            serve_once(runtime, self.database.clone(), unkept);
        }
    }

    /// Asks for a job of a kind kept in memory; false, and nothing done,
    /// when its kind is kept in the table, where `submit` asks for it.
    pub fn ask_unkept(&self, job: &Job, when: When) -> bool {
        let Some(unkept) = self.unkept.lock().get(job.kind).cloned() else { return false };
        unkept.ask(job, when);
        true
    }

    /// Whether a job of a kind kept in memory is set to run: one of this key
    /// waits or runs. None for a kind kept in the table, whose jobs are
    /// there to be read.
    pub fn unkept_set(&self, kind: &str, key: &str) -> Option<bool> {
        let unkept = self.unkept.lock().get(kind).cloned()?;
        let held = unkept.held.lock();
        Some(held.jobs.get(key).is_some_and(|entry| entry.state != State::Aside))
    }

    /// Drops a unit's jobs kept in memory, as `forget` drops those of the
    /// table: one running then finishes into nothing.
    pub fn forget_unkept(&self, unit: &str) {
        let kinds: Vec<Arc<Unkept>> = self.unkept.lock().values().cloned().collect();
        for unkept in kinds {
            unkept.held.lock().jobs.retain(|_, entry| entry.unit != unit);
        }
    }

    /// Starts the runners of the kinds kept in memory.
    pub(crate) fn start_unkept(&self, runtime: &tokio::runtime::Handle) {
        let kinds: Vec<Arc<Unkept>> = self.unkept.lock().values().cloned().collect();
        for unkept in kinds {
            serve_once(runtime, self.database.clone(), unkept);
        }
    }

    /// Brings the measures of the kinds kept in memory up to now.
    pub(crate) fn measure_unkept(&self) {
        let kinds: Vec<Arc<Unkept>> = self.unkept.lock().values().cloned().collect();
        let now = Instant::now();
        for unkept in kinds {
            let (mut waiting, mut running, mut aside, mut oldest) = (0, 0, 0, Duration::ZERO);
            for entry in unkept.held.lock().jobs.values() {
                match entry.state {
                    State::Waiting => {
                        waiting += 1;
                        oldest = oldest.max(now.saturating_duration_since(entry.due));
                    }
                    State::Running => running += 1,
                    State::Aside => aside += 1,
                }
            }
            unkept.registered.measures.held(waiting, running, aside, oldest.as_millis() as i64);
        }
    }
}

/// Starts a kind's runner unless it was started.
fn serve_once(runtime: &tokio::runtime::Handle, database: Database, unkept: Arc<Unkept>) {
    if !unkept.registered.served.swap(true, Ordering::AcqRel) {
        let _entered = runtime.enter();
        // The places outlive a runner made again after a fault: the runs it
        // began go on holding theirs.
        let places = Arc::new(Semaphore::new(unkept.registered.kind.at_once));
        fastctx_platform::lasting::spawn(move || {
            let (unkept, database, places) = (unkept.clone(), database.clone(), places.clone());
            async move {
                unkept.adopt(&database).await;
                serve(unkept, places).await;
            }
        });
    }
}

async fn serve(unkept: Arc<Unkept>, places: Arc<Semaphore>) {
    let registered = unkept.registered.clone();
    loop {
        let first = places.clone().acquire_owned().await.expect("the places are never closed");
        // Only this loop takes places, so those free now stay free until it does.
        let most = 1 + places.available_permits();
        registered.measures.looked.add(1);
        let (taken, due) = surely(|| unkept.look(most));
        if taken.is_empty() {
            drop(first);
            let wait = due.map_or(IDLE, |due| {
                due.saturating_duration_since(Instant::now()).clamp(Duration::from_millis(1), IDLE)
            });
            let _ = tokio::time::timeout(wait, registered.stirred.notified()).await;
            continue;
        }
        let mut first = Some(first);
        for next in taken {
            let place = match first.take() {
                Some(place) => place,
                None => places.clone().acquire_owned().await.expect("the places are never closed"),
            };
            fastctx_platform::task::spawn(run(unkept.clone(), next, place));
        }
    }
}

async fn run(unkept: Arc<Unkept>, next: Next, place: OwnedSemaphorePermit) {
    let Next { order, taken } = next;
    let (key, unit, attempt) = (taken.key.clone(), taken.unit.clone(), taken.attempt);
    let registered = unkept.registered.clone();
    let outcome = carried(&registered, taken).await;
    surely(|| unkept.finish(&key, order, &outcome, attempt));
    surely(|| registered.busy.lock().remove(&unit));
    drop(place);
    registered.stirred.notify_one();
}

impl Unkept {
    fn ask(&self, job: &Job, when: When) {
        // Asked for in memory, it is asked for nowhere else: not lost to a
        // fault the asking could go on after.
        surely(|| self.asked(job, when, Instant::now()));
        self.registered.stirred.notify_one();
    }

    fn asked(&self, job: &Job, when: When, now: Instant) {
        let mut held = self.held.lock();
        let known = held.jobs.get(&job.key).map(|entry| (entry.state, entry.due));
        if matches!((when, known), (When::UnlessWaiting(_), Some((State::Waiting, _)))) {
            return;
        }
        held.asked += 1;
        let order = held.asked;
        let entry = held.jobs.entry(job.key.clone()).or_insert_with(|| Entry {
            unit: job.unit.clone(),
            payload: Vec::new(),
            state: State::Aside,
            due: now,
            tries: 0,
            order,
            again: None,
        });
        if entry.state == State::Running {
            // Run once more with this after; when is not its to say.
            entry.again = Some(job.payload.clone());
            return;
        }
        entry.payload = job.payload.clone();
        entry.state = State::Waiting;
        entry.tries = 0;
        entry.again = None;
        entry.due = match (when, known) {
            (When::Now, _) => now,
            (When::After(wait), Some((_, due))) => due.max(now + wait),
            (When::Within(wait), Some((State::Waiting, due))) => due.min(now + wait),
            (When::After(wait) | When::Within(wait) | When::UnlessWaiting(wait), _) => now + wait,
        };
    }

    /// Takes the earliest due jobs, `most` at most, each of a unit no job of
    /// the kind runs for and the first asked for of those its unit waits on;
    /// when none is taken, when the earliest of them falls due.
    fn look(&self, most: usize) -> (Vec<Next>, Option<Instant>) {
        let now = Instant::now();
        let mut held = self.held.lock();
        let mut busy = self.registered.busy.lock();
        // The first asked for of each unit's waiting jobs.
        let mut heads: HashMap<&str, (u64, Instant, &str)> = HashMap::new();
        for (key, entry) in &held.jobs {
            if entry.state != State::Waiting || busy.contains(&entry.unit) {
                continue;
            }
            let head = heads.entry(&entry.unit).or_insert((entry.order, entry.due, key));
            if entry.order < head.0 {
                *head = (entry.order, entry.due, key);
            }
        }
        let earliest = heads.values().map(|(_, due, _)| *due).min();
        let mut due: Vec<(Instant, u64, String)> = heads
            .into_values()
            .filter(|(_, due, _)| *due <= now)
            .map(|(order, due, key)| (due, order, key.to_string()))
            .collect();
        due.sort();
        due.truncate(most);
        let mut taken = Vec::with_capacity(due.len());
        for (was_due, _, key) in due {
            let Some(entry) = held.jobs.get_mut(&key) else { continue };
            entry.state = State::Running;
            entry.tries += 1;
            self.registered.measures.waited.record(now.saturating_duration_since(was_due));
            busy.insert(entry.unit.clone());
            taken.push(Next {
                order: entry.order,
                taken: Taken { key, unit: entry.unit.clone(), payload: entry.payload.clone(), attempt: entry.tries },
            });
        }
        let due = if taken.is_empty() { earliest } else { None };
        (taken, due)
    }

    /// Records how a run ended. What was asked for while it ran comes first:
    /// the job waits again with that payload, whatever the run came to. One
    /// forgotten meanwhile, or forgotten and asked for anew, is left alone.
    fn finish(&self, key: &str, order: u64, outcome: &Outcome, attempt: u32) {
        let now = Instant::now();
        let mut held = self.held.lock();
        let Some(entry) = held.jobs.get_mut(key).filter(|entry| entry.order == order && entry.state == State::Running)
        else {
            return;
        };
        if let Some(payload) = entry.again.take() {
            entry.payload = payload;
            entry.state = State::Waiting;
            entry.due = now;
            entry.tries = 0;
            return;
        }
        match outcome {
            Outcome::Done => {
                held.jobs.remove(key);
            }
            Outcome::Again { after } => {
                entry.state = State::Waiting;
                entry.due = now + *after;
                entry.tries = 0;
            }
            Outcome::Failed(_) if attempt >= self.registered.kind.tries => entry.state = State::Aside,
            Outcome::Failed(_) => {
                entry.state = State::Waiting;
                entry.due = now + BACKOFF.saturating_mul(1u32 << (attempt - 1).min(16)).min(BACKOFF_AT_MOST);
            }
        }
    }

    /// Takes the kind's jobs an earlier release left in the table out of it
    /// and asks for them here. Where the table cannot be written they stay,
    /// and whatever asks for the work anew asks here.
    async fn adopt(&self, database: &Database) {
        let kind = self.registered.kind.name;
        let left = database
            .write_relaxed(512, move |db| {
                let rows: Vec<(String, String, Vec<u8>)> = db
                    .prepare_cached("DELETE FROM jobs WHERE kind = ?1 RETURNING key, unit, payload")?
                    .query_map(params![kind], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<fastctx_storage::rusqlite::Result<_>>()?;
                Ok(rows)
            })
            .await;
        for (key, unit, payload) in left.unwrap_or_default() {
            self.ask(&Job { kind, key, unit, payload }, When::Now);
        }
    }
}
