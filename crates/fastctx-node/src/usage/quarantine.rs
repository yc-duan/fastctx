//! Preserves unreadable committed rows before blanking them in the active
//! ledger. A row is blanked, not cut out: every byte after it stays where it
//! was, so what reads the ledger by its offsets (its copy into the asset
//! library, `assets::activity`) still finds whole rows where it stood.
use super::ledger::Entry;
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Read as _, Seek as _, SeekFrom};
use std::path::Path;

/// Stream committed lines, preserving their physical positions even when
/// a damaged line must be quarantined. The caller serializes writers.
pub(super) fn visit(
    path: &Path,
    mut file: std::fs::File,
    (mut offset, mut line): (u64, u64),
    mut visit: impl FnMut(u64, Entry) -> io::Result<()>,
) -> io::Result<(u64, u64)> {
    let end = file.metadata()?.len();
    file.seek(SeekFrom::Start(offset))?;
    let mut input = io::BufReader::new(file.take(end.saturating_sub(offset)));
    let mut raw = Vec::new();
    let mut damaged = Vec::new();
    loop {
        raw.clear();
        input.read_until(b'\n', &mut raw)?;
        let Some(content) = raw.strip_suffix(b"\n") else { break };
        line += 1;
        if !blank(content) {
            match serde_json::from_slice(content) {
                Ok(row) => visit(offset, row)?,
                Err(error) => {
                    let directory = path.parent().expect("ledger directory").join("quarantine");
                    fastctx_platform::ensure_private_dir(&directory)?;
                    let day = path.file_stem().and_then(|s| s.to_str()).unwrap_or("ledger");
                    let key = format!("{day}-{:x}.json", Sha256::digest(&raw));
                    let destination = directory.join(key);
                    if !fastctx_platform::disk::exists(&destination)? {
                        let record = serde_json::json!({
                            "file": path.file_name(), "line": line, "offset": offset,
                            "error": error.to_string(), "bytes": raw,
                        });
                        fastctx_platform::publish(
                            &destination,
                            &serde_json::to_vec(&record)?,
                            fastctx_platform::Permissions::Private,
                        )?;
                    }
                    damaged.push((offset, content.len()));
                }
            }
        }
        offset += raw.len() as u64;
    }
    drop(input);
    if !damaged.is_empty() {
        let mut bytes = fastctx_platform::disk::read(path)?;
        if bytes.len() as u64 != end {
            return Err(io::Error::other("ledger changed while quarantining a row"));
        }
        for (start, size) in damaged {
            let start = start as usize;
            bytes[start..start + size].fill(b' ');
        }
        fastctx_platform::publish(path, &bytes, fastctx_platform::Permissions::Private)?;
    }
    Ok((offset, line))
}

pub(super) fn each(path: &Path, mut visit: impl FnMut(Entry)) -> io::Result<()> {
    let opened = fastctx_platform::disk::open(path)?;
    self::visit(path, opened, (0, 0), |_, entry| {
        visit(entry);
        Ok(())
    })?;
    Ok(())
}

/// Whether a row is nothing: empty, or a row blanked here.
pub(super) fn blank(content: &[u8]) -> bool {
    content.iter().all(u8::is_ascii_whitespace)
}

pub(super) fn count(path: &Path) -> io::Result<usize> {
    match fastctx_platform::disk::read_dir(path.join("quarantine")) {
        Ok(mut entries) => entries.try_fold(0, |count, entry| {
            Ok(count + usize::from(entry?.path().extension().is_some_and(|s| s == "json")))
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}
