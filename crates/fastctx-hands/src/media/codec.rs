//! Run a local decoder with ordinary file input only. Pipe limits and
//! cancellation apply while it is running, including on malformed files.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

const CONTAINERS: &str = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,asf,flv,mpeg,mpegts,mpegvideo,m4v,h264,hevc,ogg,mp3,wav,flac,aac,ac3,eac3,aiff,amr,ape,au,caf,wv,w64,opus,adts,loas,rm,tta,mxf,ivf,amrnb,amrwb,dsf,dts,mpc,mpc8,flv_live";
const DIAGNOSTICS: usize = 256 * 1024;

pub(super) fn command(tool: &str) -> Command {
    let mut cmd = Command::new(tool);
    cmd.kill_on_drop(true).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).args([
        "-hide_banner",
        "-max_alloc",
        "268435456",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        CONTAINERS,
        "-probesize",
        "8388608",
        "-analyzeduration",
        "8000000",
    ]);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd
}

pub(super) fn seek(path: &Path, at: u64, frame: bool) -> Command {
    let mut cmd = command("ffmpeg");
    cmd.args([
        "-nostdin",
        "-loglevel",
        if frame { "info" } else { "error" },
        "-threads",
        "2",
        "-filter_threads",
        "2",
        "-max_pixels",
        "67108864",
    ]);
    if at > 0 {
        cmd.arg("-ss").arg(format!("{at}us"));
    }
    if frame {
        cmd.arg("-copyts");
    }
    cmd.arg("-i").arg(path);
    cmd
}

async fn read(pipe: impl AsyncRead + Unpin, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    pipe.take(limit as u64 + 1).read_to_end(&mut out).await.map_err(|e| e.to_string())?;
    if out.len() > limit {
        return Err("the decoder exceeded the size of one sample; try a lower resolution".into());
    }
    Ok(out)
}

pub(super) async fn run(mut cmd: Command, limit: usize) -> Result<(Vec<u8>, String), String> {
    let name = cmd.as_std().get_program().to_string_lossy().into_owned();
    let mut child = cmd.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!("{name} was not found. Install FFmpeg with ffprobe on the computer holding the media, in the Fastctx service's PATH")
        } else {
            format!("could not start {name}: {error}")
        }
    })?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let finish = async {
        let (data, notes, status) = tokio::try_join!(read(stdout, limit), read(stderr, DIAGNOSTICS), async {
            child.wait().await.map_err(|e| e.to_string())
        },)?;
        if !status.success() {
            // Diagnostics can contain file metadata or physical paths
            // that do not belong in the other computer's answer.
            let log = String::from_utf8_lossy(&notes);
            let reason = if log.contains("whitelist") {
                "use a self-contained video or audio file, not a playlist or an external resource"
            } else if log.contains("Unrecognized option") {
                "the installed FFmpeg is missing a required option"
            } else if log.contains("Permission denied") {
                "the file could not be opened for reading"
            } else {
                "the recording is unreadable or uses an unsupported format or codec"
            };
            return Err(format!("{name} could not decode this file ({status}): {reason}"));
        }
        Ok((data, String::from_utf8_lossy(&notes).into_owned()))
    };
    tokio::time::timeout(Duration::from_secs(30), finish)
        .await
        .map_err(|_| format!("{name} took too long to read this part of the recording"))?
}
