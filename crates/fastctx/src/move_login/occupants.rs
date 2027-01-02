//! Who uses a login's directory now, as Linux tells it in `/proc`: a
//! process holding a file in it open or mapped, working or rooted in it, run
//! from it, or started with it as its agent's directory; for a login an
//! agent finds by default, any of that agent's processes of the login's user
//! started without naming another. A process of the login's user whose state
//! cannot be read counts as one, and so does every process where the
//! processes cannot be listed. Nothing here proves no process will use the
//! directory a moment later: the move looks again before the original is set
//! aside, and checks the original against what was copied before it is
//! deleted.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A process using the directory.
pub struct Occupant {
    pub pid: u32,
    /// When it started, in clock ticks since the machine booted: with its
    /// id, which process it is; an id taken again since is another's.
    started: u64,
    command: Vec<String>,
    why: String,
    /// The agent itself, or a process the agent started — what
    /// `--stop-agents` stops — and not what this command runs in.
    pub agent: bool,
    /// Shown to use the directory, not taken to for being unreadable.
    pub proven: bool,
}

impl Occupant {
    pub fn said(&self) -> String {
        let command = if self.command.is_empty() { "?".to_string() } else { self.command.join(" ") };
        format!("{} ({command}): {}", self.pid, self.why)
    }
}

struct Process {
    parent: u32,
    started: u64,
    owner: u32,
    command: Vec<String>,
    exe: Option<PathBuf>,
}

/// The parent and the start time of the process `pid`.
pub fn stat(pid: u32) -> Option<(u32, u64)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name is in parentheses and may hold anything; the fields follow it:
    // the state, the parent, ... the start time 19 fields on.
    let (_, rest) = stat.rsplit_once(')')?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    Some((fields.get(1)?.parse().ok()?, fields.get(19)?.parse().ok()?))
}

/// The command line of the process `pid`, word by word.
pub fn command(pid: u32) -> Vec<String> {
    fs::read(format!("/proc/{pid}/cmdline"))
        .map(|bytes| {
            bytes
                .split(|byte| *byte == 0)
                .filter(|part| !part.is_empty())
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The program the process `pid` runs, as it was named when it started.
pub fn program(pid: u32) -> Option<PathBuf> {
    let exe = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let text = exe.to_string_lossy();
    Some(PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text)))
}

fn processes() -> io::Result<HashMap<u32, Process>> {
    let mut found = HashMap::new();
    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else { continue };
        let Some((parent, started)) = stat(pid) else { continue };
        let owner = fs::metadata(entry.path()).map(|metadata| metadata.uid()).unwrap_or(u32::MAX);
        found.insert(pid, Process { parent, started, owner, command: command(pid), exe: program(pid) });
    }
    Ok(found)
}

/// Whether the process is `agent` itself: its program is the agent's — by
/// its name, or where the agent installs its versions — or an interpreter
/// running the agent's package. A program merely named like it is not.
fn runs(process: &Process, agent: &str) -> bool {
    let name =
        |path: &str| Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let named = |name: &str| {
        name == agent || (agent == "codex" && (name.starts_with("codex-x86_64-") || name.starts_with("codex-aarch64-")))
    };
    let first = process.command.first().map(|first| name(first)).unwrap_or_default();
    let exe = process.exe.as_ref().map(|exe| exe.to_string_lossy().into_owned()).unwrap_or_default();
    let package = match agent {
        "claude" => "@anthropic-ai/claude-code/",
        _ => "@openai/codex/",
    };
    named(&first)
        || named(&name(&exe))
        || (agent == "claude" && exe.contains("/claude/versions/"))
        || ((first == "node" || name(&exe) == "node")
            && process.command.get(1).is_some_and(|script| script.contains(package)))
}

/// The process `pid` and those it was started by, up to the first.
fn lineage(all: &HashMap<u32, Process>, pid: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let mut at = pid;
    while at > 1 && found.len() < 128 && !found.contains(&at) {
        found.push(at);
        match all.get(&at) {
            Some(process) => at = process.parent,
            None => break,
        }
    }
    found
}

/// Each process using `directory`, said with why; `user` is the login's.
pub fn of(directory: &Path, agent: &str, default: bool, user: u32) -> Vec<Occupant> {
    inspect(directory, agent, default, user, false)
}

