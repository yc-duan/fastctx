//! Finding Antigravity's program on this machine and whether it is recent
//! enough to drive: on the user's `PATH`, then where its installer puts it.
//! A drill names a stand-in instead: a JSON array of the program and the
//! arguments that come before Antigravity's own, in `FASTCTX_LAB_AGY` or,
//! for a development build, in the World's `lab-agy.json`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use fastctx_hosts::acp::antigravity::{PROGRAMS, recent_enough};
use fastctx_platform::sync::Mutex;
use fastctx_types::ipc::Failure;

/// A program that runs Antigravity, and what goes before its arguments.
#[derive(Clone, Debug)]
pub(crate) struct Program {
    pub path: PathBuf,
    pub before: Vec<String>,
    pub version: String,
}

/// The versions read of programs, by path and when they last changed: a
/// version is read once per build of the program.
static READ: Mutex<Vec<(PathBuf, Option<std::time::SystemTime>, String)>> = Mutex::new(Vec::new());

/// The first program that runs Antigravity here recent enough to drive, on
/// the user's `PATH` and then where its installer puts it, the rest not
/// run; an error says why none can be driven, the versions found where
/// they are too old.
pub(crate) fn find(root: &Path, environment: &[(OsString, OsString)], home: &Path) -> Result<Program, Failure> {
    let lab = std::env::var_os("FASTCTX_LAB_AGY").map(|lab| lab.to_string_lossy().into_owned()).or_else(|| {
        (!fastctx_platform::home::RELEASED)
            .then(|| fastctx_platform::disk::read_to_string(root.join("lab-agy.json")).ok())
            .flatten()
    });
    if let Some(lab) = lab {
        let words: Vec<String> = serde_json::from_str(&lab).map_err(|error| {
            Failure::new(format!("the stand-in for Antigravity is not a JSON array of words: {error}"))
        })?;
        let (program, before) = words.split_first().ok_or_else(|| Failure::new("FASTCTX_LAB_AGY names no program"))?;
        let path = PathBuf::from(program);
        let version = version(&path, before, environment, home)?;
        return Ok(Program { path, before: before.to_vec(), version });
    }
    let mut too_old: Vec<String> = Vec::new();
    for path in candidates(environment, home) {
        match version(&path, &[], environment, home) {
            // An editor's launcher of the same name prints its commit and
            // architecture on lines of their own: it is not Antigravity's CLI.
            Ok(version) if version.lines().count() > 1 => {}
            Ok(version) if recent_enough(&version) => return Ok(Program { path, before: Vec::new(), version }),
            Ok(version) => too_old.push(format!("{} is {version}", path.display())),
            Err(_) => {}
        }
    }
    let (major, minor, patch) = fastctx_hosts::acp::antigravity::OLDEST;
    Err(Failure::not_run(match too_old.is_empty() {
        true => "Antigravity's program (agy) is not on this machine".to_string(),
        false => format!(
            "Antigravity's program is too old to drive: {}; {major}.{minor}.{patch} or later is needed (`agy update`)",
            too_old.join(", ")
        ),
    }))
}

/// The program that would run Antigravity here, found without running it,
/// with its version where it was read: what a login's row says of it.
pub(crate) fn locate(
    root: &Path,
    environment: &[(OsString, OsString)],
    home: &Path,
) -> Option<(PathBuf, Option<String>)> {
    let lab = std::env::var_os("FASTCTX_LAB_AGY").map(|lab| lab.to_string_lossy().into_owned()).or_else(|| {
        (!fastctx_platform::home::RELEASED)
            .then(|| fastctx_platform::disk::read_to_string(root.join("lab-agy.json")).ok())
            .flatten()
    });
    let read =
        |path: &Path| READ.lock().iter().find(|(known, _, _)| known == path).map(|(_, _, version)| version.clone());
    let path = match lab {
        Some(lab) => PathBuf::from(serde_json::from_str::<Vec<String>>(&lab).ok()?.first()?),
        // The one a conversation would start, as far as versions were read:
        // one whose version is several lines is not Antigravity's (`find`).
        None => {
            let found: Vec<PathBuf> = candidates(environment, home)
                .into_iter()
                .filter(|path| read(path).is_none_or(|version| version.lines().count() <= 1))
                .collect();
            let recent = found.iter().find(|path| read(path).is_some_and(|version| recent_enough(&version))).cloned();
            recent.or_else(|| found.into_iter().next())?
        }
    };
    let version = read(&path);
    Some((path, version))
}

/// Where Antigravity's program may be: each directory of the `PATH`, then
/// where its installer puts it.
fn candidates(environment: &[(OsString, OsString)], home: &Path) -> Vec<PathBuf> {
    let path = environment.iter().find(|(name, _)| name.eq_ignore_ascii_case("PATH")).map(|(_, value)| value.clone());
    let mut dirs: Vec<PathBuf> = path.map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
    if cfg!(windows) {
        let local = environment
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("LOCALAPPDATA"))
            .map(|(_, value)| PathBuf::from(value))
            .unwrap_or_else(|| home.join("AppData").join("Local"));
        dirs.push(local.join("agy").join("bin"));
    } else {
        dirs.extend([home.join(".local/bin"), PathBuf::from("/usr/local/bin"), PathBuf::from("/opt/homebrew/bin")]);
    }
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    let mut found: Vec<PathBuf> = Vec::new();
    for path in dirs.iter().flat_map(|dir| PROGRAMS.iter().map(move |name| dir.join(format!("{name}{suffix}")))) {
        if fastctx_platform::disk::metadata(&path).is_ok_and(|meta| meta.is_file())
            && !found.iter().any(|known| crate::homes::same_dir(known, &path))
        {
            found.push(path);
        }
    }
    found
}

/// The version `path` says it is, read once per build of it.
fn version(
    path: &Path,
    before: &[String],
    environment: &[(OsString, OsString)],
    home: &Path,
) -> Result<String, Failure> {
    let changed = fastctx_platform::disk::metadata(path).ok().and_then(|found| found.modified().ok());
    if let Some((_, _, version)) = READ.lock().iter().find(|(known, at, _)| known == path && *at == changed) {
        return Ok(version.clone());
    }
    let mut args: Vec<&str> = before.iter().map(String::as_str).collect();
    args.push("--version");
    let answer = fastctx_hosts::agents::output(path, &args, home, environment).map_err(Failure::new)?;
    if !answer.status.success() {
        return Err(Failure::new(format!("{} --version exited {}", path.display(), answer.status)));
    }
    let version = String::from_utf8_lossy(&answer.stdout).trim().to_string();
    let mut read = READ.lock();
    read.retain(|(known, _, _)| known != path);
    read.push((path.to_path_buf(), changed, version.clone()));
    Ok(version)
}
