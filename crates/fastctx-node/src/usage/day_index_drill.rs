//! Holds a usage ledger's days' index against the day files it is made of
//! (`super::day_index`), on a copy of the ledger. At moments over its days,
//! the rows a report reads are made from the files alone, from the files as
//! they are indexed, and from that index, and must be the same; and again
//! after each way the ledger or its index may change under it.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use fastctx_platform::disk;
use jiff::{SignedDuration, Timestamp};

use super::day_index::{CHECKED, DIFFERED};
use super::history::{Day, History};
use super::ledger::{self, Book, Reading};

/// A way the ledger or its index changes, and how to make it.
/// It needs as many past days as it names.
type Change<'a> = (&'a str, usize, Box<dyn Fn() -> io::Result<()> + 'a>);

/// What a report reads its rows with, but for the moment it reads them at.
struct Asked {
    ledger: PathBuf,
    since: Timestamp,
    reading: Option<Reading>,
    resets: Vec<(Option<String>, fastctx_types::usage::UsageReset)>,
    cut: Vec<Timestamp>,
}

impl Asked {
    /// The rows at `at`, by a book's first report, as JSON.
    fn rows(&self, lasting: bool, at: Timestamp) -> io::Result<Vec<u8>> {
        let mut history = History::default();
        history.lasting = lasting;
        let rows = history.entries(&self.ledger, self.since, at, self.reading.as_ref(), &self.resets, &self.cut)?;
        serde_json::to_vec(&rows).map_err(io::Error::other)
    }

    /// Whether the rows at `at` are the same from the files alone, from the
    /// files as they are indexed where `afresh`, and from the index.
    fn same(&self, at: Timestamp, afresh: bool) -> io::Result<bool> {
        if afresh {
            super::day_index::discard(&self.ledger);
        }
        let files = self.rows(false, at)?;
        let indexing = self.rows(true, at)?;
        let indexed = self.rows(true, at)?;
        Ok(files == indexing && indexing == indexed)
    }
}

/// Rewrites the index at `index` as `change` makes it, its digest made again,
/// as an index this release wrote with other contents would be.
fn rewrite(index: &Path, change: impl FnOnce(&mut serde_json::Value)) -> io::Result<()> {
    let bytes = disk::read(index)?;
    let split =
        bytes.iter().position(|byte| *byte == b'\n').ok_or_else(|| io::Error::other("an index with no digest"))?;
    let mut saved: serde_json::Value = serde_json::from_slice(&bytes[split + 1..])?;
    change(&mut saved);
    let body = serde_json::to_vec(&saved)?;
    let mut written = super::day_index::hex(&<sha2::Sha256 as sha2::Digest>::digest(&body)).into_bytes();
    written.push(b'\n');
    written.extend_from_slice(&body);
    disk::write(index, written)
}

