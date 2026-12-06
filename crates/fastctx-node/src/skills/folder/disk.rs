//! A skill's folder on disk: what is in it, file by file, found without
//! reading a file whose length, time and number are as last noted; and one
//! file written whole, noted by the new file itself before it moved into
//! place. Links are neither followed nor written through; caches, version
//! control and editors' temporary files are neither taken in nor written.

use super::state::Noted;
use sha2::Digest as _;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read as _};
use std::path::Path;

/// Whether `name` is left alone in a skill's folder: a cache, a version
/// control's or an environment's folder, an editor's temporary or swap
/// file, or a file this computer is writing.
pub(super) fn ignored(name: &str, folder: bool) -> bool {
    (folder && matches!(name, "__pycache__" | "node_modules" | ".git" | ".venv" | "venv"))
        || matches!(name, ".DS_Store" | "Thumbs.db" | "desktop.ini")
        || name.ends_with(".pyc")
        || name.ends_with(".swp")
        || name.ends_with(".swo")
        || name.ends_with('~')
        || name.starts_with(".#")
        || (name.len() > 1 && name.starts_with('#') && name.ends_with('#'))
        || (name.starts_with(".fastctx-") && name.ends_with(".tmp"))
}

fn modified(metadata: &std::fs::Metadata) -> Option<i128> {
    let since = metadata.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i128::try_from(since.as_nanos()).ok()
}

fn number(path: &Path) -> String {
    let Ok(file) = fastctx_platform::file_read::open(path) else { return String::new() };
    let Ok(metadata) = file.metadata() else { return String::new() };
    fastctx_platform::file_read::snapshot(&file, &metadata)
        .ok()
        .and_then(|snapshot| serde_json::to_string(&snapshot.identity()).ok())
        .unwrap_or_default()
}

#[cfg(unix)]
fn runs(metadata: &std::fs::Metadata, _known: Option<&Noted>) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    metadata.permissions().mode() & 0o111 != 0
}

/// A file's mode on a computer that keeps none: what it was before.
#[cfg(not(unix))]
fn runs(_metadata: &std::fs::Metadata, known: Option<&Noted>) -> bool {
    known.is_some_and(|known| known.executable)
}

/// The digest of the file at `path` and how it stood across the reading;
/// none where it changed meanwhile.
fn digested(path: &Path, known: Option<&Noted>) -> io::Result<Option<Noted>> {
    let before = fastctx_platform::disk::symlink_metadata(path)?;
    let number_before = number(path);
    let mut file = fastctx_platform::file_read::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    let after = fastctx_platform::disk::symlink_metadata(path)?;
    if size != before.len() || after.len() != before.len() || modified(&after) != modified(&before) {
        return Ok(None);
    }
    if number(path) != number_before {
        return Ok(None);
    }
    let digest: String = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(Some(Noted {
        digest: Some(digest),
        size,
        executable: runs(&before, known),
        modified: modified(&before),
        file: number_before,
    }))
}

/// What a look at a folder found.
pub(super) struct Scan {
    /// Each file and empty folder by its path, as it stands.
    pub found: BTreeMap<String, Noted>,
    /// Those being written: looked at again later.
    pub moving: Vec<String>,
    /// Links and other names that are no file nor folder, left alone.
    pub skipped: Vec<String>,
}

/// Everything in `folder` but what is left alone, by its path in the folder:
/// a file whose length, time and number are as `known` noted it is not read.
pub(super) fn scan(folder: &Path, known: &BTreeMap<String, Noted>) -> io::Result<Scan> {
    let mut scan = Scan { found: BTreeMap::new(), moving: Vec::new(), skipped: Vec::new() };
    let mut stack = vec![(folder.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let mut empty = true;
        for entry in fastctx_platform::disk::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            let relative = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let metadata = fastctx_platform::disk::symlink_metadata(&path)?;
            if fastctx_platform::owned_directory::is_link(&metadata) || metadata.file_type().is_symlink() {
                scan.skipped.push(relative);
                continue;
            }
            if metadata.is_dir() {
                if ignored(&name, true) {
                    continue;
                }
                empty = false;
                stack.push((path, relative));
                continue;
            }
            if !metadata.is_file() {
                scan.skipped.push(relative);
                continue;
            }
            if ignored(&name, false) {
                continue;
            }
            empty = false;
            let before = known.get(&relative);
            let same = before.is_some_and(|before| {
                before.digest.is_some()
                    && before.size == metadata.len()
                    && before.modified.is_some()
                    && before.modified == modified(&metadata)
                    && (before.file.is_empty() || before.file == number(&path))
            });
            if same {
                scan.found.insert(relative, before.cloned().unwrap_or_default());
                continue;
            }
            match digested(&path, before)? {
                Some(noted) => {
                    scan.found.insert(relative, noted);
                }
                None => scan.moving.push(relative),
            }
        }
        if empty && !prefix.is_empty() {
            scan.found.insert(prefix, Noted::default());
        }
    }
    Ok(scan)
}

