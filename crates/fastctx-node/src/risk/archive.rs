//! The archive of a sealed conversation (`agent-pause-risk-control`, 留档):
//! a copy of every Claude Code record of it, taken on its machine once its
//! turn stopped, under the world's `risk-archive`, by its login and its
//! event. Its sources are the sessions the conversation is known to have
//! had, each by where its mod said its record is or, where it said nothing,
//! by its name in the login's projects; each record is copied to the last
//! whole line it held as its copy began, exactly that much, a link named and
//! not followed. It is written aside and made whole by one rename made to
//! last, with a manifest that says whether it is whole and, where not, why:
//! a session whose record is confirmed gone is said so at once; a source
//! that cannot be read, and the event's own records not found in it yet,
//! are tried again for a while before the archive is made of what there is.
//! Until it is made, the conversation's originals are kept. It stays when
//! the conversation is deleted, and goes with the world.

use super::Seal;
use crate::Node;
use fastctx_types::ResidentId;
use fastctx_types::logins::LoginId;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the archive waits for the conversation's turn to end.
const SETTLES_WITHIN: Duration = Duration::from_secs(30);
/// The longest an archive that could not be made waits to be tried again.
const AGAIN_AT_MOST: Duration = Duration::from_secs(60);
/// How long sources that cannot be read, and the event's own records not
/// found in what was copied, are waited for before the archive is made of
/// what there is.
const WAITED_AT_MOST: Duration = Duration::from_secs(60 * 60);
/// How much of a file is read at once.
const BLOCK: usize = 1 << 20;
/// How many archives are made at once on a machine.
const AT_ONCE: usize = 2;

static MAKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(AT_ONCE);

/// What an archive holds, written last.
#[derive(Serialize, Deserialize)]
struct Manifest {
    event: String,
    resident: ResidentId,
    login: LoginId,
    sealed_at: jiff::Timestamp,
    made_at: jiff::Timestamp,
    /// Whether its turn had ended as it was copied.
    settled: bool,
    sessions: Vec<String>,
    files: Vec<Entry>,
    /// Whether every source was copied whole and holds the event's own
    /// records.
    whole: bool,
    /// Why it is not whole, each.
    #[serde(default)]
    short: Vec<String>,
    /// The event's own records, by their ids, and whether each was found in
    /// what was copied.
    #[serde(default)]
    trigger: Vec<Found>,
}

/// One file of an archive, by its path under the login's directory.
#[derive(Serialize, Deserialize)]
struct Entry {
    path: String,
    /// `record`, copied to its last whole line; `file`, copied whole; or
    /// `link`, named and not followed.
    kind: String,
    bytes: u64,
    lines: u64,
    sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<String>,
}

/// One of the event's own records, and whether the archive holds it.
#[derive(Serialize, Deserialize)]
struct Found {
    record: String,
    found: bool,
}

/// What a try at an archive came to.
enum Made {
    Done,
    /// Not yet, for the reason said: tried again.
    Waiting(String),
}

/// Where the archives of `login`'s conversations are.
pub(crate) fn of_login(world: &fastctx_types::layout::WorldDir, login: &LoginId) -> PathBuf {
    world.path().join("risk-archive").join(login.as_str())
}

/// The name of the archive of `seal`.
fn name(seal: &Seal) -> String {
    if seal.event.is_empty() { format!("sealed-{}", seal.resident) } else { seal.event.clone() }
}

