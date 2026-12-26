//! A single verified HTTPS response streamed to a private, unnamed file.
//! Never propagate transport errors containing the signed request URI.

use fastctx_hosts::codex::SoundFile;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncWriteExt, BufWriter};

const MAX_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) struct Download {
    pub file: std::fs::File,
    pub size: u64,
    pub sha256: String,
}

fn official(url: &str) -> bool {
    let Ok(uri) = url.parse::<hyper::Uri>() else { return false };
    let Some(host) = uri.host() else { return false };
    uri.scheme_str() == Some("https")
        && uri.authority().is_some_and(|a| a.as_str() == host)
        && host.ends_with(".oaiusercontent.com")
        && host
            .split('.')
            .all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

pub(super) async fn take(file: &SoundFile) -> Result<Download, &'static str> {
    let url = file.url.as_deref().filter(|url| official(url)).ok_or("no usable Sound file grant")?;
    if file.size.is_some_and(|n| n == 0 || n > MAX_BYTES) {
        return Err("invalid Sound file size");
    }
    let mut reply = fastctx_net::web::public::get(url, "*/*").await.map_err(|_| "Sound file request failed")?;
    if reply.status != 200 {
        return Err("Sound file unavailable or expired");
    }
    let declared = reply.headers.get("content-length").and_then(|h| h.to_str().ok()?.parse::<u64>().ok());
    if declared.is_some_and(|n| n > MAX_BYTES || file.size.is_some_and(|expected| expected != n)) {
        return Err("unexpected Sound file length");
    }
    let temp = fastctx_platform::task::blocking(tempfile::tempfile).await.map_err(|_| "cannot stage the Sound file")?;
    let mut output = BufWriter::with_capacity(256 * 1024, tokio::fs::File::from_std(temp));
    let mut hash = Sha256::new();
    let mut header = Vec::with_capacity(12);
    let expected = file.size.or(declared);
    let mut size = 0;
    while let Some(chunk) = reply.chunk().await.map_err(|_| "Sound file transfer interrupted")? {
        size += chunk.len() as u64;
        if size > expected.unwrap_or(MAX_BYTES) {
            return Err("Sound file exceeded its declared length");
        }
        header.extend_from_slice(&chunk[..chunk.len().min(12 - header.len())]);
        output.write_all(&chunk).await.map_err(|_| "writing the Sound file failed")?;
        hash.update(&chunk);
    }
    if size == 0 || expected.is_some_and(|n| n != size) {
        return Err("incomplete Sound file");
    }
    if file.mime == "audio/wav" && (!header.starts_with(b"RIFF") || header.get(8..) != Some(b"WAVE")) {
        return Err("Sound returned no WAV audio");
    }
    output.flush().await.map_err(|_| "could not finish the Sound file")?;
    Ok(Download { file: output.into_inner().into_std().await, size, sha256: format!("{:x}", hash.finalize()) })
}
