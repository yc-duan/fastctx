//! One resumable transfer of a release package. Queue time is distinct
//! from a stalled transfer. File writes run outside the networking executor.

use super::{Endpoint, Intent, Link, Problem, Sized, Stream};
use crate::data::{CHUNK, DUE_WITHIN};
use fastctx_platform::task::blocking;
use fastctx_types::update::FailureReason;
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::Path,
    time::Duration,
};

fn disk(error: std::io::Error) -> Problem {
    Problem::new(FailureReason::Disk, error.to_string())
}

struct Sink {
    file: File,
    at: u64,
    failed: bool,
}

impl Sink {
    fn open(path: &Path, size: u64) -> Result<Self, Problem> {
        let mut file = fastctx_platform::disk::open_with(
            std::fs::OpenOptions::new().create(true).truncate(false).write(true),
            path,
        )
        .map_err(|error| Problem::new(FailureReason::Disk, format!("{}: {error}", path.display())))?;
        let mut at = file.seek(SeekFrom::End(0)).map_err(disk)?;
        if at > size {
            file.set_len(0).map_err(disk)?;
            at = file.seek(SeekFrom::Start(0)).map_err(disk)?;
        }
        Ok(Self { file, at, failed: false })
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.file.write_all(bytes).map_err(|error| {
            self.failed = true;
            error.to_string()
        })?;
        self.at += bytes.len() as u64;
        Ok(())
    }
}

pub(super) async fn download(
    link: &Link,
    version: &str,
    target: &str,
    size: u64,
    file: &Path,
    progress: &mut (dyn FnMut(u64, Option<u64>) + Send),
) -> Result<(), Problem> {
    let path = file.to_path_buf();
    let mut sink = blocking(move || Sink::open(&path, size)).await?;
    let have = sink.at;
    progress(have, Some(size));
    if have == size {
        return Ok(());
    }
    let Endpoint::Hub { upstreams, hub, cert } = link.inner.data_endpoint() else {
        return Err("packages come from the hub itself".into());
    };
    let (release, package) = (version.to_owned(), target.to_owned());
    let mut stream = Stream::to_hub(&upstreams, &hub, cert, &link.inner.key, move |key, proof| Intent::Package {
        key,
        proof,
        version: release,
        target: package,
        from: have,
    })
    .await
    .map_err(|why| Problem::from(format!("connecting for {target} of {version}: {why}")))?;
    let said: Sized = {
        let header = stream.hear();
        tokio::pin!(header);
        match tokio::time::timeout(Duration::from_secs(30), &mut header).await {
            Ok(answer) => answer?,
            Err(_) => {
                link.log_package(format!("waiting in {}'s queue for {target} of {version} (30 s)", link.hub_name()));
                // Large rollouts can keep a healthy member in the queue for
                // minutes. The acquisition's overall deadline also applies.
                tokio::time::timeout(Duration::from_secs(15 * 60), header)
                    .await
                    .map_err(|_| "the hub did not start the queued package in 15 minutes")??
            }
        }
    };
    if said.size != size {
        return Err(format!("the hub now holds {} bytes of the expected {size}", said.size).into());
    }
    while sink.at < size {
        let length = (size - sink.at).min(CHUNK as u64);
        let outcome;
        (sink, outcome) = stream.take_writing(length, sink, Sink::write).await?;
        progress(sink.at, Some(size));
        if let Err(why) = outcome {
            let stage = if sink.failed { "storing" } else { "receiving" };
            let reason = if sink.failed { FailureReason::Disk } else { FailureReason::Other };
            return Err(Problem::new(
                reason,
                format!("{stage} {target} of {version} at {}/{size} bytes: {why}", sink.at),
            ));
        }
    }
    let writing = stream.settling();
    blocking(move || {
        let _writing = writing;
        sink.file.sync_all().map_err(disk)
    })
    .await?;
    tokio::time::timeout(DUE_WITHIN, stream.done())
        .await
        .map_err(|_| "timed out acknowledging the completed package")??;
    Ok(())
}