/// Runs the drill on a copy in `scratch` of the ledger at `source`, which is
/// only read; what it found, or an error where anything differed.
pub fn run(source: &Path, scratch: &Path) -> io::Result<String> {
    let name = source.file_name().ok_or_else(|| io::Error::other("a ledger with no name"))?;
    let ledger = scratch.join(name);
    disk::create_dir_all(&ledger)?;
    let mut bytes = 0;
    for file in ledger::days(source, Timestamp::MIN)? {
        bytes += disk::copy(&file, ledger.join(file.file_name().expect("a day file")))?;
    }
    let agent = if name.to_string_lossy().starts_with("codex") { "codex" } else { "claude" };
    let now = Timestamp::now();
    let mut book = Book::default();
    book.load_at(&ledger, now)?;
    let reckoned = (agent == "claude").then(|| super::reckoning::of(&ledger, &book, agent, now));
    let oldest = now - SignedDuration::from_hours(24 * super::KEPT_DAYS);
    let asked = Asked {
        since: Timestamp::from_second(oldest.as_second().div_euclid(86400) * 86400).expect("retained day"),
        reading: book.reading.clone(),
        resets: book.reset_history(),
        cut: reckoned.as_ref().map(super::reckoning::Reckoned::edges).unwrap_or_default(),
        ledger: ledger.clone(),
    };
    let files = ledger::days(&ledger, asked.since)?;
    let mut told = String::new();
    let mut wrong = Vec::new();
    let _ = writeln!(told, "{}: {} day files, {:.1} MB", name.to_string_lossy(), files.len(), bytes as f64 / 1e6);

    // Moments over the last days: early on and in the afternoon of each,
    // each its own today, and now.
    let checks = (CHECKED.get(), DIFFERED.get());
    let mut moments = vec![now];
    for file in files.iter().rev().skip(1).take(8) {
        let day: jiff::civil::Date =
            file.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().parse().map_err(io::Error::other)?;
        let midnight = day.to_zoned(jiff::tz::TimeZone::UTC).map_err(io::Error::other)?.timestamp();
        moments.extend([midnight + SignedDuration::from_mins(61), midnight + SignedDuration::from_mins(13 * 60 + 17)]);
    }
    let mut alike = 0;
    for at in &moments {
        if asked.same(*at, true)? {
            alike += 1;
        } else {
            wrong.push(format!("the rows at {at}"));
        }
    }
    let _ = writeln!(
        told,
        "rows at {} moments the same from the files, while indexing and from the index: {alike}",
        moments.len()
    );

    // Each past day from its index as from its file.
    asked.rows(true, now)?;
    let today = ledger::day_file(&ledger, now);
    let (mut held, mut same) = (0, 0);
    for file in files.iter().filter(|file| **file != today) {
        if let Some(indexed) = super::day_index::load(&ledger, file) {
            held += 1;
            if super::day_index::same(&indexed, &Day::new(&ledger::read(file)?)) {
                same += 1;
            } else {
                wrong.push(format!("the day of {}", file.display()));
            }
        }
    }
    let index_bytes: u64 = disk::read_dir(ledger.join("days"))?
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .map(|meta| meta.len())
        .sum();
    let _ = writeln!(
        told,
        "past days read from their index: {held}, the same as from their files: {same}; the index {:.1} MB",
        index_bytes as f64 / 1e6
    );
    let _ = writeln!(
        told,
        "self-checks of a day of the index: {}, differing: {}",
        CHECKED.get() - checks.0,
        DIFFERED.get() - checks.1
    );
    if DIFFERED.get() != checks.1 {
        wrong.push("a self-check".into());
    }

    // The first report of a book's life, from the files and from the index.
    let timed = |lasting: bool| -> io::Result<Duration> {
        let mut best = Duration::MAX;
        for _ in 0..3 {
            let began = Instant::now();
            asked.rows(lasting, now)?;
            best = best.min(began.elapsed());
        }
        Ok(best)
    };
    let (from_files, from_index) = (timed(false)?, timed(true)?);
    let _ = writeln!(
        told,
        "a book's first rows: {:.0} ms from the files, {:.0} ms from the index",
        from_files.as_secs_f64() * 1e3,
        from_index.as_secs_f64() * 1e3
    );

    // Each way the ledger or its index changes under it, each on a day of
    // its own; one the ledger has too few past days for is passed over.
    let past: Vec<PathBuf> = files.iter().filter(|file| **file != today).cloned().collect();
    let index_of =
        |file: &Path| ledger.join("days").join(format!("{}.json", file.file_stem().unwrap().to_string_lossy()));
    let changes: Vec<Change> = vec![
        (
            "a row written again to an old day",
            1,
            Box::new(|| {
                let file = &past[0];
                let text = disk::read_to_string(file)?;
                let row = text
                    .lines()
                    .rev()
                    .find(|line| {
                        line.contains("\"kind\":\"cost\"")
                            || line.contains("\"kind\":\"tokens\"")
                            || line.contains("\"kind\":\"meter\"")
                    })
                    .or_else(|| text.lines().last())
                    .unwrap_or_default()
                    .to_string();
                let mut appended = disk::open_with(std::fs::OpenOptions::new().append(true), file)?;
                io::Write::write_all(&mut appended, format!("{row}\n").as_bytes())
            }),
        ),
        (
            "a day file written to with nothing more in it",
            2,
            Box::new(|| {
                let file = disk::open_with(std::fs::OpenOptions::new().write(true), &past[1])?;
                file.set_modified(SystemTime::now() + Duration::from_secs(3600))
            }),
        ),
        (
            "a day file cut within a row",
            3,
            Box::new(|| {
                let length = disk::metadata(&past[2])?.len();
                disk::open_with(std::fs::OpenOptions::new().write(true), &past[2])?.set_len(length / 2 + 7)
            }),
        ),
        ("a day file gone", 4, Box::new(|| disk::remove_file(&past[3]))),
        ("an index that cannot be read", 5, Box::new(|| disk::write(index_of(&past[4]), b"{not an index"))),
        ("the index of another day", 7, Box::new(|| disk::copy(index_of(&past[5]), index_of(&past[6])).map(drop))),
        (
            "an index of another version",
            8,
            Box::new(|| rewrite(&index_of(&past[7]), |saved| saved["version"] = 0.into())),
        ),
        (
            "an index whose bytes changed",
            9,
            Box::new(|| {
                let index = index_of(&past[8]);
                let mut bytes = disk::read(&index)?;
                let at = bytes.len() - 2;
                bytes[at] ^= 0x01;
                disk::write(index, bytes)
            }),
        ),
        (
            "an index holding a day no ledger could make",
            10,
            Box::new(|| {
                rewrite(&index_of(&past[9]), |saved| {
                    if let Some(points) =
                        saved.pointer_mut("/groups/0/points").and_then(serde_json::Value::as_array_mut)
                        && points.len() >= 2
                    {
                        points[1][2] = 0.into();
                        points[0][2] = 1_000_000_000_u64.into();
                    }
                })
            }),
        ),
    ];
    for (what, days, change) in &changes {
        if past.len() < *days {
            let _ = writeln!(told, "{what}: passed over, the ledger has {} past days", past.len());
            continue;
        }
        asked.rows(true, now)?;
        change()?;
        let files_alone = asked.rows(false, now)?;
        let (first, second) = (asked.rows(true, now)?, asked.rows(true, now)?);
        let alike = files_alone == first && first == second;
        let _ = writeln!(told, "{what}: {}", if alike { "the same" } else { "DIFFERENT" });
        if !alike {
            wrong.push((*what).to_string());
        }
    }
    if past.len() >= 4 && disk::is_there(index_of(&past[3])) {
        wrong.push("the index of a day gone was kept".into());
    }

    // An index whose every day holds other than its file, its stamps right:
    // the self-check finds it, and the files are read instead.
    asked.rows(true, now)?;
    if !disk::is_there(ledger.join("days")) {
        let _ = writeln!(told, "an index unlike its files under the right stamps: passed over, no past day");
        return if wrong.is_empty() {
            Ok(told)
        } else {
            Err(io::Error::other(format!("{told}differed: {}", wrong.join("; "))))
        };
    }
    let mut made_otherwise = 0;
    for entry in disk::read_dir(ledger.join("days"))?.flatten() {
        // A day that holds nothing, as one cut within its only row, has
        // nothing to make otherwise: its index goes, and the day is read from
        // its file, so that whichever day the self-check holds against its
        // file was made otherwise.
        let bytes = disk::read(entry.path())?;
        let body = bytes.iter().position(|byte| *byte == b'\n').map_or(&bytes[..], |split| &bytes[split + 1..]);
        let saved: serde_json::Value = serde_json::from_slice(body)?;
        let empty = |key: &str| saved[key].as_array().is_none_or(Vec::is_empty);
        if empty("groups") && empty("readings") {
            disk::remove_file(entry.path())?;
            continue;
        }
        // What the day used through its last point, which stays no less than
        // through the one before; or else when its first reading was taken.
        rewrite(&entry.path(), |saved| {
            if let Some(point) = saved
                .pointer_mut("/groups/0/points")
                .and_then(serde_json::Value::as_array_mut)
                .and_then(|points| points.last_mut())
                .and_then(serde_json::Value::as_array_mut)
            {
                point[2] = (point[2].as_u64().unwrap_or(0) + 1).into();
            } else if let Some(reading) = saved.pointer_mut("/readings/0/at") {
                *reading = "2001-01-01T00:00:00Z".into();
            }
        })?;
        made_otherwise += 1;
    }
    if made_otherwise == 0 {
        let _ =
            writeln!(told, "an index unlike its files under the right stamps: passed over, no past day holds anything");
        return if wrong.is_empty() {
            Ok(told)
        } else {
            Err(io::Error::other(format!("{told}differed: {}", wrong.join("; "))))
        };
    }
    let differed = DIFFERED.get();
    let (files_alone, read) = (asked.rows(false, now)?, asked.rows(true, now)?);
    let found = DIFFERED.get() == differed + 1;
    let _ = writeln!(
        told,
        "an index unlike its files under the right stamps: {}, the rows then {}, the index then {}",
        if found { "found" } else { "NOT FOUND" },
        if files_alone == read { "the same" } else { "DIFFERENT" },
        if disk::is_there(ledger.join("days")) { "KEPT" } else { "put aside" }
    );
    if !found || files_alone != read || disk::is_there(ledger.join("days")) {
        wrong.push("the self-check of an index unlike its files".into());
    }
    if wrong.is_empty() { Ok(told) } else { Err(io::Error::other(format!("{told}differed: {}", wrong.join("; ")))) }
}
