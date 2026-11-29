//! Each past day of a usage ledger as a report reads it (`super::history`),
//! kept beside the day files so that the first report after the node starts
//! reads these, not every row of the ledger again: a login in steady use
//! writes megabytes of rows a day, its day's index a tenth of that.
//!
//! It is derived, as the checkpoint is (`super::checkpoint`). The index of a
//! day file that has since changed, by its length or the time it was last
//! written, or one that cannot be read, is passed over, and the day is read
//! from its file and indexed again. Once in each life of a ledger's book,
//! one of the days read from the index is read from its file as well and the
//! two held against each other: where they differ, that is counted
//! (`usage.day_index.differed`), the index is put aside and the book reads
//! its files alone from then on.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::UNIX_EPOCH;

use fastctx_platform::readings::{Counter, counter};
use fastctx_types::access::HubAccount;
use fastctx_types::usage::{KindsUsd, Tokens, Usd};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::history::Day;
use super::ledger::{Entry, Use};

/// The directory of the index, beside the day files.
const DIR: &str = "days";
const VERSION: u32 = 1;

static READ: LazyLock<&'static Counter> = LazyLock::new(|| counter("usage.day_index.read"));
static MADE: LazyLock<&'static Counter> = LazyLock::new(|| counter("usage.day_index.made"));
pub(super) static CHECKED: LazyLock<&'static Counter> = LazyLock::new(|| counter("usage.day_index.checked"));
pub(super) static DIFFERED: LazyLock<&'static Counter> = LazyLock::new(|| counter("usage.day_index.differed"));

/// A day file as it stood when it was read: its length, and when it was
/// last written, in nanoseconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Stamp {
    length: u64,
    written: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    stamp: Stamp,
    readings: Vec<Entry>,
    groups: Vec<Group>,
    /// When each summary the day holds was made, in seconds and nanoseconds.
    folded: Vec<(i64, i32)>,
}

#[derive(Serialize, Deserialize)]
struct Group {
    key: String,
    who: Option<HubAccount>,
    model: String,
    points: Vec<Point>,
}

/// A moment, in seconds and nanoseconds, and what the group used through
/// it: input, cache-read, cache-write, output and reasoning tokens, its
/// dollars where it has them, and its dollars by kind where it has them.
type Point = (i64, i32, u64, u64, u64, u64, u64, Option<u64>, Option<[u64; 4]>);

/// The stamp of the day file `file` as it stands.
pub(super) fn stamp(file: &Path) -> io::Result<Stamp> {
    let metadata = fastctx_platform::disk::metadata(file)?;
    let written = metadata
        .modified()
        .ok()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| u64::try_from(since.as_nanos()).ok());
    Ok(Stamp { length: metadata.len(), written })
}

/// The day of the file `file` of the ledger at `ledger`, read from its
/// index; none where the index is not of the file as it stands.
pub(super) fn load(ledger: &Path, file: &Path) -> Option<Day> {
    let index = index_of(ledger, file)?;
    let bytes = fastctx_platform::disk::read(&index).ok()?;
    let saved: Saved = serde_json::from_slice(&bytes).ok()?;
    if saved.version != VERSION || saved.stamp != stamp(file).ok()? {
        return None;
    }
    let day = saved.day()?;
    READ.add(1);
    Some(day)
}

/// Keeps `day` as the index of the file `file`, read from it when it stood
/// as `stamp`.
pub(super) fn save(ledger: &Path, file: &Path, day: &Day, stamp: Stamp) -> io::Result<()> {
    let index = index_of(ledger, file).ok_or_else(|| io::Error::other("a day file with no day for a name"))?;
    fastctx_platform::ensure_private_dir(&ledger.join(DIR))?;
    let bytes = serde_json::to_vec(&Saved::of(day, stamp)).map_err(io::Error::other)?;
    fastctx_platform::publish(&index, &bytes, fastctx_platform::Permissions::Private)?;
    MADE.add(1);
    Ok(())
}

/// Takes away the index of every day of the ledger at `ledger` that is not
/// among `files`, its day files.
pub(super) fn prune(ledger: &Path, files: &[PathBuf]) {
    let Ok(entries) = fastctx_platform::disk::read_dir(ledger.join(DIR)) else { return };
    let days: HashSet<_> = files.iter().filter_map(|file| file.file_stem()).collect();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension == "json")
            && path.file_stem().is_some_and(|stem| !days.contains(stem))
        {
            let _ = fastctx_platform::disk::remove_file(&path);
        }
    }
}

/// Puts the index of the ledger at `ledger` aside.
pub(super) fn discard(ledger: &Path) {
    let _ = fastctx_platform::disk::remove_dir_all(ledger.join(DIR));
}

/// Whether two days hold the same, as their indexes tell it.
pub(super) fn same(one: &Day, other: &Day) -> bool {
    let stamp = Stamp { length: 0, written: None };
    let told = |day: &Day| serde_json::to_vec(&Saved::of(day, stamp)).ok();
    told(one).is_some_and(|one| Some(one) == told(other))
}

/// The index of the file `file` of the ledger at `ledger`.
fn index_of(ledger: &Path, file: &Path) -> Option<PathBuf> {
    Some(ledger.join(DIR).join(format!("{}.json", file.file_stem()?.to_str()?)))
}

impl Saved {
    fn of(day: &Day, stamp: Stamp) -> Saved {
        Saved {
            version: VERSION,
            stamp,
            readings: day.readings().to_vec(),
            groups: day
                .groups()
                .map(|(key, who, points)| Group {
                    key: key.to_string(),
                    who: who.clone(),
                    // A group is of one model (`Day::extend`).
                    model: points.first().map(|(_, usage)| usage.model.clone()).unwrap_or_default(),
                    points: points.iter().map(|(at, usage)| point(*at, usage)).collect(),
                })
                .collect(),
            folded: day.folded().iter().map(|at| (at.as_second(), at.subsec_nanosecond())).collect(),
        }
    }

    fn day(self) -> Option<Day> {
        let groups = self
            .groups
            .into_iter()
            .map(|group| {
                let points = group
                    .points
                    .iter()
                    .map(|point| Some((Timestamp::new(point.0, point.1).ok()?, usage(&group.model, point))))
                    .collect::<Option<Vec<_>>>()?;
                Some((group.key, group.who, points))
            })
            .collect::<Option<Vec<_>>>()?;
        let folded = self
            .folded
            .into_iter()
            .map(|(second, nanosecond)| Timestamp::new(second, nanosecond).ok())
            .collect::<Option<Vec<_>>>()?;
        Some(Day::of_parts(self.readings, groups, folded))
    }
}

fn point(at: Timestamp, usage: &Use) -> Point {
    let tokens = &usage.tokens;
    (
        at.as_second(),
        at.subsec_nanosecond(),
        tokens.input,
        tokens.cache_read,
        tokens.cache_write,
        tokens.output,
        tokens.reasoning,
        usage.usd.map(|usd| usd.0),
        usage.kinds.map(|kinds| [kinds.input.0, kinds.cache_read.0, kinds.cache_write.0, kinds.output.0]),
    )
}

fn usage(model: &str, point: &Point) -> Use {
    Use {
        model: model.to_string(),
        usd: point.7.map(Usd),
        tokens: Tokens {
            input: point.2,
            cache_read: point.3,
            cache_write: point.4,
            output: point.5,
            reasoning: point.6,
        },
        kinds: point.8.map(|kinds| KindsUsd {
            input: Usd(kinds[0]),
            cache_read: Usd(kinds[1]),
            cache_write: Usd(kinds[2]),
            output: Usd(kinds[3]),
        }),
        call: None,
    }
}
