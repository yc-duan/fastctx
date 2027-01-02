//! Account for spaces that coexist rather than summing every phase. A
//! managed receiver can release its download before importing the records;
//! a manual packet remains the operator's and cannot be reclaimed for it.
use super::*;

use std::{
    cell::Cell,
    io::{self, Write},
};

const BLOCK: u64 = 4096;
pub(super) const RESERVE: u64 = 256 << 20;

/// Exported frames and their content objects are not part of a file
/// inventory. Sample free space as the actual output grows, rather than
/// expanding every conversation in memory or reserving its entire library.
pub(crate) struct Headroom<'a> {
    path: &'a Path,
    allowance: Cell<u64>,
}

impl<'a> Headroom<'a> {
    pub(super) fn at(path: &'a Path) -> Self {
        Self { path, allowance: Cell::new(0) }
    }

    pub(super) fn database_limit(&self) -> Result<u64> {
        files::space(self.path, 0)?;
        // During publication a complete SQLite file and the staged
        // replacement coexist. Subsequent objects have to check afresh.
        self.allowance.set(0);
        Ok(fastctx_platform::space::available(self.path)?.saturating_sub(RESERVE) / 2)
    }

    pub(crate) fn writing<'b, W: Write + 'b>(&'b self, file: W) -> impl Write + 'b {
        Checked { space: self, file }
    }
}

struct Checked<'a, W> {
    space: &'a Headroom<'a>,
    file: W,
}

impl<W: Write> Write for Checked<'_, W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let allowance = &self.space.allowance;
        if allowance.get() < buffer.len() as u64 {
            let left = fastctx_platform::space::available(self.space.path)?.saturating_sub(RESERVE);
            if left < buffer.len() as u64 {
                return Err(io::Error::new(io::ErrorKind::StorageFull, "login export reached the disk reserve"));
            }
            allowance.set(left.min(16 << 20));
        }
        let n = self.file.write(buffer)?;
        allowance.set(allowance.get().saturating_sub(n as u64));
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

pub(super) fn arrival(manifest: &Manifest, managed: bool, remaining: Option<u64>) -> u64 {
    let mut stage = 0u64;
    let mut import = 0u64;
    let mut overhead = 0u64;
    for (key, tree) in &manifest.trees {
        let blocks = tree.files.saturating_mul(BLOCK);
        overhead = overhead.saturating_add(blocks);
        let bytes = tree.bytes.saturating_add(blocks);
        stage = stage.saturating_add(bytes);
        if matches!(key.as_str(), "streams" | "rooms" | "originals") {
            import = import.saturating_add(bytes);
        }
    }
    let peak = if managed {
        // At the start of import, the staged files are in their final
        // locations. Keep headroom for the new databases and their WAL.
        stage.max(import.saturating_mul(2))
    } else {
        stage.saturating_add(import)
    };
    match remaining {
        Some(bytes) => peak.saturating_add(bytes).saturating_add(overhead),
        None => peak,
    }
}
