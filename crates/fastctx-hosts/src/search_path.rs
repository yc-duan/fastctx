//! Resolve host tools consistently in services and in the foreground.
//! launchd does not import a terminal's PATH. Keep explicit entries first
//! and never run a user's shell startup scripts during background discovery.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub fn runnable(path: &Path) -> bool {
    #[cfg(unix)]
    return fastctx_platform::unix_executable::is_executable(path);
    #[cfg(windows)]
    return path.is_file();
}

fn directories(path: Option<&OsString>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut append = |dir: PathBuf| {
        if dir.is_absolute() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };
    if let Some(path) = path {
        std::env::split_paths(path).for_each(&mut append);
    }
    if let Ok(home) = fastctx_platform::user_home() {
        append(home.join(".local/bin"));
    }
    #[cfg(target_os = "macos")]
    append(PathBuf::from("/opt/homebrew/bin"));
    #[cfg(unix)]
    append(PathBuf::from("/usr/local/bin"));
    dirs
}

pub(crate) fn find(path: Option<&OsString>, names: &[&str]) -> Option<PathBuf> {
    directories(path).into_iter().find_map(|dir| names.iter().map(|name| dir.join(name)).find(|p| runnable(p)))
}

/// A launcher may itself use /usr/bin/env to find its interpreter.
/// Adjust only the host child's environment, not the service's or run's.
pub fn extend(env: &mut Vec<(OsString, OsString)>) {
    if cfg!(windows) {
        return;
    }
    let entry = env.iter_mut().find(|(k, _)| k == "PATH");
    let dirs = directories(entry.as_ref().map(|(_, p)| p));
    let Ok(path) = std::env::join_paths(dirs) else { return };
    if let Some((_, current)) = entry {
        *current = path;
    } else {
        env.push(("PATH".into(), path));
    }
}
