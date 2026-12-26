//! Probe the streams actually selected for the page. A still cover
//! embedded in an audio recording is not a video track.

use super::codec;
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) enum Seek {
    Indexed,
    Transport,
    Sequential,
}

pub(super) struct Movie {
    pub seek: Seek,
    pub duration: u64,
    pub origin: i64,
    pub video: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub audio: Option<u32>,
}

fn fps(rate: &str) -> Option<f64> {
    let (n, d) = rate.split_once('/')?;
    let fps = n.parse::<f64>().ok()? / d.parse::<f64>().ok()?;
    (fps.is_finite() && fps > 0.).then_some(fps)
}

fn duration(item: &Value) -> Option<u64> {
    let seconds: f64 = item["duration"].as_str()?.parse().ok()?;
    (seconds.is_finite() && seconds > 0.).then_some((seconds * 1e6).round() as u64)
}

fn index(item: &Value) -> Option<u32> {
    item["index"].as_u64()?.try_into().ok()
}

/// Some recorders finalize a WebM without a duration. Count timestamps
/// locally without decoding pictures or retaining the packet list.
async fn last_packet(path: &Path, seek: Seek) -> Result<(u64, Option<f64>), String> {
    let mut cmd = codec::seek(path, 0, false);
    cmd.args(["-map", "0:V?", "-map", "0:a?"]);
    // Raw bitstreams have no packet timestamps. Only the decoder can
    // reconstruct their display order and clock.
    if !matches!(seek, Seek::Sequential) {
        cmd.args(["-c", "copy"]);
    }
    cmd.args(["-progress", "pipe:1", "-nostats", "-f", "null", "-"]);
    let (result, _) = codec::run(cmd, 64 * 1024).await?;
    let log = String::from_utf8_lossy(&result);
    let duration = log
        .lines()
        .filter_map(|row| row.strip_prefix("out_time_us=")?.parse::<u64>().ok())
        .max()
        .filter(|&us| us > 0)
        .ok_or("the duration of this recording is unknown")?;
    let frames = log.lines().filter_map(|line| line.strip_prefix("frame=")?.trim().parse::<u64>().ok()).max();
    let rate = frames.filter(|&n| n > 0).map(|n| n as f64 * 1e6 / duration as f64);
    Ok((duration, rate))
}

pub(super) async fn probe(path: &Path) -> Result<Movie, String> {
    let mut cmd = codec::command("ffprobe");
    cmd.args(["-loglevel","error","-show_entries",
        "format=format_name,start_time,duration:stream=codec_type,width,height,avg_frame_rate,index,duration:stream_disposition=attached_pic:stream_side_data=rotation",
        "-print_format","json"]).arg(path);
    let (result, _) = codec::run(cmd, 256 * 1024).await?;
    let info: Value = serde_json::from_slice(&result).map_err(|e| format!("reading ffprobe output: {e}"))?;
    let streams = info["streams"].as_array().ok_or("ffprobe found no streams")?;
    let picture = streams.iter().find(|v| v["codec_type"] == "video" && v["disposition"]["attached_pic"] != 1);
    let video = picture.and_then(index);
    let audio = streams.iter().find(|v| v["codec_type"] == "audio").and_then(index);
    if video.is_none() && audio.is_none() {
        return Err("the file has no video or audio stream".into());
    }
    let seek = match info["format"]["format_name"].as_str() {
        Some("h264" | "hevc" | "mpegvideo" | "m4v") => Seek::Sequential,
        Some("mpegts" | "mpeg") => Seek::Transport,
        _ => Seek::Indexed,
    };
    let (length, measured) = match duration(&info["format"]).or_else(|| streams.iter().filter_map(duration).max()) {
        Some(d) => (d, None),
        None => last_packet(path, seek).await?,
    };
    let mut width = picture.and_then(|p| p["width"].as_u64()?.try_into().ok());
    let mut height = picture.and_then(|p| p["height"].as_u64()?.try_into().ok());
    if picture
        .and_then(|p| p["side_data_list"].as_array())
        .is_some_and(|data| data.iter().filter_map(|d| d["rotation"].as_i64()).any(|n| n.rem_euclid(180) == 90))
    {
        std::mem::swap(&mut width, &mut height);
    }
    Ok(Movie {
        seek,
        duration: length,
        origin: info["format"]["start_time"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .map(|seconds| (seconds * 1e6).round() as i64)
            .unwrap_or(0),
        video,
        width,
        height,
        fps: picture.and_then(|v| match seek {
            Seek::Sequential => measured,
            _ => fps(v["avg_frame_rate"].as_str()?).or(measured),
        }),
        audio,
    })
}
