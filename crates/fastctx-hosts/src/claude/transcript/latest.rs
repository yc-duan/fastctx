//! The context a session holds now, read from its last compaction on
//! rather than from the record's first line (user 2026-12-11: 「我们只读
//! 最近压缩到现在的即可」).
//!
//! A session is woken, forked and lined up against the context it holds:
//! what its last compaction left, the messages that compaction kept, and
//! what came after. A record of months holds dozens of compactions before
//! that. Read whole for this on every wake, one record of 588 MB took
//! 2.18 GB, for a context of a few hundred kB, and ended its node twice
//! (2026-12-11).
//!
//! The reading starts at the last compaction that replaced the context,
//! found from the file's end, and reaches back only as far as what it read
//! refers to: the rows the compaction kept, the calls its tool results
//! answer, the rows its results name as their calls'. Not all of those
//! found by their bytes, it reads the record whole. Of the context it
//! tells what a whole reading tells: the same rows in the same order, the
//! same projections, the same tail and parent. What it could not make out
//! is what it read could not be: a row before it that no part of the
//! context is made of is not looked at. A record never compacted is read
//! whole. Its events, title and record ids are those of the rows it read.
//!
//! It takes Claude Code's records as Claude Code writes them, as a whole
//! reading of them does in effect: a record id is not written again for
//! another row, a tool call's id is not made again, and a row takes back
//! only rows written before it. Where a record breaks one of these, the
//! context told here may differ from a whole reading's; the mod lines it
//! up against what its session holds (`claude_request::lined_up`), which
//! refuses one that differs.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use fastctx_platform::file_read;
use serde_json::Value;
use xxhash_rust::xxh3::xxh3_64;

use super::back::{self, Needed};
use super::file_rows::{self, FileRows};
use super::steady::{self, Hashed, Seen};
use super::{Held, HistoryCut, Keep, Kept, Output, Rows, Scanned, Transcript, project_asking, scan};
use crate::claude::{subagents, titles::Titles};

/// How far back from what it read a reading looks for a row that part of
/// it refers to, before it reads the record whole instead.
const LOOKS_MOST: u64 = 64 << 20;
/// How many times a reading reaches further back before it reads whole.
const REACHES_MOST: usize = 8;
/// How far back from the end a record's latest rows are looked for
/// (`holds_any`).
const RECENT_MOST: u64 = 64 << 20;

/// Counts a reading by how it read (`claude.context_read.<how>`) and the
/// bytes it read so (`claude.context_read_bytes.<how>`): from the last
/// compaction, or whole and why.
fn counted(how: &str, bytes: u64) {
    fastctx_platform::readings::counter_of("claude.context_read", how).add(1);
    fastctx_platform::readings::counter_of("claude.context_read_bytes", how).add(bytes);
}

/// The context the session whose record is at `path` holds, read from its
/// last compaction on (the module's note); with `cuts`, which name rows
/// anywhere in the record, read whole. Fails as interrupted where the
/// record changed under it (`super::steady`), to be read again.
pub fn read_context(path: &Path, cuts: &[HistoryCut]) -> io::Result<Transcript> {
    if !cuts.is_empty() {
        let read = super::read_rows(path, cuts, None, &HashSet::new(), false, Output::ContextOnly)?;
        counted("cuts", 0);
        return Ok(read);
    }
    let file = file_read::open(path)?;
    let began = file_read::snapshot(&file, &file.metadata()?)?;
    let end = began.size;
    // What was read to judge where to read from, or to count lines by:
    // found unchanged at the end, or the reading fails as interrupted.
    let mut seen = Vec::new();
    let mut from = back::last_replacement(&file, end, &mut seen)?.unwrap_or(0);
    // Why it reads whole, where it does.
    let mut whole = (from == 0).then_some("never_compacted");
    // The lines before `from`, counted only once there is a problem to
    // tell by its line.
    let mut lines: Option<usize> = None;
    let mut reaches = 0;
    let beside = subagents::beside(path);
    loop {
        let base = lines.unwrap_or(0);
        let read = if end - from <= file_rows::HELD_MOST {
            window(Held::default(), &file, from, end, base, &beside)?
        } else {
            let _one = file_rows::one_at_a_time();
            let mut rows = FileRows::new(file.try_clone()?);
            window(Kept::new(&mut rows), &file, from, end, base, &beside)?
        };
        match read {
            Window::Needs(needed) => {
                reaches += 1;
                let found = back::find(&file, from, &needed, LOOKS_MOST, &mut seen)?;
                match found.from {
                    Some(earlier) if !found.short && reaches <= REACHES_MOST => (from, lines) = (earlier, None),
                    // Not all found by their bytes, or found too far back:
                    // read whole, judged by nothing it did not read.
                    _ => {
                        whole = Some(if found.short { "not_found" } else { "far" });
                        (from, lines) = (0, None);
                        seen.clear();
                    }
                }
            }
            Window::Refused(_) if from > 0 && lines.is_none() => {
                // Told by its line from the file's start, as a whole
                // reading tells it.
                lines = Some(lines_before(&file, from, &mut seen)?);
            }
            Window::Refused(why) => return Err(io::Error::new(io::ErrorKind::InvalidData, why)),
            Window::Read { transcript, to, digest } => {
                if !transcript.problems.is_empty() && from > 0 && lines.is_none() {
                    lines = Some(lines_before(&file, from, &mut seen)?);
                    continue;
                }
                steady::unchanged(&file, path, &began, from, to, digest)?;
                if from > 0 {
                    steady::still(&file, &seen)?;
                }
                counted(whole.unwrap_or("from_compaction"), to - from);
                return Ok(*transcript);
            }
        }
    }
}

