//! A node can exit without running destructors. Keep a private ticket
//! beside this login so its next launch can collect a stranded listener.
//! Never enumerate a shared temporary directory or adopt an existing name.

use fastctx_platform::owned_directory::{is_link, is_unix_socket};
use std::fs::{self, File};
use std::io;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

const PREFIX: &str = "fx-";
const RANDOM: usize = 32;
const SHORT: usize = PREFIX.len() + 8;

pub(super) struct Reservation {
    // Close the exclusive handle before TempPath tries to unlink the ticket.
    _guard: File,
    ticket: tempfile::TempPath,
    path: PathBuf,
}

impl Reservation {
    pub(super) fn new(tickets: &Path, root: &Path) -> io::Result<Self> {
        let (guard, ticket) = tempfile::Builder::new()
            .prefix(PREFIX)
            .rand_bytes(RANDOM)
            .make_in(tickets, |path| File::options().create_new(true).write(true).share_mode(0).open(path))?
            .into_parts();
        let name = ticket
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| valid(name))
            .ok_or_else(|| io::Error::other("invalid listener ticket"))?;
        let path = root.join(&name[..SHORT]);
        fastctx_platform::private::create_user_only_dir(&path)?;
        if let Err(error) = File::create_new(path.join(name)) {
            let _ = fs::remove_dir(&path);
            return Err(error);
        }
        Ok(Self { _guard: guard, ticket, path })
    }

    pub(super) fn address(&self) -> PathBuf {
        self.path.join(super::ENDPOINT)
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Some(name) = self.ticket.file_name() {
            collect(&self.path, name);
        }
    }
}

fn valid(name: &str) -> bool {
    name.strip_prefix(PREFIX).is_some_and(|id| id.len() == RANDOM && id.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn plain(path: &Path, directory: bool) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| !is_link(&m) && if directory { m.is_dir() } else { m.is_file() && m.len() == 0 })
}

fn collect(path: &Path, name: &std::ffi::OsStr) -> bool {
    let marker = path.join(name);
    if !plain(path, true) || !plain(&marker, false) {
        return false;
    }
    let socket = path.join(super::ENDPOINT);
    if is_unix_socket(&socket) {
        let _ = fs::remove_file(socket);
    }
    let removed = fs::remove_file(marker).is_ok();
    if removed {
        let _ = fs::remove_dir(path);
    }
    removed
}

pub(super) fn prepare(cwd: &Path, roots: &[PathBuf]) -> io::Result<PathBuf> {
    let tickets = cwd.join("short-listeners");
    fs::create_dir_all(&tickets)?;
    if !plain(&tickets, true) {
        return Err(io::Error::other("expected a private listener directory"));
    }
    for entry in fs::read_dir(&tickets)?.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().filter(|name| valid(name)) else { continue };
        let ticket = entry.path();
        if !plain(&ticket, false) {
            continue;
        }
        // Another live instance keeps its ticket open without sharing.
        let Ok(guard) = File::options().read(true).share_mode(0).open(&ticket) else { continue };
        let owned = roots.iter().any(|root| collect(&root.join(&id[..SHORT]), &name));
        drop(guard);
        if owned {
            let _ = fs::remove_file(ticket);
        }
    }
    Ok(tickets)
}
