//! Reading a record back from its end, a line at a time, the last first:
//! where its last compaction is, and where the rows some reading needs
//! begin. A line is parsed only where it may be what is looked for, and
//! only within the bounds a forward reading keeps (`crate::bounded`): one
//! past them is passed over, never parsed. What was read to judge so is
//! noted (`Seen`), for the reading to find it unchanged once it is done
//! (`super::steady::still`).

use std::collections::HashSet;
use std::fs::File;
use std::io;

use serde_json::Value;
use xxhash_rust::xxh3::xxh3_64;

use super::steady::{Seen, changed, read_at};
use super::{Admitted, Row, admitted};

/// How much of the file is read at once, back from where the last ended.
const BLOCK: u64 = 1 << 20;
/// How many rows looked for are looked for in each line's bytes before it
/// is parsed; past that every line is parsed once, and looked up.
const FEW: usize = 8;

/// Hands `visit` each line that ends before `before`, the last first, with
/// where it starts, until `visit` says no more or the file's start. A line
/// is its bytes with its line end, the last one's perhaps without. One
/// longer than World reads is passed over; one past what is held to find
/// its start fails the looking, as a reading of it fails. Each stretch read
/// is noted in `seen`.
pub(super) fn lines(
    file: &File,
    before: u64,
    seen: &mut Vec<Seen>,
    visit: &mut dyn FnMut(u64, &[u8]) -> io::Result<bool>,
) -> io::Result<()> {
    // `held` is the file from `at`: the line it begins in, not yet whole,
    // then the lines not yet handed on.
    let (mut at, mut held) = (before, Vec::new());
    loop {
        let mut end = held.len();
        // Each line that begins after a line end within what is held.
        while end > 0 {
            let Some(newline) = memchr::memrchr(b'\n', &held[..end - 1]) else { break };
            let line = &held[newline + 1..end];
            if line.len() <= crate::bounded::LINE_MOST && !visit(at + newline as u64 + 1, line)? {
                return Ok(());
            }
            end = newline + 1;
        }
        if at == 0 {
            if end > 0 && end <= crate::bounded::LINE_MOST {
                visit(0, &held[..end])?;
            }
            return Ok(());
        }
        if end > crate::bounded::LINE_MOST + BLOCK as usize {
            return Err(crate::bounded::refused_record(&format!(
                "holds a line longer than {} bytes",
                crate::bounded::LINE_MOST
            )));
        }
        held.truncate(end);
        let from = at.saturating_sub(BLOCK);
        let mut block = vec![0; (at - from) as usize];
        if read_at(file, from, &mut block)? != block.len() {
            return Err(changed());
        }
        seen.push(Seen { from, to: at, hash: xxh3_64(&block) });
        block.extend_from_slice(&held);
        (at, held) = (from, block);
    }
}

/// The row `line` holds, starting at `start`, where it is within what a
/// reading parses (`crate::bounded::too_many_values`) and one a reading of
/// the session's own rows takes.
fn own_row(start: u64, line: &[u8]) -> Option<Row> {
    if crate::bounded::too_many_values(line) {
        return None;
    }
    let value: Value = serde_json::from_slice(line).ok()?;
    matches!(admitted(&value, None), Admitted::Kept(Ok(_))).then_some(Row { line: 0, start, value })
}

/// Where the last row a reading of the session's own rows takes as a
/// compaction that replaced its context (`Row::replacement`) begins, in the
/// file's first `end` bytes; none where there is none.
pub(super) fn last_replacement(file: &File, end: u64, seen: &mut Vec<Seen>) -> io::Result<Option<u64>> {
    let mut found = None;
    lines(file, end, seen, &mut |start, line| {
        if memchr::memmem::find(line, b"\"compact_boundary\"").is_some()
            && let Some(row) = own_row(start, line)
            && row.replacement()
        {
            found = Some(start);
            return Ok(false);
        }
        Ok(true)
    })?;
    Ok(found)
}

/// A row some reading needs that lies before what it read: the row bearing
/// a record id, or the one making a tool call.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Needed {
    Row(String),
    Call(String),
}

/// What looking back for some rows found.
pub(super) struct Found {
    /// Where the first of those found begins.
    pub(super) from: Option<u64>,
    /// Not all were found: looking went as far as it may, or to the file's
    /// start, without them.
    pub(super) short: bool,
}

/// Looks back from `before` for the rows `needed`, no further than `most`
/// bytes back, noting what it read in `seen`. A row looked for by its bytes
/// is found only where they are written as they are named; what is not
/// found so is left for a whole reading, which finds it however written.
pub(super) fn find(file: &File, before: u64, needed: &[Needed], most: u64, seen: &mut Vec<Seen>) -> io::Result<Found> {
    let mut rows: HashSet<&str> = HashSet::new();
    let mut calls: HashSet<&str> = HashSet::new();
    for wanted in needed {
        match wanted {
            Needed::Row(id) => rows.insert(id),
            Needed::Call(id) => calls.insert(id),
        };
    }
    let mut from = None;
    lines(file, before, seen, &mut |start, line| {
        if before - start > most {
            return Ok(false);
        }
        let candidate = rows.len() + calls.len() > FEW
            || rows.iter().chain(calls.iter()).any(|id| memchr::memmem::find(line, id.as_bytes()).is_some());
        if candidate && let Some(row) = own_row(start, line) {
            if let Some(uuid) = row.value.get("uuid").and_then(Value::as_str)
                && rows.remove(uuid)
            {
                from = Some(start);
            }
            for (answer, id) in super::follow::calls_of(&row) {
                if !answer && calls.remove(id) {
                    from = Some(start);
                }
            }
        }
        Ok(!(rows.is_empty() && calls.is_empty()))
    })?;
    Ok(Found { from, short: !(rows.is_empty() && calls.is_empty()) })
}

/// Whether the file's last `most` bytes hold a row of the session's own
/// bearing one of `ids`, or a message queued while a turn ran that names
/// one of them as its source: what a whole reading tells as the record ids
/// it holds (`Transcript::uuids`).
pub(super) fn holds_any(file: &File, end: u64, ids: &[&str], most: u64) -> io::Result<bool> {
    let mut held = false;
    lines(file, end, &mut Vec::new(), &mut |start, line| {
        if end - start > most {
            return Ok(false);
        }
        if ids.iter().any(|id| memchr::memmem::find(line, id.as_bytes()).is_some())
            && let Some(row) = own_row(start, line)
        {
            let uuid = row.value.get("uuid").and_then(Value::as_str);
            let queued = (row.value["type"] == "attachment"
                && row.value.pointer("/attachment/type").and_then(Value::as_str) == Some("queued_command"))
            .then(|| row.value.pointer("/attachment/source_uuid").and_then(Value::as_str))
            .flatten();
            held = ids.iter().any(|id| uuid == Some(*id) || queued == Some(*id));
        }
        Ok(!held)
    })?;
    Ok(held)
}