/// The bytes of the file at `path`, at most `most` of them.
pub(super) fn read(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // One more than the most, to tell a file past it; never past what a
    // length holds, or `take` reads nothing.
    fastctx_platform::file_read::open(path)?.take(most.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(io::Error::other(format!("more than {most} bytes")));
    }
    Ok(bytes)
}

/// Writes `bytes` at `path` whole, made executable or not, its folders made
/// as needed; noted by the new file before it moved into place. What it
/// displaced, where the platform swaps the two and that was not `expected`
/// (the digest of what this computer wrote there), comes back: a program's
/// save just before, for the caller to keep.
pub(super) fn write(
    path: &Path,
    bytes: &[u8],
    executable: bool,
    expected: Option<&str>,
) -> io::Result<(Noted, Option<Vec<u8>>)> {
    if let Some(parent) = path.parent() {
        fastctx_platform::disk::create_dir_all(parent)?;
    }
    let noted = fastctx_platform::publish_noted(path, bytes, fastctx_platform::Permissions::KeepExisting)?;
    // Its mode first: what it displaced leaves the disk only once nothing
    // more can fail here, and a failure leaves it where it was.
    mode(path, executable)?;
    let raced = match &noted.displaced {
        Some(displaced) => {
            let held = fastctx_platform::disk::read(displaced)?;
            fastctx_platform::disk::remove_file(displaced)?;
            let digest = fastctx_types::skill_tree::digest_of(&held);
            (Some(digest.as_str()) != expected && held != bytes).then_some(held)
        }
        None => None,
    };
    let modified = noted
        .modified
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|since| i128::try_from(since.as_nanos()).ok());
    let file = noted.identity.as_ref().and_then(|identity| serde_json::to_string(identity).ok()).unwrap_or_default();
    Ok((
        Noted {
            digest: Some(fastctx_types::skill_tree::digest_of(bytes)),
            size: bytes.len() as u64,
            executable,
            modified,
            file,
        },
        raced,
    ))
}

