//! Windows AF_UNIX counts UTF-8 bytes after Codex resolves the directory.
//! Keep the login and working directory intact when only the listener needs a shorter path.
use std::io;
use std::path::{Path, PathBuf};

const SUN_PATH: usize = 108;
const ENDPOINT: &str = "s";

mod reservation;

pub(super) struct Temporary(reservation::Reservation);

fn fits(path: &Path) -> bool {
    path.to_str().is_some_and(|s| s.len() < SUN_PATH)
}

pub(super) fn choose(cwd: &Path, regular: PathBuf) -> io::Result<(PathBuf, Option<Temporary>)> {
    let parent = std::fs::canonicalize(cwd)?;
    let canonical = parent.join("app-server.sock");
    if fits(&canonical) {
        return Ok((if fits(&regular) { regular } else { canonical }, None));
    }

    // Corporate profiles can have a deeply nested temporary directory
    // while the installation root itself still fits. Never shorten the
    // spelling of a login or change where its files are looked up.
    let mut failure = None;
    // Windows returns only one temporary location. Other configured
    // locations and the user's profile may still have room for a socket.
    let roots = fastctx_platform::temp_dir()
        .into_iter()
        .chain(fastctx_platform::fastctx_root())
        .chain(["TEMP", "TMP", "TMPDIR"].into_iter().filter_map(std::env::var_os).map(PathBuf::from))
        .chain(fastctx_platform::user_home());
    let mut seen = std::collections::BTreeSet::new();
    let roots = roots
        .filter(|root| root.is_absolute())
        .filter_map(|root| std::fs::canonicalize(root).ok())
        .filter(|root| fits(&root.join("fx-xxxxxxxx").join(ENDPOINT)) && seen.insert(root.clone()))
        .collect::<Vec<_>>();
    let tickets = reservation::prepare(&parent, &roots)?;
    for root in roots {
        match reservation::Reservation::new(&tickets, &root).map(Temporary) {
            Ok(directory) => return Ok((directory.0.address(), Some(directory))),
            Err(error) => failure = Some(error),
        }
    }
    Err(failure.unwrap_or_else(|| io::Error::new(
        io::ErrorKind::InvalidInput,
        "Codex needs a shorter local socket path on Windows. Use a shorter Fastctx data directory or a shorter TMP directory.",
    )))
}
