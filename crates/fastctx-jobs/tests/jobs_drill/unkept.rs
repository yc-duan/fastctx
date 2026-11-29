//! Jobs kept in memory alone run by the rules of those in the table: every
//! one asked for is done, one of a unit at a time and a few of a kind at
//! once; asking again merges; failures are tried again and set aside; a run
//! that panics fails as any other. None of it is written: the database
//! commits nothing while they are asked for and run. What an earlier
//! release left in the table for such a kind is taken over.

use super::{Outcome_, job};
use fastctx_jobs::{Jobs, Kind, Outcome, Run, Taken, When};
use fastctx_platform::sync::Mutex;
use fastctx_storage::Database;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const ASKED: usize = 5_000;
const UNITS: usize = 100;
const AT_ONCE: usize = 8;
/// Jobs of a few units, fewer than run at once, each run long enough to be
/// met by the next.
const CROWDED: usize = 400;
const CROWDED_UNITS: usize = 4;

/// A run as it was taken: which try, with what payload.
type Ran = (u32, Vec<u8>);

#[derive(Default)]
struct Seen {
    /// Each run, by key.
    ran: Mutex<HashMap<String, Vec<Ran>>>,
    now: AtomicUsize,
    most: AtomicUsize,
    by_unit: Mutex<HashMap<String, usize>>,
    overlapped: AtomicUsize,
}

impl Seen {
    fn runs(&self, key: &str) -> Vec<Ran> {
        self.ran.lock().get(key).cloned().unwrap_or_default()
    }
}

/// How many transactions the drill's database committed so far.
fn commits() -> u64 {
    fastctx_platform::readings::snapshot()
        .counts
        .iter()
        .find(|count| count.name == "storage.jobs.commits")
        .map_or(0, |count| count.value)
}

