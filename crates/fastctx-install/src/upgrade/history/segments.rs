//! Versions 1 and 2 spool one line per JSON record. Visit each segment
//! in sequence, allowing the overlap at a rotation without double output.

use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
};

#[derive(Deserialize)]
struct Line {
    seq: u64,
    text: Option<String>,
    raw_bytes: Option<String>,
    stream_encoding: Option<String>,
    #[serde(default)]
    truncated: bool,
    #[serde(default)]
    had_loss: bool,
}

pub(super) fn read(dir: &Path, to: &mut impl Write) -> Result<bool> {
    let mut seq = 0;
    let mut partial = false;
    let mut found = false;
    let mut bytes = Vec::new();
    for path in super::files::entries(dir)? {
        let segment = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("segment-"))
            .and_then(|s| s.strip_suffix(".jsonl"));
        if !segment.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        found = true;
        let mut reader = BufReader::new(super::file(&path)?);
        loop {
            bytes.clear();
            if reader.by_ref().take(4 << 20).read_until(b'\n', &mut bytes)? == 0 {
                break;
            }
            ensure!(bytes.ends_with(b"\n"), "incomplete or oversized record in {}", path.display());
            let line: Line =
                serde_json::from_slice(&bytes).with_context(|| format!("invalid record in {}", path.display()))?;
            partial |= line.truncated || line.had_loss;
            if line.seq <= seq {
                continue;
            }
            partial |= line.seq != seq + 1;
            seq = line.seq;
            if let Some(raw) = line.raw_bytes {
                to.write_all(&STANDARD.decode(raw)?)?;
                let ending: &[u8] = match line.stream_encoding.as_deref() {
                    Some("utf16-le") => &[10, 0],
                    Some("utf16-be") => &[0, 10],
                    Some("utf32-le") => &[10, 0, 0, 0],
                    Some("utf32-be") => &[0, 0, 0, 10],
                    _ => b"\n",
                };
                to.write_all(ending)?;
            } else {
                writeln!(to, "{}", line.text.unwrap_or_default())?;
            }
        }
    }
    Ok(partial || !found)
}