#[cfg(unix)]
fn mode(path: &Path, executable: bool) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut permissions = fastctx_platform::disk::metadata(path)?.permissions();
    let mode = permissions.mode();
    let wanted = if executable { mode | ((mode & 0o444) >> 2) } else { mode & !0o111 };
    if wanted != mode {
        permissions.set_mode(wanted);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn mode(_path: &Path, _executable: bool) -> io::Result<()> {
    Ok(())
}

/// Makes way at `path` under `folder` for a folder, where `wanted` says so,
/// or a file: a file standing where a folder goes, on the way to `path` or
/// at it, or a folder standing where the file goes, is first put out of every
/// program's way under a name scans leave alone, then removed where all of it
/// is as `known` notes it (files as written there before), else moved aside
/// whole by `aside`, as it is, before anything is written there.
pub(super) fn make_way(
    folder: &Path,
    path: &str,
    wanted: bool,
    known: &BTreeMap<String, Noted>,
    aside: &mut dyn FnMut(&str, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    let mut at = String::new();
    for (index, part) in parts.iter().enumerate() {
        if !at.is_empty() {
            at.push('/');
        }
        at.push_str(part);
        let goes_folder = index + 1 < parts.len() || wanted;
        let standing = folder.join(&at);
        let Ok(metadata) = fastctx_platform::disk::symlink_metadata(&standing) else { return Ok(()) };
        let stands_folder = metadata.is_dir();
        if stands_folder == goes_folder {
            if stands_folder {
                continue;
            }
            return Ok(());
        }
        // Judged once nothing can write it by its path: a save made meanwhile
        // lands where it stood, and is taken in or kept like any other.
        let out = standing.with_file_name(format!(".fastctx-way-{}.tmp", jiff::Timestamp::now().as_nanosecond()));
        fastctx_platform::disk::rename(&standing, &out)?;
        let as_written = if stands_folder { folder_known(&out, &at, known)? } else { as_known(&out, &at, known) };
        return match (as_written, stands_folder) {
            // What could not be kept aside goes back where it stood.
            (false, _) => aside(&at, &out).inspect_err(|_| {
                let _ = fastctx_platform::disk::rename(&out, &standing);
            }),
            (true, true) => fastctx_platform::disk::remove_dir_all(&out),
            (true, false) => remove(&out),
        };
    }
    Ok(())
}

/// Whether the file at `standing` (`at` in the folder) is a file as `known`
/// notes it; a link never is.
fn as_known(standing: &Path, at: &str, known: &BTreeMap<String, Noted>) -> bool {
    let Some(digest) = known.get(at).and_then(|noted| noted.digest.as_deref()) else { return false };
    fastctx_platform::disk::symlink_metadata(standing).is_ok_and(|metadata| metadata.file_type().is_file())
        && digested(standing, None).ok().flatten().and_then(|noted| noted.digest).as_deref() == Some(digest)
}

/// Whether the folder `standing` (`at` in the folder) holds nothing but what
/// `known` notes as it is: files as written there before, and folders whose
/// own are so, an empty one only where `known` notes it; nothing left alone,
/// no link.
fn folder_known(standing: &Path, at: &str, known: &BTreeMap<String, Noted>) -> io::Result<bool> {
    let mut entries = fastctx_platform::disk::read_dir(standing)?.peekable();
    if entries.peek().is_none() {
        return Ok(known.get(at).is_some_and(|noted| noted.digest.is_none()));
    }
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let (inner, within) = (entry.path(), format!("{at}/{name}"));
        let metadata = fastctx_platform::disk::symlink_metadata(&inner)?;
        let whole = if metadata.is_dir() {
            !ignored(&name, true) && folder_known(&inner, &within, known)?
        } else {
            !ignored(&name, false) && as_known(&inner, &within, known)
        };
        if !whole {
            return Ok(false);
        }
    }
    Ok(true)
}

/// What this computer put out of the way under the folder and left there,
/// stopped before it was kept aside or removed: by its path in the folder.
pub(super) fn left_out(folder: &Path) -> io::Result<Vec<(String, std::path::PathBuf)>> {
    fn walk(dir: &Path, prefix: &str, found: &mut Vec<(String, std::path::PathBuf)>) -> io::Result<()> {
        for entry in fastctx_platform::disk::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            if name.starts_with(".fastctx-way-") && name.ends_with(".tmp") {
                found.push((relative, entry.path()));
                continue;
            }
            let metadata = fastctx_platform::disk::symlink_metadata(entry.path())?;
            if metadata.is_dir() && !ignored(&name, true) {
                walk(&entry.path(), &relative, found)?;
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    match walk(folder, "", &mut found) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(found),
    }
}

/// Whether the paths `one` and `other` name a single file, as two names
/// differing only by case do on a file system that does not tell them apart.
pub(super) fn same_file(one: &Path, other: &Path) -> bool {
    let identity = |path: &Path| {
        fastctx_platform::disk::symlink_metadata(path).ok().filter(|metadata| metadata.file_type().is_file())?;
        Some(number(path)).filter(|found| !found.is_empty())
    };
    identity(one).is_some_and(|found| identity(other) == Some(found))
}

/// Gives the file at `from` the name `to`, which differs from it only by
/// case on a file system keeping one file for both: by way of a third name.
pub(super) fn recase(from: &Path, to: &Path) -> io::Result<()> {
    let between = to.with_file_name(format!(".fastctx-case-{}.tmp", jiff::Timestamp::now().as_nanosecond()));
    fastctx_platform::disk::rename(from, &between)?;
    fastctx_platform::disk::rename(&between, to)
}

/// Takes away a file the version before had and this one has not, where it
/// still stands as a file: a folder of this version standing there now, or
/// a file of this version standing where its folder was, stays.
pub(super) fn remove_left(path: &Path) -> io::Result<()> {
    match fastctx_platform::disk::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => remove(path),
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Takes the file at `path` away; one already gone is no failure.
pub(super) fn remove(path: &Path) -> io::Result<()> {
    match fastctx_platform::disk::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Takes the folders under `folder` that hold nothing any more away, the
/// deepest first, but those `kept`, the empty folders of the skill's tree;
/// `folder` itself stays.
pub(super) fn prune(folder: &Path, kept: &BTreeSet<String>) -> io::Result<()> {
    fn walk(dir: &Path, prefix: &str, kept: &BTreeSet<String>) -> io::Result<bool> {
        let mut empty = true;
        for entry in fastctx_platform::disk::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let metadata = fastctx_platform::disk::symlink_metadata(entry.path())?;
            // What is left alone, a cache or a version control's folder or
            // one this computer put out of the way, is neither walked nor
            // taken away, and keeps its folder.
            if metadata.is_dir() && !fastctx_platform::owned_directory::is_link(&metadata) && !ignored(&name, true) {
                if walk(&entry.path(), &relative, kept)? && !kept.contains(&relative) {
                    let _ = fastctx_platform::disk::remove_dir(entry.path());
                } else {
                    empty = false;
                }
            } else {
                empty = false;
            }
        }
        Ok(empty)
    }
    match walk(folder, "", kept) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
