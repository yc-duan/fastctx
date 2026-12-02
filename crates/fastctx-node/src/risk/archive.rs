//! The archive of a sealed conversation (`agent-pause-risk-control`, 留档):
//! a copy of every Claude Code record of it, taken on its machine once its
//! turn stopped, under the world's `risk-archive`, by its login and its
//! event. It is written aside and made whole by one rename, with a manifest
//! of what each file holds; a record is copied up to its last whole line.
//! It stays when the conversation is deleted, and goes with the world.

use super::Seal;
use crate::Node;
use fastctx_types::ResidentId;
use fastctx_types::logins::LoginId;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How long the archive waits for the conversation's turn to end.
const SETTLES_WITHIN: Duration = Duration::from_secs(30);
/// The longest an archive that could not be written waits to be tried again.
const AGAIN_AT_MOST: Duration = Duration::from_secs(60);
/// How much of a file is read at once.
const BLOCK: usize = 1 << 20;

/// What an archive holds, written last.
#[derive(Serialize)]
struct Manifest<'a> {
    event: &'a str,
    resident: &'a ResidentId,
    login: &'a LoginId,
    sealed_at: jiff::Timestamp,
    made_at: jiff::Timestamp,
    /// Whether its turn had ended as it was copied.
    settled: bool,
    sessions: Vec<String>,
    files: Vec<Entry>,
    /// What of it was gone as it was copied: a session with no record, or
    /// the conversation itself.
    missing: Vec<String>,
}

/// One file of an archive, by its path under the login's directory.
#[derive(Serialize)]
struct Entry {
    path: String,
    bytes: u64,
    lines: u64,
    sha256: String,
}

/// Where the archives of `login`'s conversations are.
pub(crate) fn of_login(world: &fastctx_types::layout::WorldDir, login: &LoginId) -> PathBuf {
    world.path().join("risk-archive").join(login.as_str())
}

/// The name of the archive of `seal`.
fn name(seal: &Seal) -> String {
    if seal.event.is_empty() { format!("sealed-{}", seal.resident) } else { seal.event.clone() }
}

/// Makes the archive of `seal` once its conversation's turn ended, or
/// a while passed, trying again until it is written, and made again should
/// it stop on a fault; then its originals may go.
pub(super) fn begin(node: &Arc<Node>, seal: Seal) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (node, seal) = (node.clone(), seal.clone());
        async move { archive(&node, &seal).await }
    });
}

/// Makes the archive of `seal`, as `begin` says.
async fn archive(node: &Arc<Node>, seal: &Seal) {
    let settled = settle(node, &seal.resident).await;
    let mut wait = Duration::from_secs(5);
    loop {
        let (working, kept) = (node.clone(), seal.clone());
        match fastctx_platform::task::blocking(move || make(&working, &kept, settled)).await {
            Ok(()) => break,
            Err(error) => {
                node.log.line(format_args!(
                    "archiving sealed {}: {error}; tried again in {} s",
                    seal.resident,
                    wait.as_secs()
                ));
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(AGAIN_AT_MOST);
            }
        }
    }
    if let Err(failure) = node.risk.archived(node, &seal.resident).await {
        node.log.line(format_args!("keeping that {}'s archive is made: {}", seal.resident, failure.message));
    }
}

