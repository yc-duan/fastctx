//! Whether a record still holds what a reading read of it.
//!
//! Claude Code adds to its record as a session goes on, and now and then
//! truncates and rewrites it in place (verified 2026-10-04). A reading
//! reads as far as the file reached when it began: rows written since are
//! the next reading's, and no reason to read again. A file cut short (even
//! for a moment, put back as it was: the reading met its end too soon),
//! replaced at its path, or changed in any byte the reading took or judged
//! by fails the reading as interrupted, to be read again.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use fastctx_platform::file_read::{self, Snapshot};
use xxhash_rust::xxh3::Xxh3;

/// What a reading fails with when the record changed under it.
pub(super) fn changed() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "Claude transcript changed while it was being read")
}

/// Reads from `offset` until `buffer` is full or the file ends: how much
/// was read.
pub(super) fn read_at(file: &File, offset: u64, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        #[cfg(unix)]
        let read = std::os::unix::fs::FileExt::read_at(file, &mut buffer[filled..], offset + filled as u64);
        #[cfg(windows)]
        let read = std::os::windows::fs::FileExt::seek_read(file, &mut buffer[filled..], offset + filled as u64);
        match read {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

/// A reader each byte read through which is hashed and counted: all a
/// scan took of the file, a last line it stopped in the middle of too.
pub(super) struct Hashed<R> {
    inner: R,
    hash: Xxh3,
    read: u64,
}

impl<R> Hashed<R> {
    pub(super) fn new(inner: R) -> Self {
        Hashed { inner, hash: Xxh3::new(), read: 0 }
    }

    /// How many bytes were read through it.
    pub(super) fn count(&self) -> u64 {
        self.read
    }

    pub(super) fn digest(&self) -> u64 {
        self.hash.digest()
    }
}

impl<R: Read> Read for Hashed<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.hash.update(&buffer[..read]);
        self.read += read as u64;
        Ok(read)
    }
}

/// Fails as `changed` unless `path` still names `file`, as `began` found it
/// when the reading began, and neither is shorter than it was then. A path
/// gone for a moment, as a file is put in another's place, is the same.
pub(super) fn same(file: &File, path: &Path, began: &Snapshot) -> io::Result<()> {
    let named = match file_read::open(path) {
        Ok(named) => named,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(changed()),
        Err(error) => return Err(error),
    };
    let named = file_read::snapshot(&named, &named.metadata()?)?;
    if !named.same_file(began) || named.size < began.size || file.metadata()?.len() < began.size {
        return Err(changed());
    }
    Ok(())
}

/// As `same`, and the file's bytes from `from` to `to` still hash as
/// `digest`, the hash of what the reading took of them.
pub(super) fn unchanged(file: &File, path: &Path, began: &Snapshot, from: u64, to: u64, digest: u64) -> io::Result<()> {
    same(file, path, began)?;
    if hash_of(file, from, to)? != Some(digest) {
        return Err(changed());
    }
    Ok(())
}

/// Bytes a reading looked at to judge where to read, or to count its lines
/// (`super::back`, `super::latest`): a stretch of the file and its hash.
pub(super) struct Seen {
    pub(super) from: u64,
    pub(super) to: u64,
    pub(super) hash: u64,
}

/// Fails as `changed` unless each stretch `seen` still hashes as it did.
pub(super) fn still(file: &File, seen: &[Seen]) -> io::Result<()> {
    for stretch in seen {
        if hash_of(file, stretch.from, stretch.to)? != Some(stretch.hash) {
            return Err(changed());
        }
    }
    Ok(())
}

/// The hash of the file's bytes from `from` to `to`; none where it ends
/// before `to`.
fn hash_of(file: &File, from: u64, to: u64) -> io::Result<Option<u64>> {
    let mut hash = Xxh3::new();
    let mut buffer = vec![0; (1 << 20).min((to - from) as usize)];
    let mut at = from;
    while at < to {
        let length = buffer.len().min((to - at) as usize);
        if read_at(file, at, &mut buffer[..length])? != length {
            return Ok(None);
        }
        hash.update(&buffer[..length]);
        at += length as u64;
    }
    Ok(Some(hash.digest()))
}
