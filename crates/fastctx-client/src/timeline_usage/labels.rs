//! Repeated names are interned. Action previews are needed only for a
//! search or the selected page, not for ordering, counts or totals.
//! Append them together and let large readings spill to an anonymous
//! temporary file, like a conversation export. No history bodies or
//! durable indexes are kept here.

use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::Arc;

const INLINE: usize = 2 << 20;
const BLOCK: usize = 64 << 10;
const MAX_LABEL: usize = 100 * 4;

#[derive(Default)]
pub(super) struct Names {
    entries: HashSet<Arc<str>>,
    bytes: usize,
}

impl Names {
    pub fn use_name(&mut self, name: &str) -> Arc<str> {
        if let Some(existing) = self.entries.get(name) {
            return existing.clone();
        }
        let text = Arc::<str>::from(name);
        self.bytes += name.len() + 32;
        self.entries.insert(text.clone());
        text
    }

    pub fn prune(&mut self) {
        self.entries.retain(|s| {
            let used = Arc::strong_count(s) > 1;
            if !used {
                self.bytes -= s.len() + 32;
            }
            used
        });
    }

    pub fn footprint(&self) -> usize {
        self.bytes + self.entries.capacity() * 20
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Label {
    offset: u32,
    length: u16,
}

pub(super) struct Labels {
    spool: tempfile::SpooledTempFile,
    written: usize,
    tail: Vec<u8>,
    first: usize,
    page: Vec<u8>,
}

impl Default for Labels {
    fn default() -> Self {
        Self { spool: tempfile::spooled_tempfile(INLINE), written: 0, tail: Vec::new(), first: 0, page: Vec::new() }
    }
}

impl Labels {
    pub fn push(&mut self, text: &str) -> Label {
        debug_assert!(text.len() <= MAX_LABEL);
        let offset = self.written + self.tail.len();
        self.tail.extend_from_slice(text.as_bytes());
        Label { offset: offset as u32, length: text.len() as u16 }
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if self.tail.len() < BLOCK {
            return Ok(());
        }
        let end = self.written + self.tail.len();
        if end > 256 << 20 {
            return Err(io::Error::other("the usage preview exceeds its scratch space budget"));
        }
        self.spool.seek(SeekFrom::Start(self.written as u64))?;
        self.spool.write_all(&self.tail)?;
        self.written = end;
        self.tail.clear();
        Ok(())
    }

    pub fn footprint(&self) -> usize {
        let inline = if self.spool.is_rolled() { 0 } else { self.written.next_power_of_two() };
        inline + self.tail.capacity() + self.page.capacity()
    }

    pub fn get(&mut self, label: Label) -> io::Result<&str> {
        let start = label.offset as usize;
        let end = start + label.length as usize;
        let bytes = if start >= self.written {
            &self.tail[start - self.written..end - self.written]
        } else {
            // Search walks newest first. Read the block containing the
            // start, plus enough overlap to include a crossing label.
            if start < self.first || end > self.first + self.page.len() {
                self.first = start / BLOCK * BLOCK;
                self.page.resize((self.written - self.first).min(BLOCK + MAX_LABEL), 0);
                self.spool.seek(SeekFrom::Start(self.first as u64))?;
                self.spool.read_exact(&mut self.page)?;
            }
            &self.page[start - self.first..end - self.first]
        };
        std::str::from_utf8(bytes).map_err(io::Error::other)
    }
}
