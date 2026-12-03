//! The record files Claude Code keeps of a login's sessions, and reading
//! what of each has not been read yet: whole lines only, a bounded amount at
//! a time, a line too long to read skipped to its end over as many reads as
//! it takes, and counted.

use sha2::{Digest, Sha256};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::SystemTime;

/// The most of a file read in one pass.
pub(super) const READ_AT_ONCE: usize = 8 << 20;
/// How much of a file's beginning tells it from another of its name.
pub(super) const PREFIX: u64 = 4096;

/// A record file of a login, by its path under the login's directory.
pub(super) struct Listed {
    pub(super) rel: String,
    pub(super) size: u64,
    pub(super) modified: Option<SystemTime>,
}

/// The record files of a login, and the directories among them that could
/// not be read: what was in those is not known to be gone.
pub(super) struct Listing {
    pub(super) files: Vec<Listed>,
    /// Each directory not read, by its path under the login's directory.
    pub(super) unread: Vec<String>,
    /// Whether the login's sessions could be listed at all.
    pub(super) whole: bool,
}

impl Listing {
    /// Whether the file `rel`, not listed, is known to be gone: its
    /// directory was read.
    pub(super) fn gone(&self, rel: &str) -> bool {
        self.whole && !self.unread.iter().any(|unread| rel.starts_with(&format!("{unread}/")))
    }
}

/// Every record file of the login at `dir`: each session's under its
/// project, and each of its subagents' beside it. A directory that cannot
/// be read is named, and the rest is listed all the same.
pub(super) fn list(dir: &Path) -> Listing {
    let mut listing = Listing { files: Vec::new(), unread: Vec::new(), whole: true };
    let projects = match fastctx_platform::disk::read_dir(dir.join("projects")) {
        Ok(entries) => entries,
        Err(_) => {
            listing.whole = false;
            return listing;
        }
    };
    for project in projects {
        let Ok(project) = project else {
            listing.whole = false;
            continue;
        };
        let project_rel = format!("projects/{}", project.file_name().to_string_lossy());
        match project.file_type() {
            Ok(kind) if kind.is_dir() => {}
            Ok(_) => continue,
            Err(_) => {
                listing.unread.push(project_rel);
                continue;
            }
        }
        let Ok(entries) = fastctx_platform::disk::read_dir(project.path()) else {
            listing.unread.push(project_rel);
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                listing.unread.push(project_rel.clone());
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                listing.unread.push(project_rel.clone());
                continue;
            };
            if kind.is_file() && name.ends_with(".jsonl") {
                match entry.metadata() {
                    Ok(metadata) => listing.files.push(Listed {
                        rel: format!("{project_rel}/{name}"),
                        size: metadata.len(),
                        modified: metadata.modified().ok(),
                    }),
                    Err(_) => listing.unread.push(project_rel.clone()),
                }
            } else if kind.is_dir() {
                let subagents_rel = format!("{project_rel}/{name}/subagents");
                let inner = match fastctx_platform::disk::read_dir(entry.path().join("subagents")) {
                    Ok(inner) => inner,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(_) => {
                        listing.unread.push(subagents_rel);
                        continue;
                    }
                };
                for agent in inner {
                    let Ok(agent) = agent else {
                        listing.unread.push(subagents_rel.clone());
                        continue;
                    };
                    let agent_name = agent.file_name().to_string_lossy().into_owned();
                    if !agent_name.ends_with(".jsonl") {
                        continue;
                    }
                    match agent.file_type() {
                        Ok(kind) if kind.is_file() => {}
                        Ok(_) => continue,
                        Err(_) => {
                            listing.unread.push(subagents_rel.clone());
                            continue;
                        }
                    }
                    match agent.metadata() {
                        Ok(metadata) => listing.files.push(Listed {
                            rel: format!("{subagents_rel}/{agent_name}"),
                            size: metadata.len(),
                            modified: metadata.modified().ok(),
                        }),
                        Err(_) => listing.unread.push(subagents_rel.clone()),
                    }
                }
            }
        }
    }
    listing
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

/// Where the last whole line of the first `size` bytes of `path` ends: past
/// its last newline, or its beginning where it has none.
pub(super) fn last_line_end(path: &Path, size: u64) -> io::Result<u64> {
    let mut file = fastctx_platform::disk::open(path)?;
    let mut end = size;
    let mut block = vec![0u8; 64 * 1024];
    while end > 0 {
        let start = end.saturating_sub(block.len() as u64);
        let length = (end - start) as usize;
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut block[..length])?;
        if let Some(at) = block[..length].iter().rposition(|&byte| byte == b'\n') {
            return Ok(start + at as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

/// What a read gave: the whole lines past where it began, each with where it
/// begins in the file; where the next read begins; the lines that could not
/// be read; whether a line too long to read is being skipped; how many bytes
/// it read; and whether it read to the file's end, a line not ended yet left.
pub(super) struct Lines {
    pub(super) lines: Vec<(u64, String)>,
    pub(super) next: u64,
    pub(super) skipped: u32,
    pub(super) skipping: bool,
    pub(super) read: u64,
    pub(super) end: bool,
}

/// Reads the whole lines `path` holds from `from`, up to `at_most` bytes, at
/// most `READ_AT_ONCE`. A read that begins inside a line, or while one too
/// long to read is being skipped, goes on from the next one; a line longer
/// than `READ_AT_ONCE`, or not text, is skipped and counted once; a line not
/// ended yet is left for the next read, as is one longer than a read held
/// short of `READ_AT_ONCE`.
pub(super) fn read(path: &Path, from: u64, mut skipping: bool, at_most: usize) -> io::Result<Lines> {
    let at_most = at_most.clamp(1, READ_AT_ONCE);
    let mut file = fastctx_platform::disk::open(path)?;
    let mut skipped = 0;
    // Begun inside a line, as a cut taken by an earlier build while a line
    // was written leaves it: that line was not this read's to take.
    if !skipping && from > 0 {
        file.seek(SeekFrom::Start(from - 1))?;
        let mut before = [0u8; 1];
        skipping = file.read(&mut before)? == 1 && before[0] != b'\n';
    }
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::with_capacity(64 << 10);
    (&mut file).take(at_most as u64).read_to_end(&mut bytes)?;
    let (read, end) = (bytes.len() as u64, bytes.len() < at_most);
    let mut lines = Vec::new();
    let mut at = 0usize;
    while let Some(end) = bytes[at..].iter().position(|byte| *byte == b'\n') {
        let line = &bytes[at..at + end];
        if skipping {
            skipping = false;
        } else {
            match std::str::from_utf8(line) {
                Ok(text) => lines.push((from + at as u64, text.to_string())),
                Err(_) => skipped += 1,
            }
        }
        at += end + 1;
    }
    // Nothing whole in a full read: a line longer than a read, skipped to its
    // end over the reads it takes, counted as it begins to be. A read held
    // short leaves it for a whole one.
    if at == 0 && bytes.len() == READ_AT_ONCE {
        if !skipping {
            skipped += 1;
        }
        return Ok(Lines { lines, next: from + bytes.len() as u64, skipped, skipping: true, read, end: false });
    }
    Ok(Lines { lines, next: from + at as u64, skipped, skipping, read, end })
}
