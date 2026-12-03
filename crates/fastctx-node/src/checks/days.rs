//! The node's measures of its own work a day at a time
//! (`fastctx_types::checks::Day`): each time the process writes its counts
//! down, what its readings gained since it last did is added to the day it
//! is then, in UTC. Each process adds only its own gains, so days add up
//! across restarts and across processes that ran in the same day.

use fastctx_types::checks::{Day, Spread, Writer};
use fastctx_types::readings::{Readings, Timing};
use std::collections::BTreeMap;

/// Days kept in the file; a machine tells the latest `checks::DAYS`.
pub(super) const KEPT: usize = 14;
/// Kinds of work kept by name each day; the rest are added up as `other`.
const WRITERS: usize = 32;
const OTHER: &str = "other";

/// The day it is now, in UTC.
pub(super) fn today() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%d").to_string()
}

/// Adds what `now` gained over `earlier`, two readings of this process, to
/// the day `today` among `days`: the latest last, at most `KEPT` of them.
pub(super) fn add(days: &mut Vec<Day>, earlier: Option<&Readings>, now: &Readings, today: &str) {
    let gained = match earlier {
        Some(earlier) => now.since(earlier),
        None => now.clone(),
    };
    let at = match days.iter().position(|day| day.day == today) {
        Some(at) => at,
        None => {
            days.push(Day { day: today.to_string(), ..Day::default() });
            days.sort_by(|a, b| a.day.cmp(&b.day));
            days.iter().position(|day| day.day == today).unwrap_or(days.len() - 1)
        }
    };
    fold(&mut days[at], &gained);
    let over = days.len().saturating_sub(KEPT);
    days.drain(..over);
}

/// Adds `gained`, what readings gained over a stretch, to `day`.
fn fold(day: &mut Day, gained: &Readings) {
    for timing in &gained.timings {
        let spread = spread(timing);
        if spread.count == 0 {
            continue;
        }
        let name = timing.name.as_str();
        if let Some(lock) = name.strip_prefix("lock.") {
            day.holds.entry(lock.to_string()).or_default().add(&spread);
        } else if name == "locks.shared" {
            day.holds.entry("shared".to_string()).or_default().add(&spread);
        } else if let Some(file) = name.strip_prefix("storage.").and_then(|rest| rest.strip_suffix(".commit")) {
            day.databases.entry(file.to_string()).or_default().commit.add(&spread);
        } else if name.starts_with("owner.") {
            day.owner_times.entry(name.to_string()).or_default().add(&spread);
        }
    }
    let mut writers: BTreeMap<String, Writer> =
        day.writers.drain(..).map(|writer| (writer.what.clone(), writer)).collect();
    for count in gained.counts.iter().filter(|count| count.value > 0) {
        let (name, value) = (count.name.as_str(), count.value);
        if let Some(key) = name.strip_prefix("doing.held_through.") {
            *day.held_through.entry(key.to_string()).or_default() += value;
        } else if let Some(rest) = name.strip_prefix("storage.") {
            database(day, rest, value);
        } else if let Some(rest) = name.strip_prefix("cost.") {
            work(&mut writers, rest, value);
        } else if name == "content.frame_bytes" {
            day.frame_bytes += value;
        } else if name == "content.object_bytes" {
            day.object_bytes += value;
        } else if name.starts_with("owner.") {
            *day.owner_counts.entry(name.to_string()).or_default() += value;
        }
    }
    for level in &gained.levels {
        if let Some(file) = level.name.strip_prefix("storage.").and_then(|rest| rest.strip_suffix(".page_bytes"))
            && level.value > 0
        {
            day.databases.entry(file.to_string()).or_default().page_bytes = level.value.unsigned_abs();
        }
    }
    day.writers = most(writers);
}

fn spread(timing: &Timing) -> Spread {
    Spread { count: timing.count, sum_us: timing.sum_us, max_us: timing.max_us, buckets: timing.buckets.clone() }
}

/// `rest` is `<file>.<measure>` or `<file>.rows.<table>` of a database's
/// counter.
fn database(day: &mut Day, rest: &str, value: u64) {
    if let Some((file, table)) = rest.split_once(".rows.") {
        *day.databases.entry(file.to_string()).or_default().rows.entry(table.to_string()).or_default() += value;
        return;
    }
    let Some((file, measure)) = rest.rsplit_once('.') else { return };
    let database = day.databases.entry(file.to_string()).or_default();
    match measure {
        "operations" => database.writes += value,
        "commits" => database.commits += value,
        "log_pages" => database.log_pages += value,
        "read_pages" => database.read_pages += value,
        _ => {}
    }
}

/// `rest` is `<what>.<measure>` of what work cost (`fastctx_platform::cost`):
/// a call's kind with who asked, or where a task began. Work is kept by its
/// kind alone, whoever asked.
fn work(writers: &mut BTreeMap<String, Writer>, rest: &str, value: u64) {
    let Some((what, measure)) = rest.rsplit_once('.') else { return };
    let kind = what.rsplit_once(" from ").or_else(|| what.rsplit_once(" by ")).map_or(what, |(kind, _)| kind);
    let writer =
        writers.entry(kind.to_string()).or_insert_with(|| Writer { what: kind.to_string(), ..Writer::default() });
    match measure {
        "database_writes" => writer.writes += value,
        "disk_waits" => writer.disk_waits += value,
        "task_us" => writer.task_us += value,
        "blocking_us" => writer.blocking_us += value,
        "read_bytes" => writer.read_bytes += value,
        _ => {}
    }
}

/// The kinds of work that wrote most, then those that took longest, at most
/// `WRITERS` by name and the rest added up as `other`; none that did nothing.
fn most(writers: BTreeMap<String, Writer>) -> Vec<Writer> {
    let mut writers: Vec<Writer> = writers
        .into_values()
        .filter(|writer| {
            writer.writes + writer.disk_waits + writer.task_us + writer.blocking_us + writer.read_bytes > 0
        })
        .collect();
    writers.sort_by(|a, b| {
        b.writes.cmp(&a.writes).then_with(|| (b.task_us + b.blocking_us).cmp(&(a.task_us + a.blocking_us)))
    });
    let mut other = Writer { what: OTHER.to_string(), ..Writer::default() };
    let mut kept = Vec::with_capacity(WRITERS + 1);
    for writer in writers {
        if writer.what == OTHER || kept.len() >= WRITERS {
            other.writes += writer.writes;
            other.disk_waits += writer.disk_waits;
            other.task_us += writer.task_us;
            other.blocking_us += writer.blocking_us;
            other.read_bytes += writer.read_bytes;
        } else {
            kept.push(writer);
        }
    }
    if other.writes + other.task_us + other.blocking_us + other.read_bytes > 0 {
        kept.push(other);
    }
    kept
}
