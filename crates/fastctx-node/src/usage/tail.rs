//! A day's file of the ledger read on from where it was last read. The
//! ledger only ever appends to a day's file, under the book's lock
//! (`ledger::append`, which cuts a torn last line before it writes), so what
//! was read stays as it was; a file that is not the one read before (shorter,
//! or other first bytes) is read again whole. A line that is no row is set
//! aside as the ledger sets it aside (`quarantine`), and the file read again.

use super::ledger::Entry;
use sha2::{Digest, Sha256};
use std::io::{self, Read as _, Seek, SeekFrom};
use std::path::Path;

/// What a day's file is checked by: its first bytes, up to this many.
const HEAD: u64 = 4096;

/// How far a day's file has been read.
#[derive(Clone, Default)]
pub(super) struct Tail {
    /// The bytes read: through its last whole line.
    read: u64,
    lines: u64,
    /// The digest of its first bytes, up to `HEAD` of those read.
    head: [u8; 32],
}

impl Tail {
    /// None resets the destination before a new file. An error leaves the
    /// tail empty so a later read cannot append to a half-applied prefix.
    pub fn visit(
        &mut self,
        file: &Path,
        mut accept: impl FnMut(Option<(u64, Entry)>) -> io::Result<()>,
    ) -> io::Result<bool> {
        let before = std::mem::take(self);
        let mut opened = match fastctx_platform::disk::open(file) {
            Ok(opened) => opened,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                accept(None)?;
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        let len = opened.metadata()?.len();
        let same = before.read > 0 && before.read <= len && head(&mut opened, before.read)? == before.head;
        if same && len == before.read {
            *self = before;
            return Ok(true);
        }
        let from = if same {
            (before.read, before.lines)
        } else {
            accept(None)?;
            (0, 0)
        };
        let (read, lines) = super::quarantine::visit(file, opened, from, |offset, row| accept(Some((offset, row))))?;
        let digest = if same && before.read >= HEAD {
            before.head
        } else {
            head(&mut fastctx_platform::disk::open(file)?, read)?
        };
        *self = Self { read, lines, head: digest };
        Ok(true)
    }
}

/// The digest of a file's first bytes, up to `HEAD` of the `read` given.
fn head(file: &mut std::fs::File, read: u64) -> io::Result<[u8; 32]> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.take(read.min(HEAD)).read_to_end(&mut bytes)?;
    Ok(Sha256::digest(&bytes).into())
}