/// Waits for the turn of `resident` to end, a while at most: whether it did.
async fn settle(node: &Node, resident: &ResidentId) -> bool {
    let until = tokio::time::Instant::now() + SETTLES_WITHIN;
    loop {
        if node.residents.now(resident).is_none_or(|now| now.turn.is_none()) {
            return true;
        }
        if tokio::time::Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Writes the archive of `seal`, unless it was made whole before.
fn make(node: &Node, seal: &Seal, settled: bool) -> io::Result<()> {
    let root = of_login(&node.world, &seal.login);
    let name = name(seal);
    let done = root.join(&name);
    if fastctx_platform::disk::is_there(done.join("manifest.json")) {
        return Ok(());
    }
    let part = root.join(format!("{name}.part"));
    if fastctx_platform::disk::is_there(&part) {
        fastctx_platform::disk::remove_dir_all(&part)?;
    }
    fastctx_platform::ensure_private_dir(&part)?;
    let mut files = Vec::new();
    let mut missing = Vec::new();
    let mut sessions = Vec::new();
    match node.residents.about(&seal.resident) {
        None => missing.push("the conversation".to_string()),
        Some((about, _)) => {
            fastctx_platform::publish(
                &part.join("about.json"),
                &serde_json::to_vec_pretty(&about).map_err(io::Error::other)?,
                fastctx_platform::Permissions::Private,
            )?;
            let home = crate::usage::login_dir(node, &about)
                .ok_or_else(|| io::Error::other("the conversation's login is not known here"))?;
            let mut kept = crate::data::host::claude_sessions(&node.world)?.remove(&seal.resident).unwrap_or_default();
            if let Some(session) = &about.session
                && !kept.iter().any(|(known, _)| known == session)
            {
                kept.push((
                    session.clone(),
                    fastctx_hosts::claude::exchange::sessions(node.world.path()).join(session),
                ));
            }
            for (session, exchange) in kept {
                let exchange = Some(exchange.as_path()).filter(|exchange| fastctx_platform::disk::is_dir(exchange));
                let projects = crate::data::host::claude_home(&home, exchange)?.join("projects");
                let (found, _) = crate::data::host::claude_session_files(&home, &session, exchange)?;
                let mut transcript = false;
                for path in found.iter().filter(|path| path.starts_with(&projects)) {
                    transcript |= path.extension().is_some_and(|extension| extension == "jsonl");
                    copy(path, &projects, &part.join("projects"), &mut files)?;
                }
                if !transcript {
                    missing.push(format!("the record of session {session}"));
                }
                sessions.push(session);
            }
        }
    }
    let manifest = Manifest {
        event: &seal.event,
        resident: &seal.resident,
        login: &seal.login,
        sealed_at: seal.at,
        made_at: jiff::Timestamp::now(),
        settled,
        sessions,
        files,
        missing,
    };
    fastctx_platform::publish(
        &part.join("manifest.json"),
        &serde_json::to_vec_pretty(&manifest).map_err(io::Error::other)?,
        fastctx_platform::Permissions::Private,
    )?;
    fastctx_platform::disk::rename(&part, &done)
}

/// Copies `path`, under `from`, to the same place under `to`: a directory
/// whole, a file up to its last whole line where it is a record.
fn copy(path: &Path, from: &Path, to: &Path, files: &mut Vec<Entry>) -> io::Result<()> {
    let metadata = fastctx_platform::disk::symlink_metadata(path)?;
    if metadata.is_dir() {
        for entry in fastctx_platform::disk::read_dir(path)? {
            copy(&entry?.path(), from, to, files)?;
        }
        return Ok(());
    }
    if !metadata.is_file() {
        return Ok(());
    }
    let rel = path.strip_prefix(from).map_err(io::Error::other)?;
    let target = to.join(rel);
    if let Some(parent) = target.parent() {
        fastctx_platform::ensure_private_dir(parent)?;
    }
    let mut source = fastctx_platform::disk::open(path)?;
    let length = source.metadata()?.len();
    let record = path.extension().is_some_and(|extension| extension == "jsonl");
    let cut = if record { last_line_end(&mut source, length)? } else { length };
    source.seek(SeekFrom::Start(0))?;
    let mut written = fastctx_platform::disk::create(&target)?;
    let (mut left, mut lines, mut digest, mut block) = (cut, 0u64, Sha256::new(), vec![0u8; BLOCK]);
    while left > 0 {
        let want = (left as usize).min(BLOCK);
        let read = source.read(&mut block[..want])?;
        if read == 0 {
            break;
        }
        let chunk = &block[..read];
        lines += chunk.iter().filter(|&&byte| byte == b'\n').count() as u64;
        digest.update(chunk);
        written.write_all(chunk)?;
        left -= read as u64;
    }
    written.sync_all()?;
    files.push(Entry {
        path: rel.to_string_lossy().replace('\\', "/"),
        bytes: cut - left,
        lines,
        sha256: format!("{:x}", digest.finalize()),
    });
    Ok(())
}

/// Where the last whole line of the file of `length` bytes ends: past its
/// last newline, or its beginning where it has none.
fn last_line_end(file: &mut std::fs::File, length: u64) -> io::Result<u64> {
    let mut end = length;
    let mut block = vec![0u8; 64 * 1024];
    while end > 0 {
        let start = end.saturating_sub(block.len() as u64);
        let size = (end - start) as usize;
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut block[..size])?;
        if let Some(at) = block[..size].iter().rposition(|&byte| byte == b'\n') {
            return Ok(start + at as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}
