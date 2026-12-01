//! Lab-only: with `FASTCTX_LAB_REAL_ORDER` naming a file, what the process
//! truly did is told there in the order it did it, one JSON line each: the
//! rows each commit of a database changed, files published, what was sent to
//! a host and what came from it, what was answered to whom. Each line is
//! numbered as the thing is done — a commit once it stood and before anyone
//! is told so, a sending before it goes — so that a checker outside the
//! process can hold what happened to what must come before what, without
//! asking any of the code that decided it. Unset, each point costs one load.

// The record's own file and numbering are the standard library's: the World's
// locks and its storage are among what is told here.
#![allow(clippy::disallowed_types)]

use std::cell::RefCell;
use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

struct Record {
    file: Mutex<File>,
    /// Which run of the process over this file this is, counted from one.
    boot: u64,
}

static NEXT: AtomicU64 = AtomicU64::new(1);

fn record() -> Option<&'static Record> {
    static RECORD: OnceLock<Option<Record>> = OnceLock::new();
    RECORD
        .get_or_init(|| {
            let path = std::env::var_os("FASTCTX_LAB_REAL_ORDER")?;
            let before = std::fs::read_to_string(&path).unwrap_or_default();
            let boot = before.lines().filter(|line| line.contains("\"k\":\"boot\"")).count() as u64 + 1;
            let file = OpenOptions::new().create(true).append(true).open(&path).ok()?;
            let record = Record { file: Mutex::new(file), boot };
            write(&record, "boot", &format!("\"pid\":{}", std::process::id()));
            Some(record)
        })
        .as_ref()
}

fn write(record: &Record, kind: &str, members: &str) {
    // Numbered and written under one lock: the file's order is the numbers'.
    let mut file = record.file.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut line = format!("{{\"boot\":{},\"n\":{n},\"k\":{}", record.boot, text(kind));
    if !members.is_empty() {
        let _ = write!(line, ",{members}");
    }
    line.push_str("}\n");
    let _ = file.write_all(line.as_bytes());
}

/// Whether what happens is told.
pub fn on() -> bool {
    record().is_some()
}

/// Tells one thing done. `members` are the members of a JSON object, without
/// its braces, as `text` and plain numbers make them.
pub fn told(kind: &str, members: &str) {
    if let Some(record) = record() {
        write(record, kind, members);
    }
}

/// `value` as a JSON string, quoted.
pub fn text(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

thread_local! {
    /// The rows a database's writer changed and has not committed yet, each
    /// a JSON object.
    static CHANGES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// A row is about to change in the transaction the calling thread writes:
/// told with the transaction's commit, if that stands.
pub fn changing(change: String) {
    CHANGES.with(|changes| changes.borrow_mut().push(change));
}

/// How many changes the calling thread's transaction holds so far.
pub fn mark() -> usize {
    CHANGES.with(|changes| changes.borrow().len())
}

/// The changes since `mark` were undone with their savepoint.
pub fn undo(mark: usize) {
    CHANGES.with(|changes| changes.borrow_mut().truncate(mark));
}

/// The calling thread's transaction on `database` committed, to the disk
/// where `durable`, or failed and kept nothing. Called before anyone is told
/// what the commit came to.
pub fn committed(database: &str, durable: bool, stood: bool) {
    let changes = CHANGES.with(|changes| std::mem::take(&mut *changes.borrow_mut()));
    let Some(record) = record() else { return };
    if !stood {
        return write(record, "commit-failed", &format!("\"db\":{}", text(database)));
    }
    write(
        record,
        "commit",
        &format!("\"db\":{},\"durable\":{durable},\"rows\":[{}]", text(database), changes.join(",")),
    );
}