/// What reading the record from a place found.
enum Window {
    /// Rows before the place that what it read refers to.
    Needs(Vec<Needed>),
    /// A line larger than World reads, and why it stopped there.
    Refused(String),
    /// What it read tells, all it read from the place up to `to` hashing
    /// as `digest`.
    Read { transcript: Box<Transcript>, to: u64, digest: u64 },
}

/// Reads `file` from `from`, a line's start, up to `end`, the rows kept in
/// `rows`, the first counted as line `base` + 1, the agents beside the
/// record told by `beside`; and what it read tells of the context, unless
/// it refers to rows before `from`.
fn window<L: Keep>(
    rows: L,
    file: &File,
    from: u64,
    end: u64,
    base: usize,
    beside: &subagents::Beside,
) -> io::Result<Window> {
    let measurement = super::measurement::Reading::start(end, end - from);
    let mut reading = file.try_clone()?;
    reading.seek(SeekFrom::Start(from))?;
    let mut reader = BufReader::with_capacity(1 << 20, Hashed::new(reading.take(end - from)));
    let mut scanned = Scanned::with(rows, base, from, Titles::default(), Vec::new(), 0);
    scan(&mut reader, None, true, &mut scanned, None)?;
    scanned.rows.scanned()?;
    measurement.sample();
    // As a whole reading of the context fails on a line larger than World
    // reads, so does this one that reaches it.
    if let Some(why) = scanned.refused() {
        return Ok(Window::Refused(why.to_string()));
    }
    // The file ended before where it reached as the reading began: cut
    // short meanwhile, if only for a moment.
    let taken = reader.get_ref();
    if taken.count() != end - from {
        return Err(steady::changed());
    }
    let (to, digest) = (from + taken.count(), taken.digest());
    if from > 0 {
        let needed = needs(&scanned.rows)?;
        if !needed.is_empty() {
            return Ok(Window::Needs(needed));
        }
    }
    let transcript = project_asking(scanned, &[], &|_| Ok(false), beside.clone(), HashMap::new(), Output::ContextOnly)?;
    Ok(Window::Read { transcript: Box::new(transcript), to, digest })
}

/// The rows `rows` refer to and do not hold, as a projection of them would
/// look for them: those the last compaction among them kept, as
/// `super::context::order` finds them; the call each tool result answers;
/// the row each result names as its call's.
fn needs<L: Rows>(rows: &L) -> io::Result<Vec<Needed>> {
    let (mut last, mut calls, mut answers, mut sources) = (None, HashSet::new(), Vec::new(), Vec::new());
    rows.each(&mut |index, row| {
        if row.replacement() {
            last = Some(index);
        }
        for (answer, id) in super::follow::calls_of(row) {
            if answer {
                answers.push(id.to_owned());
            } else {
                calls.insert(id.to_owned());
            }
        }
        if let Some(source) = row.value.get("sourceToolAssistantUUID").and_then(Value::as_str) {
            sources.push(source.to_owned());
        }
        Ok(())
    })?;
    let mut needed = Vec::new();
    if let Some(last) = last {
        let boundary = rows.row(last)?;
        let metadata = &boundary.value["compactMetadata"];
        if let Some(messages) = metadata.get("preservedMessages") {
            for uuid in messages["uuids"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if rows.index_of(uuid)?.is_none() {
                    needed.push(Needed::Row(uuid.to_owned()));
                }
            }
        } else if let Some(segment) = metadata.get("preservedSegment") {
            // Walked from its tail to its head along parents, as far as the
            // rows read go: the next row back is the one needed.
            let head = segment["headUuid"].as_str();
            let mut at = segment["tailUuid"].as_str().map(str::to_owned);
            for _ in 0..=rows.count() {
                let Some(uuid) = at.take() else { break };
                let Some(index) = rows.index_of(&uuid)? else {
                    needed.push(Needed::Row(uuid));
                    break;
                };
                if head == Some(uuid.as_str()) {
                    break;
                }
                at = rows.row(index)?.value.get("parentUuid").and_then(Value::as_str).map(str::to_owned);
            }
        }
    }
    for source in sources {
        if rows.index_of(&source)?.is_none() {
            needed.push(Needed::Row(source));
        }
    }
    needed.extend(answers.into_iter().filter(|id| !calls.contains(id)).map(Needed::Call));
    let mut seen = HashSet::new();
    needed.retain(|row| seen.insert(row.clone()));
    Ok(needed)
}

/// How many lines the file holds before `before`, a line's start; what was
/// read to count them noted in `seen`.
fn lines_before(file: &File, before: u64, seen: &mut Vec<Seen>) -> io::Result<usize> {
    let mut buffer = vec![0; (1 << 20).min(before as usize)];
    let (mut at, mut count) = (0u64, 0usize);
    while at < before {
        let length = buffer.len().min((before - at) as usize);
        if steady::read_at(file, at, &mut buffer[..length])? != length {
            return Err(steady::changed());
        }
        count += memchr::memchr_iter(b'\n', &buffer[..length]).count();
        seen.push(Seen { from: at, to: at + length as u64, hash: xxh3_64(&buffer[..length]) });
        at += length as u64;
    }
    Ok(count)
}

/// Whether the record at `path` holds, within its last 64 MiB, a row of the
/// session's own bearing one of `ids`, or a message queued while a turn
/// ran that names one as its source: of what a session kept lately, whether
/// it is in its file yet, without reading the file whole.
pub fn holds_any(path: &Path, ids: &[&str]) -> io::Result<bool> {
    let file = file_read::open(path)?;
    let end = file.metadata()?.len();
    back::holds_any(&file, end, ids, RECENT_MOST)
}
