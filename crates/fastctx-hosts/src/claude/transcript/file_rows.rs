//! The rows of a long record kept as where their lines are in the file
//! (`FileRows`), and the rule that such a record is read whole one at a
//! time (`one_at_a_time`).
//!
//! A reading that holds every row parsed takes about four times the record
//! in memory: 2.18 GB for a record of 588 MB, which ended two nodes of
//! 4 GB on 2026-12-11. Kept as places, a row costs a few dozen bytes
//! whatever its length; its line is read again from the file and parsed as
//! the projection asks for it (`super::Kept`). Each line read again is
//! checked against the hash taken as it was scanned: one changed since —
//! Claude Code can truncate and rewrite its record in place — fails the
//! reading as interrupted, to be read again.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io;

use xxhash_rust::xxh3::xxh3_64;

use super::steady::{changed, read_at};
use super::{RowStore, SET_QUEUED, VisitLine};

/// Records longer than this are read with their rows kept as places, one
/// at a time in a process (`one_at_a_time`); shorter ones are held parsed.
pub(crate) const HELD_MOST: u64 = 32 << 20;

/// How much is read at once as the rows are read in their order.
const READ_AHEAD: usize = 1 << 20;

/// Where one row's line is in the file, and its hash.
#[derive(Clone, Copy)]
struct Place {
    line: usize,
    start: u64,
    length: u32,
    hash: u64,
}

/// The tool blocks noted of one tool use: the first two calls and the first
/// two results, each its row and its place in the row (`RowStore::blocks`).
#[derive(Default)]
struct Noted {
    calls: Vec<(usize, usize)>,
    results: Vec<(usize, usize)>,
}

/// Rows kept as places in the file they were scanned from (`RowStore`).
pub(crate) struct FileRows {
    file: File,
    places: Vec<Place>,
    by_uuid: HashMap<Box<str>, usize>,
    blocks: RefCell<HashMap<Box<str>, Noted>>,
    members: RefCell<HashSet<(u8, Box<str>)>>,
}

impl FileRows {
    /// Rows to be scanned from `file`, which they are read back from.
    pub(crate) fn new(file: File) -> Self {
        FileRows {
            file,
            places: Vec::new(),
            by_uuid: HashMap::new(),
            blocks: RefCell::new(HashMap::new()),
            members: RefCell::new(HashSet::new()),
        }
    }

    fn place(line: usize, start: u64, bytes: &[u8]) -> io::Result<Place> {
        let length = u32::try_from(bytes.len()).map_err(|_| io::Error::other("a line longer than a reading keeps"))?;
        Ok(Place { line, start, length, hash: xxh3_64(bytes) })
    }
}

impl RowStore for FileRows {
    fn count(&self) -> usize {
        self.places.len()
    }

    fn push(&mut self, uuid: Option<&str>, line: usize, start: u64, bytes: &[u8]) -> io::Result<()> {
        let place = Self::place(line, start, bytes)?;
        if let Some(uuid) = uuid {
            self.by_uuid.insert(uuid.into(), self.places.len());
        }
        self.places.push(place);
        Ok(())
    }

    fn replace(&mut self, index: usize, line: usize, start: u64, bytes: &[u8]) -> io::Result<()> {
        self.places[index] = Self::place(line, start, bytes)?;
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn note_block(&self, id: &str, result: bool, row: usize, index: usize) -> io::Result<()> {
        let mut blocks = self.blocks.borrow_mut();
        let noted = blocks.entry(id.into()).or_default();
        let side = if result { &mut noted.results } else { &mut noted.calls };
        if side.len() < 2 {
            side.push((row, index));
        }
        Ok(())
    }

    fn blocks(&self, id: &str) -> io::Result<Vec<(bool, usize, usize)>> {
        let blocks = self.blocks.borrow();
        let Some(noted) = blocks.get(id) else { return Ok(Vec::new()) };
        let calls = noted.calls.iter().map(|&(row, index)| (false, row, index));
        Ok(calls.chain(noted.results.iter().map(|&(row, index)| (true, row, index))).collect())
    }

    fn note_member(&self, set: u8, key: &str) -> io::Result<()> {
        self.members.borrow_mut().insert((set, key.into()));
        Ok(())
    }

    fn is_member(&self, set: u8, key: &str) -> io::Result<bool> {
        Ok(self.members.borrow().contains(&(set, Box::from(key))))
    }

    fn index_of(&self, uuid: &str) -> io::Result<Option<usize>> {
        Ok(self.by_uuid.get(uuid).copied())
    }

    fn row(&self, index: usize) -> io::Result<(usize, u64, Vec<u8>)> {
        let place = self.places[index];
        let mut bytes = vec![0; place.length as usize];
        if read_at(&self.file, place.start, &mut bytes)? != bytes.len() || xxh3_64(&bytes) != place.hash {
            return Err(changed());
        }
        Ok((place.line, place.start, bytes))
    }

    fn uuids(&self) -> Option<Vec<String>> {
        let members = self.members.borrow();
        let queued = members.iter().filter(|(set, _)| *set == SET_QUEUED).map(|(_, key)| key.to_string());
        Some(self.by_uuid.keys().map(|uuid| uuid.to_string()).chain(queued).collect())
    }

    fn each(&self, visit: VisitLine<'_>) -> io::Result<()> {
        // Read ahead from where a row starts: the rows mostly lie in their
        // order, one after another; a row put in another's place does not.
        let (mut buffer, mut at) = (Vec::new(), 0u64);
        for (index, place) in self.places.iter().enumerate() {
            let length = place.length as usize;
            if place.start < at || place.start + length as u64 > at + buffer.len() as u64 {
                buffer.resize(length.max(READ_AHEAD), 0);
                let read = read_at(&self.file, place.start, &mut buffer)?;
                buffer.truncate(read);
                at = place.start;
                if read < length {
                    return Err(changed());
                }
            }
            let offset = (place.start - at) as usize;
            let bytes = &buffer[offset..offset + length];
            if xxh3_64(bytes) != place.hash {
                return Err(changed());
            }
            visit(index, place.line, place.start, bytes)?;
        }
        Ok(())
    }
}

/// Long records read whole in this process, one at a time: two at once are
/// what ended the nodes on 2026-12-11.
static LONG: fastctx_platform::sync::Mutex<()> = fastctx_platform::sync::Mutex::new(());

/// Held while a long record is read whole: the next one waits for it.
pub(crate) fn one_at_a_time() -> fastctx_platform::sync::MutexGuard<'static, ()> {
    if let Some(held) = LONG.try_lock() {
        return held;
    }
    let _doing = fastctx_platform::doing::doing("waiting for another long Claude record to be read");
    LONG.lock()
}