/// Makes the archive of `seal` once its conversation's turn ended, or a
/// while passed, trying again until it is made, and made again should it
/// stop on a fault; then keeps that it was made, trying again until that is
/// kept: its originals may go only then.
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
    let began = Instant::now();
    let mut wait = Duration::from_secs(5);
    loop {
        let made = {
            let Ok(_turn) = MAKING.acquire().await else { return };
            let (working, kept, patient) = (node.clone(), seal.clone(), began.elapsed() < WAITED_AT_MOST);
            fastctx_platform::task::blocking(move || make(&working, &kept, settled, patient)).await
        };
        let why = match made {
            Ok(Made::Done) => break,
            Ok(Made::Waiting(why)) => why,
            Err(error) => error.to_string(),
        };
        node.log.line(format_args!("archiving sealed {}: {why}; tried again in {} s", seal.resident, wait.as_secs()));
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(AGAIN_AT_MOST);
    }
    let mut wait = Duration::from_secs(2);
    while let Err(failure) = node.risk.archived(node, &seal.resident).await {
        node.log.line(format_args!(
            "keeping that {}'s archive is made: {}; kept again in {} s",
            seal.resident,
            failure.message,
            wait.as_secs()
        ));
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(AGAIN_AT_MOST);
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

/// What the archive of a conversation is made from.
#[derive(Default)]
struct Sources {
    sessions: Vec<String>,
    /// Each file or directory to copy, with whether it is a session's own
    /// record.
    paths: Vec<(PathBuf, bool)>,
    /// The login's `projects`, which every source is under.
    projects: Option<PathBuf>,
    /// What is confirmed gone.
    gone: Vec<String>,
    /// What could not be read, and may be of it.
    unread: Vec<String>,
}

/// The sessions the conversation of `seal` is known to have had, and their
/// records.
fn sources(node: &Node, seal: &Seal) -> Sources {
    let mut sources = Sources::default();
    let Some((about, _)) = node.residents.about(&seal.resident) else {
        sources.gone.push("the conversation is no longer here".into());
        return sources;
    };
    let Some(home) = crate::usage::login_dir(node, &about) else {
        sources.unread.push("its login is not known here".into());
        return sources;
    };
    let projects = home.join("projects");
    sources.projects = Some(projects.clone());
    let exchanges = fastctx_hosts::claude::exchange::sessions(node.world.path());
    let (directories, problems) = crate::claude::exchange_directories(node, &seal.resident);
    sources.unread.extend(problems);
    let mut sessions: BTreeSet<String> = directories
        .iter()
        .filter_map(|directory| directory.file_name().and_then(|name| name.to_str()).map(str::to_string))
        .collect();
    if let Some(session) = &about.session
        && !sessions.contains(session)
    {
        // Known by Claude Code's short id alone, as a launch the node
        // stopped in leaves it: its whole id is the one that begins with it.
        let whole: Vec<&String> = sessions.iter().filter(|known| known.starts_with(session.as_str())).collect();
        match (session.len() == 8, whole.is_empty()) {
            (true, false) => {}
            (true, true) => sources.unread.push(format!("session {session} is known by its short id alone")),
            (false, _) => {
                sessions.insert(session.clone());
            }
        }
    }
    for session in sessions {
        let record = match record_of(&exchanges.join(&session), &projects, &session) {
            Ok(Some(record)) => record,
            Ok(None) => {
                sources.gone.push(format!("the record of session {session} is gone"));
                sources.sessions.push(session);
                continue;
            }
            Err(error) => {
                sources.unread.push(format!("the record of session {session}: {error}"));
                sources.sessions.push(session);
                continue;
            }
        };
        let beside = record.with_extension("");
        sources.paths.push((record, true));
        match fastctx_platform::disk::symlink_metadata(&beside) {
            Ok(metadata) if metadata.is_dir() => sources.paths.push((beside, false)),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => sources.unread.push(format!("{}: {error}", beside.display())),
        }
        sources.sessions.push(session);
    }
    sources
}

/// Where the record of `session` is: where its mod said, or under its name
/// in one project of `projects`; none where it is confirmed gone.
fn record_of(exchange: &Path, projects: &Path, session: &str) -> io::Result<Option<PathBuf>> {
    if session.is_empty() || !session.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') {
        return Ok(None);
    }
    if let Some(said) = fastctx_hosts::claude::exchange::transcript(exchange)? {
        if !said.starts_with(projects) {
            return Err(io::Error::other("its mod said its record is outside the login's projects"));
        }
        return Ok(fastctx_platform::disk::exists(&said)?.then_some(said));
    }
    let entries = match fastctx_platform::disk::read_dir(projects) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    for project in entries {
        let candidate = project?.path().join(format!("{session}.jsonl"));
        if fastctx_platform::disk::exists(&candidate)? {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// Writes the archive of `seal`, unless it was made whole before and still
/// holds what its manifest says. Sources that cannot be read, and the
/// event's own records not found, are waited for while `patient`.
fn make(node: &Node, seal: &Seal, settled: bool, patient: bool) -> io::Result<Made> {
    let root = of_login(&node.world, &seal.login);
    let name = name(seal);
    let done = root.join(&name);
    if fastctx_platform::disk::exists(done.join("manifest.json"))? {
        if holds(&done)? {
            return Ok(Made::Done);
        }
        // Made before and not holding what it says, as a loss of power
        // before its rename lasted may leave it: kept aside, made again.
        let aside = root.join(format!("{name}.unsure-{}", jiff::Timestamp::now().as_millisecond()));
        fastctx_platform::disk::rename(&done, &aside)?;
    }
    let sources = sources(node, seal);
    if patient && !sources.unread.is_empty() {
        return Ok(Made::Waiting(format!("not all of it could be read: {}", sources.unread.join("; "))));
    }
    let part = root.join(format!("{name}.part"));
    fastctx_platform::ensure_private_dir(&part)?;
    let mut copied = Copied::default();
    let mut short: Vec<String> = Vec::new();
    if seal.deleting {
        short.push("its originals were being deleted as it was sealed: it holds what was left of them".into());
    }
    short.extend(sources.gone.iter().cloned());
    short.extend(sources.unread.iter().map(|unread| format!("could not be read: {unread}")));
    if let Some(projects) = &sources.projects {
        for (path, record) in &sources.paths {
            copied.copy(path, projects, &part.join("projects"))?;
            if *record && copied.files.last().is_some_and(|entry| entry.kind == "link") {
                short.push(format!("the record {} is a link, not followed", path.display()));
            }
        }
    }
    let trigger = trigger(node, seal, &part, &copied.files)?;
    let missing = trigger.iter().filter(|found| !found.found).count();
    if !trigger.is_empty() && missing == trigger.len() {
        if patient {
            return Ok(Made::Waiting("the event's own records are not in its records yet".into()));
        }
        short.push("none of the event's own records were found in what was copied".into());
    }
    if let Some((about, _)) = node.residents.about(&seal.resident) {
        let bytes = serde_json::to_vec_pretty(&about).map_err(io::Error::other)?;
        fastctx_platform::publish(&part.join("about.json"), &bytes, fastctx_platform::Permissions::Private)?;
    }
    let manifest = Manifest {
        event: seal.event.clone(),
        resident: seal.resident.clone(),
        login: seal.login.clone(),
        sealed_at: seal.at,
        made_at: jiff::Timestamp::now(),
        settled,
        sessions: sources.sessions,
        whole: short.is_empty(),
        files: copied.files,
        short,
        trigger,
    };
    fastctx_platform::publish(
        &part.join("manifest.json"),
        &serde_json::to_vec_pretty(&manifest).map_err(io::Error::other)?,
        fastctx_platform::Permissions::Private,
    )?;
    // Every directory made lasts before the whole is renamed into place.
    for directory in copied.directories.iter().rev() {
        fastctx_platform::durable_file::sync_directory(directory)?;
    }
    fastctx_platform::durable_file::sync_directory(&part)?;
    fastctx_platform::durable_file::rename_durably(&part, &done)?;
    Ok(Made::Done)
}

/// The event's own records, and whether the archive at `part` holds each:
/// its record ids are looked for in the records copied, its own file first.
fn trigger(node: &Node, seal: &Seal, part: &Path, files: &[Entry]) -> io::Result<Vec<Found>> {
    let Some((file, records)) = super::observe::evidence_of(&node.world, &seal.event)? else {
        return Ok(Vec::new());
    };
    let mut paths: Vec<&Entry> = files.iter().filter(|entry| entry.kind == "record").collect();
    if let Some(file) = &file {
        paths.sort_by_key(|entry| !entry.path.ends_with(file.trim_start_matches("projects/")));
    }
    let mut found: Vec<Found> = records.into_iter().map(|record| Found { record, found: false }).collect();
    for entry in paths {
        if found.iter().all(|found| found.found) {
            break;
        }
        let bytes = fastctx_platform::disk::read(part.join("projects").join(&entry.path))?;
        let text = String::from_utf8_lossy(&bytes);
        for record in found.iter_mut().filter(|found| !found.found) {
            record.found = text.contains(&format!("\"{}\"", record.record));
        }
    }
    Ok(found)
}

/// Whether the archive at `done` holds what its manifest says: each file
/// copied is there, of its size and digest.
fn holds(done: &Path) -> io::Result<bool> {
    let manifest: Manifest = match fastctx_platform::disk::read(done.join("manifest.json")) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(manifest) => manifest,
            Err(_) => return Ok(false),
        },
        Err(error) => return Err(error),
    };
    for entry in manifest.files.iter().filter(|entry| entry.kind != "link") {
        let path = done.join("projects").join(&entry.path);
        let mut file = match fastctx_platform::disk::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        if file.metadata()?.len() != entry.bytes || digest_of(&mut file)?.0 != entry.sha256 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The digest and the lines of what `file` holds from its beginning.
fn digest_of(file: &mut std::fs::File) -> io::Result<(String, u64)> {
    file.seek(SeekFrom::Start(0))?;
    let (mut digest, mut lines, mut block) = (Sha256::new(), 0u64, vec![0u8; BLOCK]);
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        lines += block[..read].iter().filter(|&&byte| byte == b'\n').count() as u64;
        digest.update(&block[..read]);
    }
    Ok((format!("{:x}", digest.finalize()), lines))
}

/// What an archive copied so far, and the directories it made.
#[derive(Default)]
struct Copied {
    files: Vec<Entry>,
    directories: Vec<PathBuf>,
}

impl Copied {
    /// Copies `path`, under `from`, to the same place under `to`: a directory
    /// whole, a record exactly to the last whole line it held as its copy
    /// began, any other file whole, a link named. A file copied whole before
    /// to the same length is kept as it is.
    fn copy(&mut self, path: &Path, from: &Path, to: &Path) -> io::Result<()> {
        let metadata = fastctx_platform::disk::symlink_metadata(path)?;
        let rel = path.strip_prefix(from).map_err(io::Error::other)?;
        let shown = rel.to_string_lossy().replace('\\', "/");
        if metadata.file_type().is_symlink() {
            let target = fastctx_platform::disk::read_link(path).ok().map(|target| target.display().to_string());
            self.files.push(Entry { path: shown, kind: "link".into(), bytes: 0, lines: 0, sha256: String::new(), target });
            return Ok(());
        }
        if metadata.is_dir() {
            let made = to.join(rel);
            fastctx_platform::ensure_private_dir(&made)?;
            self.directories.push(made);
            for entry in fastctx_platform::disk::read_dir(path)? {
                self.copy(&entry?.path(), from, to)?;
            }
            return Ok(());
        }
        if !metadata.is_file() {
            return Ok(());
        }
        let target = to.join(rel);
        if let Some(parent) = target.parent() {
            fastctx_platform::ensure_private_dir(parent)?;
            if !self.directories.iter().any(|made| made == parent) {
                self.directories.push(parent.to_path_buf());
            }
        }
        let record = path.extension().is_some_and(|extension| extension == "jsonl");
        let mut source = fastctx_platform::disk::open(path)?;
        let length = source.metadata()?.len();
        let cut = if record { last_line_end(&mut source, length)? } else { length };
        let kind = if record { "record" } else { "file" }.to_string();
        // Copied whole before, by a try that stopped later.
        if let Ok(mut kept) = fastctx_platform::disk::open(&target)
            && kept.metadata()?.len() == cut
        {
            let (sha256, lines) = digest_of(&mut kept)?;
            self.files.push(Entry { path: shown, kind, bytes: cut, lines, sha256, target: None });
            return Ok(());
        }
        source.seek(SeekFrom::Start(0))?;
        let mut written = fastctx_platform::disk::create(&target)?;
        let (mut left, mut lines, mut digest, mut block) = (cut, 0u64, Sha256::new(), vec![0u8; BLOCK]);
        while left > 0 {
            let want = left.min(BLOCK as u64) as usize;
            let read = source.read(&mut block[..want])?;
            if read == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("{} is shorter than it was as its copy began", path.display()),
                ));
            }
            let chunk = &block[..read];
            lines += chunk.iter().filter(|&&byte| byte == b'\n').count() as u64;
            digest.update(chunk);
            written.write_all(chunk)?;
            left -= read as u64;
        }
        written.sync_all()?;
        self.files.push(Entry {
            path: shown,
            kind,
            bytes: cut,
            lines,
            sha256: format!("{:x}", digest.finalize()),
            target: None,
        });
        Ok(())
    }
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
