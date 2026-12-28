//! Selection and rendering need the same terminal rows. Keep a bounded
//! set of decoded rows, including handles to already spooled images. If
//! either budget is exceeded, reread the original prefix as before.

use super::{Line, Lines};
use std::fs::File;
use std::io::{self, Read as _, Seek as _};

const MAX_ROWS: usize = 1024;
const MAX_BYTES: usize = 1 << 20;

pub(super) struct Rows {
    kept: Option<Vec<Line<'static>>>,
    left: usize,
}

impl Rows {
    pub(super) fn new() -> Self {
        Self { kept: Some(Vec::new()), left: MAX_BYTES }
    }

    pub(super) fn remember(&mut self, line: Line<'_>) {
        let Some(kept) = &mut self.kept else { return };
        let bytes = line.parts.retained_bytes();
        if kept.len() == MAX_ROWS || bytes > self.left {
            self.kept = None;
            return;
        }
        self.left -= bytes;
        kept.push(Line { parts: line.parts.into_owned(), ..line });
    }

    pub(super) fn visit(
        &self,
        file: &mut File,
        size: u64,
        mut visit: impl FnMut(u64, &Line<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        if let Some(kept) = &self.kept {
            for (id, line) in kept.iter().enumerate() {
                visit(id as u64, line)?;
            }
        } else {
            file.rewind()?;
            let mut lines = Lines::new(file.take(size));
            let mut id = 0;
            while let Some(line) = lines.next_line()? {
                visit(id, &line)?;
                id += 1;
            }
        }
        Ok(())
    }
}