/// During a single-login transfer the other workbench can still have idle
/// workers. They inherit both configuration variables from the service.
/// Only discount the unrelated environment hint, never open files, memory
/// mappings, a working directory, a shell, or a process we cannot inspect.
pub(crate) fn for_transfer(directory: &Path, agent: &str, default: bool, user: u32) -> Vec<Occupant> {
    inspect(directory, agent, default, user, true)
}

fn sibling(all: &HashMap<u32, Process>, pid: u32, process: &Process, agent: &str) -> bool {
    let other = if agent == "codex" { "claude" } else { "codex" };
    let Some(exe) = process.exe.as_deref() else { return false };
    let ours = std::env::current_exe()
        .ok()
        .and_then(|p| fs::metadata(p).ok())
        .zip(fs::metadata(exe).ok())
        .is_some_and(|(a, b)| a.dev() == b.dev() && a.ino() == b.ino());
    if !ours && !runs(process, other) {
        return false;
    }
    let mut parent = false;
    for member in lineage(all, pid).iter().filter_map(|at| all.get(at)) {
        if runs(member, agent) {
            return false;
        }
        parent |= runs(member, other);
    }
    parent
}

fn inspect(directory: &Path, agent: &str, default: bool, user: u32, transfer: bool) -> Vec<Occupant> {
    let me = std::process::id();
    let all = match processes() {
        Ok(all) => all,
        Err(error) => {
            return vec![Occupant {
                pid: 0,
                started: 0,
                command: Vec::new(),
                why: format!("the processes cannot be listed ({error}), so none can be known not to use it"),
                agent: false,
                proven: false,
            }];
        }
    };
    let mine: BTreeSet<u32> = lineage(&all, me).into_iter().collect();
    let mut found = Vec::new();
    for (pid, process) in &all {
        if *pid == me {
            continue;
        }
        let at = PathBuf::from(format!("/proc/{pid}"));
        let inherited = || transfer && process.owner == user && sibling(&all, *pid, process, agent);
        let (why, proven) = match uses(&at, directory, agent, default && process.owner == user, process, inherited) {
            Ok(Some(why)) => (why, true),
            Ok(None) => continue,
            Err(why) if process.owner == user => (format!("cannot be looked at: {why}"), false),
            Err(_) => continue,
        };
        let inside = mine.contains(pid);
        let agent =
            !inside && lineage(&all, *pid).iter().any(|one| all.get(one).is_some_and(|process| runs(process, agent)));
        let why = if inside { format!("{why}; this command runs inside it") } else { why };
        found.push(Occupant {
            pid: *pid,
            started: process.started,
            command: process.command.clone(),
            why,
            agent,
            proven,
        });
    }
    found.sort_by_key(|occupant| occupant.pid);
    found
}

fn within(path: &Path, directory: &Path) -> bool {
    let text = path.to_string_lossy();
    Path::new(text.strip_suffix(" (deleted)").unwrap_or(&text)).starts_with(directory)
}

/// Where the process's own files are told: its directory under `/proc`, or,
/// where its first thread ended and others run on, one of theirs.
fn readable(at: &Path, part: &str) -> io::Result<PathBuf> {
    let own = at.join(part);
    match fs::symlink_metadata(&own) {
        Ok(_) if fs::read_dir(&own).is_ok() || part != "fd" => return Ok(own),
        _ => {}
    }
    for task in fs::read_dir(at.join("task"))?.flatten() {
        let theirs = task.path().join(part);
        if (part == "fd" && fs::read_dir(&theirs).is_ok()) || (part != "fd" && fs::metadata(&theirs).is_ok()) {
            return Ok(theirs);
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, format!("{} of no thread can be read", part)))
}

