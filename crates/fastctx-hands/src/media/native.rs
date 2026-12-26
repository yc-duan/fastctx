//! Image and PCM decoding share a bounded worker budget. A timed-out
//! blocking read keeps its permit until it actually stops.

use super::{animation, wav};
use fastctx_platform::file_read::Snapshot;
use fastctx_types::media::{Page, Selection};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, oneshot};

static DECODERS: Semaphore = Semaphore::const_new(2);

pub(super) struct Input {
    file: File,
    cancelled: oneshot::Sender<()>,
    deadline: Instant,
}

impl Input {
    fn check(&self) -> io::Result<()> {
        if self.cancelled.is_closed() || Instant::now() >= self.deadline {
            return Err(io::Error::other("the media read was cancelled or timed out"));
        }
        Ok(())
    }
}

impl Read for Input {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.file.read(bytes)
    }
}

impl Seek for Input {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.check()?;
        self.file.seek(position)
    }
}

pub(super) async fn read(
    file: File,
    stamp: Snapshot,
    options: Selection,
    accepts: Option<bool>,
) -> Result<Option<Page>, String> {
    let (cancelled, receiver) = oneshot::channel();
    let deadline = Instant::now() + Duration::from_secs(75);
    let slot = DECODERS.acquire().await.map_err(|_| "the media reader stopped")?;
    let result = fastctx_platform::task::blocking(move || {
        let _slot = slot;
        let mut reader = BufReader::new(Input { file, cancelled, deadline });
        let prefix = reader.fill_buf().map_err(|e| e.to_string())?;
        if prefix.starts_with(b"RIFF") && prefix.get(8..12) == Some(b"WAVE") {
            return wav::read(reader, &stamp, options, accepts);
        }
        animation::read(reader, &stamp, options, accepts, deadline)
    })
    .await;
    drop(receiver);
    result
}