async fn until(what: &str, within: Duration, mut met: impl FnMut() -> bool) -> Outcome_<()> {
    let began = Instant::now();
    while !met() {
        if began.elapsed() > within {
            return Err(format!("{what}: not within {within:?}").into());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    Ok(())
}

pub async fn drill(jobs: &Arc<Jobs>, database: &Database) -> Outcome_<()> {
    let seen = Arc::new(Seen::default());
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let (watched, held) = (seen.clone(), gate.clone());
    // What a key begins with says how its runs go.
    let light: Run = Arc::new(move |taken: Taken| {
        let (seen, held) = (watched.clone(), held.clone());
        Box::pin(async move {
            let now = seen.now.fetch_add(1, Ordering::AcqRel) + 1;
            seen.most.fetch_max(now, Ordering::AcqRel);
            {
                let mut by_unit = seen.by_unit.lock();
                let running = by_unit.entry(taken.unit.clone()).or_insert(0);
                *running += 1;
                if *running > 1 {
                    seen.overlapped.fetch_add(1, Ordering::AcqRel);
                }
            }
            seen.ran.lock().entry(taken.key.clone()).or_default().push((taken.attempt, taken.payload.clone()));
            if taken.key.starts_with("held") {
                held.acquire().await.expect("the gate stays open").forget();
            } else if taken.key.starts_with("crowded") {
                // A timer would measure the timer; many turns of the runtime make the run last.
                for _ in 0..200 {
                    tokio::task::yield_now().await;
                }
            } else {
                tokio::task::yield_now().await;
            }
            *seen.by_unit.lock().get_mut(&taken.unit).expect("counted") -= 1;
            seen.now.fetch_sub(1, Ordering::AcqRel);
            assert!(!taken.key.starts_with("faulty") || taken.attempt > 1, "the drill's first run stops on a fault");
            if taken.key.starts_with("failing") {
                return Outcome::Failed("it cannot be done".into());
            }
            Outcome::Done
        })
    });

    // What an earlier release left in the table is taken over as the kind is named.
    database
        .write(1024, |db| {
            for key in ["left-1", "left-2", "left-3"] {
                fastctx_jobs::submit(db, &job("light", key, key, b"left"))?;
            }
            Ok(())
        })
        .await?;
    jobs.register_unkept(
        Kind { name: "light", at_once: AT_ONCE, within: Duration::from_secs(5), tries: 3, ready: None },
        light,
    );
    until("jobs left in the table are run", Duration::from_secs(10), || {
        ["left-1", "left-2", "left-3"].iter().all(|key| seen.runs(key) == [(1, b"left".to_vec())])
    })
    .await?;
    if super::waiting(database, "light").await? != 0 {
        return Err("jobs taken over from the table stayed in it".into());
    }
    if jobs.ask_unkept(&job("count", "x", "x", b""), When::Now) {
        return Err("a kind kept in the table was asked for in memory".into());
    }

    // Every job runs once, one of a unit at a time, a few of the kind at once, and nothing is written.
    let committed = commits();
    for index in 0..ASKED {
        jobs.ask_unkept(&job("light", format!("k{index}"), format!("u{}", index % UNITS), b"once"), When::Now);
    }
    until("every job asked for runs", Duration::from_secs(60), || {
        seen.ran.lock().keys().filter(|key| key.starts_with('k')).count() == ASKED
    })
    .await?;
    until("their runs end", Duration::from_secs(10), || seen.now.load(Ordering::Acquire) == 0).await?;
    if let Some(key) = (0..ASKED).map(|index| format!("k{index}")).find(|key| seen.runs(key).len() != 1) {
        return Err(format!("{key} ran {} times", seen.runs(&key).len()).into());
    }
    if seen.overlapped.load(Ordering::Acquire) != 0 {
        return Err("two jobs of one unit ran at once".into());
    }
    let most = seen.most.load(Ordering::Acquire);
    if !(2..=AT_ONCE).contains(&most) {
        return Err(format!("{most} ran at once, of {AT_ONCE} allowed").into());
    }
    if commits() != committed {
        return Err(format!("{} transactions were committed for jobs kept in memory", commits() - committed).into());
    }

    // More places than units: a unit's next job waits for the one that runs, so no more run at once
    // than there are units.
    seen.most.store(0, Ordering::Release);
    for index in 0..CROWDED {
        jobs.ask_unkept(
            &job("light", format!("crowded{index}"), format!("crowd{}", index % CROWDED_UNITS), b""),
            When::Now,
        );
    }
    until("every job of the crowded units runs", Duration::from_secs(60), || {
        seen.ran.lock().keys().filter(|key| key.starts_with("crowded")).count() == CROWDED
            && seen.now.load(Ordering::Acquire) == 0
    })
    .await?;
    let most = seen.most.load(Ordering::Acquire);
    if seen.overlapped.load(Ordering::Acquire) != 0 || most > CROWDED_UNITS {
        return Err(format!(
            "{most} jobs of {CROWDED_UNITS} units ran at once, {} times two of one unit",
            seen.overlapped.load(Ordering::Acquire)
        )
        .into());
    }

    // Asked again while it waits it is one job with what was asked last; asked while it runs, it runs once more.
    jobs.ask_unkept(&job("light", "held", "held", b"first"), When::Now);
    until("the held job begins", Duration::from_secs(5), || seen.runs("held").len() == 1).await?;
    for payload in [b"second".as_slice(), b"third"] {
        jobs.ask_unkept(&job("light", "held", "held", payload), When::Now);
    }
    gate.add_permits(2);
    until("the held job runs once more", Duration::from_secs(5), || seen.runs("held").len() == 2).await?;
    tokio::time::sleep(Duration::from_millis(100)).await;
    if seen.runs("held") != [(1, b"first".to_vec()), (1, b"third".to_vec())] {
        return Err(format!("asked again while it ran, it ran as {:?}", seen.runs("held")).into());
    }

    // Failures are tried again, then set aside until asked for again.
    jobs.ask_unkept(&job("light", "failing", "failing", b""), When::Now);
    until("a failing job is tried three times", Duration::from_secs(10), || seen.runs("failing").len() == 3).await?;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    if seen.runs("failing").iter().map(|(attempt, _)| *attempt).collect::<Vec<_>>() != [1, 2, 3] {
        return Err(format!("a failing job ran as {:?}", seen.runs("failing")).into());
    }
    jobs.ask_unkept(&job("light", "failing", "failing", b""), When::Now);
    until("one set aside runs when asked for again", Duration::from_secs(5), || {
        seen.runs("failing").get(3).is_some_and(|(attempt, _)| *attempt == 1)
    })
    .await?;

    // A run that panics fails as any other: tried again, and its unit is free after.
    jobs.ask_unkept(&job("light", "faulty", "faulty", b""), When::Now);
    until("a run that panicked is tried again", Duration::from_secs(5), || {
        seen.runs("faulty").iter().map(|(attempt, _)| *attempt).eq([1, 2])
    })
    .await?;
    jobs.ask_unkept(&job("light", "faulty-after", "faulty", b""), When::Now);
    until("the unit of a run that panicked is free", Duration::from_secs(5), || {
        seen.runs("faulty-after").last().is_some_and(|(attempt, _)| *attempt == 2)
    })
    .await?;

    // When it is due: no sooner than asked, brought on by one that asks for sooner, left alone by one
    // that asks unless it waits; a unit's jobs forgotten do not run.
    let began = Instant::now();
    jobs.ask_unkept(&job("light", "later", "later", b""), When::After(Duration::from_millis(300)));
    jobs.ask_unkept(&job("light", "later", "later", b""), When::After(Duration::ZERO));
    jobs.ask_unkept(&job("light", "sooner", "sooner", b""), When::After(Duration::from_secs(3600)));
    jobs.ask_unkept(&job("light", "sooner", "sooner", b""), When::Within(Duration::from_millis(50)));
    jobs.ask_unkept(&job("light", "kept", "kept", b"first"), When::UnlessWaiting(Duration::from_secs(3600)));
    jobs.ask_unkept(&job("light", "kept", "kept", b"second"), When::UnlessWaiting(Duration::ZERO));
    jobs.ask_unkept(&job("light", "gone", "gone", b""), When::After(Duration::from_millis(200)));
    jobs.forget_unkept("gone");
    until("a job asked for no sooner than a while runs", Duration::from_secs(5), || seen.runs("later").len() == 1)
        .await?;
    if began.elapsed() < Duration::from_millis(300) {
        return Err(format!("a job due in 300 ms ran after {:?}", began.elapsed()).into());
    }
    until("a job brought on runs", Duration::from_secs(5), || seen.runs("sooner").len() == 1).await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    if !seen.runs("kept").is_empty() || !seen.runs("gone").is_empty() {
        return Err("a job that waits an hour, or one forgotten, ran".into());
    }
    Ok(())
}
