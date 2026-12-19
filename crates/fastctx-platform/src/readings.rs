//! The process's measures of itself (`specs/world-engine.md`, 量与告警):
//! counts, current values, and timings in fixed buckets, kept in atomics so
//! that a hot path neither allocates nor waits.
//!
//! A measure is registered once by name and lives as long as the process;
//! a caller on a hot path keeps the reference it got in a static.

use crate::sync::Mutex;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use fastctx_types::readings::{Count, Level, Readings, Timing as TimingReading, percentile};

pub struct Counter(AtomicU64);

impl Counter {
    pub fn add(&self, n: u64) {
        self.0.fetch_add(n, Ordering::Relaxed);
    }

    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

pub struct Gauge(AtomicI64);

impl Gauge {
    pub fn set(&self, value: i64) {
        self.0.store(value, Ordering::Relaxed);
    }

    pub fn add(&self, delta: i64) {
        self.0.fetch_add(delta, Ordering::Relaxed);
    }

    /// Keeps the largest value observed since this gauge was created or reset.
    pub fn observe_max(&self, value: i64) {
        self.0.fetch_max(value, Ordering::Relaxed);
    }

    pub fn get(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Upper bounds of the buckets, in microseconds; the last takes the rest.
const BOUNDS_US: [u64; 19] = [
    50,
    100,
    250,
    500,
    1_000,
    2_500,
    5_000,
    10_000,
    25_000,
    50_000,
    100_000,
    250_000,
    500_000,
    1_000_000,
    2_500_000,
    5_000_000,
    10_000_000,
    30_000_000,
    u64::MAX,
];

pub struct Timing {
    buckets: [AtomicU64; BOUNDS_US.len()],
    count: AtomicU64,
    sum_us: AtomicU64,
    max_us: AtomicU64,
}

impl Timing {
    fn new() -> Self {
        Self {
            buckets: std::array::from_fn(|_| AtomicU64::new(0)),
            count: AtomicU64::new(0),
            sum_us: AtomicU64::new(0),
            max_us: AtomicU64::new(0),
        }
    }

    pub fn record(&self, took: Duration) {
        let us = u64::try_from(took.as_micros()).unwrap_or(u64::MAX);
        let bucket = BOUNDS_US.iter().position(|bound| us <= *bound).unwrap_or(BOUNDS_US.len() - 1);
        self.buckets[bucket].fetch_add(1, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
        self.sum_us.fetch_add(us, Ordering::Relaxed);
        self.max_us.fetch_max(us, Ordering::Relaxed);
    }

    fn reading(&self, name: &str) -> TimingReading {
        let buckets: Vec<u64> = self.buckets.iter().map(|bucket| bucket.load(Ordering::Relaxed)).collect();
        let count: u64 = buckets.iter().sum();
        let max_us = self.max_us.load(Ordering::Relaxed);
        let sum_us = self.sum_us.load(Ordering::Relaxed);
        TimingReading {
            name: name.to_string(),
            count,
            p50_us: percentile(&BOUNDS_US, &buckets, max_us, 0.5),
            p99_us: percentile(&BOUNDS_US, &buckets, max_us, 0.99),
            max_us,
            mean_us: sum_us.checked_div(count).unwrap_or(0),
            sum_us,
            buckets,
        }
    }
}

enum Measure {
    Counter(&'static Counter),
    Gauge(&'static Gauge),
    Timing(&'static Timing),
}

static MEASURES: LazyLock<Mutex<BTreeMap<&'static str, Measure>>> = LazyLock::new(Default::default);

fn measures() -> std::sync::MutexGuard<'static, BTreeMap<&'static str, Measure>> {
    MEASURES.lock()
}

/// The counter named `name`. A name registered as another kind of measure
/// is a mistake in the code, so it stops the process there.
pub fn counter(name: &'static str) -> &'static Counter {
    let mut measures = measures();
    match measures.entry(name).or_insert_with(|| Measure::Counter(Box::leak(Box::new(Counter(AtomicU64::new(0)))))) {
        Measure::Counter(counter) => counter,
        _ => panic!("the measure {name} is not a counter"),
    }
}

pub fn gauge(name: &'static str) -> &'static Gauge {
    let mut measures = measures();
    match measures.entry(name).or_insert_with(|| Measure::Gauge(Box::leak(Box::new(Gauge(AtomicI64::new(0)))))) {
        Measure::Gauge(gauge) => gauge,
        _ => panic!("the measure {name} is not a gauge"),
    }
}

pub fn timing(name: &'static str) -> &'static Timing {
    let mut measures = measures();
    match measures.entry(name).or_insert_with(|| Measure::Timing(Box::leak(Box::new(Timing::new())))) {
        Measure::Timing(timing) => timing,
        _ => panic!("the measure {name} is not a timing"),
    }
}

/// Kinds kept in one family of timings named as the program runs; past it,
/// the rest share the family's `other`.
const KINDS: usize = 256;

/// The counter named `family.kind`, with the same bounded kind registry as
/// dynamic timings. Kinds beyond the first 256 share the family's `other`.
pub fn counter_of(family: &'static str, kind: &str) -> &'static Counter {
    static NAMED: LazyLock<Mutex<HashMap<&'static str, HashMap<String, &'static Counter>>>> =
        LazyLock::new(Default::default);
    let mut named = NAMED.lock();
    let kinds = named.entry(family).or_default();
    if let Some(counter) = kinds.get(kind) {
        return counter;
    }
    let kind = if kinds.len() < KINDS { kind } else { "other" };
    if let Some(counter) = kinds.get(kind) {
        return counter;
    }
    let made = counter(Box::leak(format!("{family}.{kind}").into_boxed_str()));
    kinds.insert(kind.to_string(), made);
    made
}

/// The timing named `family.kind`, for what is known only as the program
/// runs, such as a lock's name or a call's kind.
pub fn timing_of(family: &'static str, kind: &str) -> &'static Timing {
    static NAMED: LazyLock<Mutex<HashMap<&'static str, HashMap<String, &'static Timing>>>> =
        LazyLock::new(Default::default);
    let mut named = NAMED.lock();
    let kinds = named.entry(family).or_default();
    if let Some(timing) = kinds.get(kind) {
        return timing;
    }
    let kind = if kinds.len() < KINDS { kind } else { "other" };
    if let Some(timing) = kinds.get(kind) {
        return timing;
    }
    let made = timing(Box::leak(format!("{family}.{kind}").into_boxed_str()));
    kinds.insert(kind.to_string(), made);
    made
}

/// The bytes of memory this process has resident now, `-1` where that is
/// not known.
fn resident() -> &'static Gauge {
    static RESIDENT: LazyLock<&'static Gauge> = LazyLock::new(|| gauge("process.resident"));
    &RESIDENT
}

/// Every measure as it stands, with the violations so far.
pub fn snapshot() -> Readings {
    resident().set(crate::memory::resident().map_or(-1, |bytes| i64::try_from(bytes).unwrap_or(i64::MAX)));
    let mut readings = Readings { bounds_us: BOUNDS_US.to_vec(), ..Readings::default() };
    for (name, measure) in measures().iter() {
        match measure {
            Measure::Counter(counter) => readings.counts.push(Count { name: name.to_string(), value: counter.get() }),
            Measure::Gauge(gauge) => readings.levels.push(Level { name: name.to_string(), value: gauge.get() }),
            Measure::Timing(timing) => readings.timings.push(timing.reading(name)),
        }
    }
    readings.violations = crate::conduct::snapshot();
    readings.violations_total = crate::conduct::total();
    readings
}
