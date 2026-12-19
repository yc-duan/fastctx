//! File length and selected span tell a context read from a full scan.
//! RSS is sampled at the boundaries of each phase for large files. It
//! includes other work running in this process and is not an allocation
//! count for the transcript.

use super::file_rows::HELD_MOST;
use fastctx_platform::readings::{Gauge, gauge};
use std::sync::LazyLock;

static FILE: LazyLock<&Gauge> = LazyLock::new(|| gauge("claude.record_max_bytes"));
static SPAN: LazyLock<&Gauge> = LazyLock::new(|| gauge("claude.read_span_max_bytes"));
static RSS: LazyLock<&Gauge> = LazyLock::new(|| gauge("claude.large_read_rss_sample_max_bytes"));

pub(super) struct Reading {
    large: bool,
}

impl Reading {
    pub fn start(file: u64, span: u64) -> Self {
        FILE.observe_max(file.try_into().unwrap_or(i64::MAX));
        SPAN.observe_max(span.try_into().unwrap_or(i64::MAX));
        let reading = Self { large: file > HELD_MOST };
        reading.sample();
        reading
    }

    pub fn sample(&self) {
        if self.large
            && let Ok(rss) = fastctx_platform::memory::resident()
        {
            RSS.observe_max(rss.try_into().unwrap_or(i64::MAX));
        }
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.sample();
    }
}
