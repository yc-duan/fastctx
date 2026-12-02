//! The record files Claude Code keeps of a login's sessions, and reading
//! what of each has not been read yet: whole lines only, a bounded amount at
//! a time, a line too long to read skipped and counted.

use sha2::{Digest, Sha256};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// The most of a file read in one pass.
pub(super) const READ_AT_ONCE: usize = 8 << 20;
/// How much of a file's beginning tells it from another of its name.
pub(super) const PREFIX: u64 = 4096;

/// A record file of a login, by its path under the login's directory.
pub(super) struct Listed {
    pub(super) rel: String,
    pub(super) size: u64,
}

/// Every record file of the login at `dir`: each session's under its
/// project, and each of its subagents' beside it.
pub(super) fn list(dir: &Path) -> io::Result<Vec<Listed>> {
    let projects = dir.join("projects");
    let mut found = Vec::new();
    let entries = match fastctx_platform::disk::read_dir(&projects) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
        Err(error) => return Err(error),
    };
    for project in entries {
        let project = project?;
        if !project.file_type()?.is_dir() {
            continue;
        }
        let project_name = project.file_name().to_string_lossy().into_owned();
        for entry in fastctx_platform::disk::read_dir(project.path())? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type()?;
            if kind.is_file() && name.ends_with(".jsonl") {
                let size = entry.metadata()?.len();
                found.push(Listed { rel: format!("projects/{project_name}/{name}"), size });
            } else if kind.is_dir() {
                let subagents = entry.path().join("subagents");
                let Ok(inner) = fastctx_platform::disk::read_dir(&subagents) else { continue };
                for agent in inner {
                    let agent = agent?;
                    let agent_name = agent.file_name().to_string_lossy().into_owned();
                    if agent.file_type()?.is_file() && agent_name.ends_with(".jsonl") {
                        let size = agent.metadata()?.len();
                        let rel = format!("projects/{project_name}/{name}/subagents/{agent_name}");
                        found.push(Listed { rel, size });
                    }
                }
            }
        }
    }
    Ok(found)
}

/// The session a record file is of: its own name, or that of the directory
/// its subagents' files are under.
pub(super) fn session_of(rel: &str) -> Option<&str> {
    let mut parts = rel.split('/');
    let (Some("projects"), Some(_), Some(name)) = (parts.next(), parts.next(), parts.next()) else { return None };
    match parts.next() {
        None => name.strip_suffix(".jsonl"),
        Some("subagents") => Some(name),
        Some(_) => None,
    }
}

/// The digest of a file's first `length` bytes, hex.
pub(super) fn prefix(path: &Path, length: u64) -> io::Result<String> {
    let mut file = fastctx_platform::disk::open(path)?;
    let mut bytes = Vec::with_capacity(length as usize);
    (&mut file).take(length).read_to_end(&mut bytes)?;
    if (bytes.len() as u64) < length {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the file is shorter than it was"));
    }
    Ok(Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect())
}

/// What a read gave: the whole lines past where it began, where the next
/// read begins, and the lines that could not be read.
pub(super) struct Lines {
    pub(super) lines: Vec<String>,
    pub(super) next: u64,
    pub(super) skipped: u32,
}

/// Reads the whole lines `path` holds from `from`, up to `READ_AT_ONCE`
/// bytes. A read that begins inside a line goes on from the next one; a line
/// longer than a read can hold, or not text, is skipped once its end is
/// there; a line not ended yet is left for the next read.
pub(super) fn read(path: &Path, from: u64) -> io::Result<Lines> {
    let mut file = fastctx_platform::disk::open(path)?;
    let mut start = from;
    let mut skipped = 0;
    // Begun inside a line, as a cut taken while a line was written leaves
    // it: that line was not this read's to take.
    let mut inside = false;
    if from > 0 {
        file.seek(SeekFrom::Start(from - 1))?;
        let mut before = [0u8; 1];
        inside = file.read(&mut before)? == 1 && before[0] != b'\n';
    }
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity(64 << 10);
    (&mut file).take(READ_AT_ONCE as u64).read_to_end(&mut bytes)?;
    let mut lines = Vec::new();
    let mut at = 0usize;
    while let Some(end) = bytes[at..].iter().position(|byte| *byte == b'\n') {
        let line = &bytes[at..at + end];
        if inside {
            inside = false;
        } else {
            match std::str::from_utf8(line) {
                Ok(text) => lines.push(text.to_string()),
                Err(_) => skipped += 1,
            }
        }
        at += end + 1;
    }
    start += at as u64;
    // Nothing whole in a full read: a line longer than a read, skipped to
    // its end where its end is there.
    if at == 0
        && bytes.len() == READ_AT_ONCE
        && let Some(end) = end_of_line(&mut file, from + bytes.len() as u64)?
    {
        return Ok(Lines { lines, next: end, skipped: skipped + u32::from(!inside) });
    }
    Ok(Lines { lines, next: start, skipped })
}

/// Where the line going on at `from` ends, past its newline, if it ends.
fn end_of_line(file: &mut std::fs::File, from: u64) -> io::Result<Option<u64>> {
    file.seek(SeekFrom::Start(from))?;
    let mut chunk = vec![0u8; 1 << 20];
    let mut at = from;
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            return Ok(None);
        }
        if let Some(end) = chunk[..read].iter().position(|byte| *byte == b'\n') {
            return Ok(Some(at + end as u64 + 1));
        }
        at += read as u64;
    }
}
