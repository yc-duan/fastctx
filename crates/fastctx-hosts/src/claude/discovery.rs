//! The installed Claude Code's model registry. The session plugin supplies
//! account-specific choices separately, including the aliases for this login.

mod protocol;
mod settings;

use fastctx_platform::Child;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

pub use settings::Settings;

pub(super) const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub version: String,
    pub models: Vec<Model>,
    /// An explicit picker or policy must not be expanded into older IDs.
    pub(super) listed_only: bool,
    pub(super) allowed_efforts: &'static [&'static str],
}

/// Only structured fields used by model selection leave the probe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub alias: String,
    pub id: String,
    pub efforts: Option<Vec<String>>,
    pub default_effort: Option<String>,
    pub window: Option<u64>,
    pub maximum: Option<u64>,
}

const WITHIN: Duration = Duration::from_secs(4);

/// The Windows npm shim delegates to the native binary in the same prefix.
/// An unrecognized shim is left alone, never interpreted as a shell command.
pub fn executable(program: PathBuf) -> PathBuf {
    if cfg!(windows)
        && program.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cmd"))
        && let Some(parent) = program.parent()
    {
        let binary = parent.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe");
        if fastctx_platform::disk::is_file(&binary) {
            return binary;
        }
    }
    program
}

/// Run one temporary SDK control session, without a prompt, user plugins,
/// tools or access to the login's files. Even a bare CLI can write its
/// startup state, so the configuration directory must be disposable.
pub fn read(program: &Path, env: &[(OsString, OsString)], settings: &Settings) -> io::Result<Catalog> {
    let scratch = tempfile::Builder::new().prefix("fastctx-claude-models-").tempdir()?;
    let home = scratch.path();
    let environment = settings.environment(home, env)?;
    let args = [
        "-p",
        "--bare",
        "--safe-mode",
        "--strict-mcp-config",
        "--setting-sources",
        "user",
        "--tools",
        "",
        "--no-session-persistence",
        "--verbose",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
    ];
    let mut child = Child::spawn(program, &args.map(OsStr::new), home, &environment)?;
    let input = child.stdin.take().expect("piped");
    let output = child.stdout.take().expect("piped");
    let errors = child.stderr.take().expect("piped");
    // Keep the caller in charge of the process group even if a pipe stalls.
    // Diagnostics might name a local account and must never enter the log.
    std::thread::Builder::new().name("Claude model diagnostics".into()).spawn(move || {
        let _ = io::copy(&mut errors.take(256 * 1024), &mut io::sink());
    })?;
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("Claude model query".into()).spawn(move || {
        let _ = tx.send(protocol::read(input, output));
    })?;
    let _waiting = fastctx_platform::doing::waiting_outside("Claude Code model discovery", WITHIN);
    let answer = rx.recv_timeout(WITHIN);
    let _ = child.kill();
    let _ = child.wait();
    match answer {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(io::ErrorKind::TimedOut.into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
    }
}