fn uses(
    at: &Path,
    directory: &Path,
    agent: &str,
    default: bool,
    process: &Process,
    sibling: impl Fn() -> bool,
) -> Result<Option<String>, String> {
    // Gone since it was listed: it uses nothing.
    if !at.exists() {
        return Ok(None);
    }
    for link in ["cwd", "root", "exe"] {
        match fs::read_link(at.join(link)) {
            Ok(path) if within(&path, directory) => return Ok(Some(format!("its {link} is {}", path.display()))),
            Ok(_) => {}
            // A kernel thread, or a first thread that ended: what else of it
            // is told below.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    let files = readable(at, "fd").and_then(fs::read_dir);
    match files {
        Ok(files) => {
            for file in files.flatten() {
                if let Ok(path) = fs::read_link(file.path())
                    && within(&path, directory)
                {
                    return Ok(Some(format!("it holds {} open", path.display())));
                }
            }
        }
        Err(_) if !at.exists() => return Ok(None),
        Err(error) => return Err(format!("its open files: {error}")),
    }
    let maps = match readable(at, "maps").and_then(fs::read_to_string) {
        Ok(maps) => maps,
        Err(_) if !at.exists() => return Ok(None),
        Err(error) => return Err(format!("what it maps: {error}")),
    };
    for line in maps.lines() {
        // The address, permissions, offset, device and inode, then the path
        // to the end of the line, spaces and all.
        let mut rest = line;
        for _ in 0..5 {
            rest = rest.trim_start().split_once(char::is_whitespace).map_or("", |(_, rest)| rest);
        }
        let path = rest.trim_start();
        if path.starts_with('/') && within(Path::new(path), directory) {
            return Ok(Some(format!("it maps {path}")));
        }
    }
    let environment = match readable(at, "environ").and_then(fs::read) {
        Ok(environment) => environment,
        Err(_) if !at.exists() => return Ok(None),
        Err(error) => return Err(format!("its environment: {error}")),
    };
    let mut named = false;
    for variable in environment.split(|byte| *byte == 0) {
        let text = String::from_utf8_lossy(variable);
        let Some((name, value)) = text.split_once('=') else { continue };
        if (name != "CLAUDE_CONFIG_DIR" && name != "CODEX_HOME") || value.is_empty() {
            continue;
        }
        if (name == "CLAUDE_CONFIG_DIR") == (agent == "claude") {
            named = true;
        }
        let resolved = fs::canonicalize(value).unwrap_or_else(|_| PathBuf::from(value));
        if within(&resolved, directory) || within(Path::new(value), directory) {
            if (name == "CLAUDE_CONFIG_DIR") == (agent == "claude") && sibling() {
                continue;
            }
            return Ok(Some(format!("it was started with {name}={value}")));
        }
    }
    // The login its agent opens by default: any of the agent's processes
    // started without naming another.
    if default && !named && runs(process, agent) {
        return Ok(Some(format!("it is {agent}, started without naming another directory than its default one")));
    }
    Ok(None)
}

/// Stops `occupant`: asked to end, then made to after ten seconds, through
/// a handle on the process itself, so that an id another process took
/// meanwhile is never signalled. Where the system gives no such handle,
/// nothing is signalled.
pub fn stop(occupant: &Occupant) -> io::Result<()> {
    if occupant.pid == 0 {
        return Err(io::Error::other("no process to stop"));
    }
    // SAFETY: pidfd_open takes an id and flags, and returns a descriptor.
    let opened = unsafe { libc::syscall(libc::SYS_pidfd_open, occupant.pid as libc::pid_t, 0) };
    if opened < 0 {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(libc::ESRCH) { Ok(()) } else { Err(error) };
    }
    // SAFETY: the descriptor was just opened, and is owned here alone.
    let handle = unsafe { OwnedFd::from_raw_fd(opened as i32) };
    // The handle is on the process found, not one that took its id since.
    if stat(occupant.pid).map(|(_, started)| started) != Some(occupant.started) {
        return Ok(());
    }
    for (signal, within) in [(libc::SIGTERM, Duration::from_secs(10)), (libc::SIGKILL, Duration::from_secs(5))] {
        // SAFETY: the descriptor is open; no signal information is given.
        let sent = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                handle.as_raw_fd(),
                signal,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        };
        if sent < 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(libc::ESRCH) { Ok(()) } else { Err(error) };
        }
        if ended(&handle, within) {
            return Ok(());
        }
    }
    Err(io::Error::other("it did not end"))
}

/// Whether the process `handle` is on ends within `within`.
fn ended(handle: &OwnedFd, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    loop {
        let mut poll = libc::pollfd { fd: handle.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let left = deadline.saturating_duration_since(Instant::now()).as_millis().min(i32::MAX as u128) as i32;
        // SAFETY: one pollfd, on an open descriptor.
        let ready = unsafe { libc::poll(&mut poll, 1, left) };
        if ready > 0 {
            return true;
        }
        if ready == 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return false;
        }
    }
}
