//! The files of documents, as this computer writes them.
//!
//! A projection's length, modification time and the file it is on, kept as
//! it is written, tell whether the file still holds it without reading it;
//! only a file that moved is read. What another program wrote there is taken
//! in as the document's next version (`super::intake`); on a machine shared
//! whole the files are read-only, and what replaced one is kept aside under
//! `tampering/` and put back, as before.

use super::{bodies::Text, state::Projected};
use std::{io, path::Path};

fn writable(path: &Path) -> io::Result<()> {
    let mut permissions = fastctx_platform::disk::metadata(path)?.permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(path, permissions)
}

pub(crate) fn delete(path: &Path) -> io::Result<()> {
    match fastctx_platform::disk::symlink_metadata(path) {
        Ok(metadata) => {
            if fastctx_platform::owned_directory::is_link(&metadata) {
                return fastctx_platform::owned_directory::delete(path);
            }
            if metadata.file_type().is_file() {
                writable(path)?;
            }
            if metadata.file_type().is_dir() {
                for entry in fastctx_platform::disk::read_dir(path)? {
                    delete(&entry?.path())?;
                }
                fastctx_platform::disk::remove_dir(path)
            } else {
                fastctx_platform::disk::remove_file(path)
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn directory(path: &Path) -> io::Result<()> {
    match fastctx_platform::disk::symlink_metadata(path) {
        Ok(metadata) if !metadata.file_type().is_dir() => {
            return Err(io::Error::other("the replica directory was redirected"));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fastctx_platform::ensure_private_dir(path)
}

fn modified(metadata: &std::fs::Metadata) -> Option<i128> {
    let since = metadata.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i128::try_from(since.as_nanos()).ok()
}

/// The file at `path` as the filesystem numbers it: its device and inode, or
/// its volume and index; none where it cannot be opened.
fn number(path: &Path) -> Option<String> {
    let file = fastctx_platform::file_read::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let snapshot = fastctx_platform::file_read::snapshot(&file, &metadata).ok()?;
    serde_json::to_string(&snapshot.identity()).ok()
}

/// Whether `path` still holds what was projected there, by its length,
/// modification time and file alone.
pub(crate) fn intact(path: &Path, projected: &Projected) -> bool {
    fastctx_platform::disk::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.file_type().is_file()
            && metadata.len() == projected.text.len
            && modified(&metadata).is_some_and(|time| Some(time) == projected.modified)
            && projected.file.as_ref().is_none_or(|file| number(path).as_ref() == Some(file))
    })
}

/// The bytes at `path` once two reads of it agree, none while it is being
/// written or is no file: what a program wrote is taken whole, not half.
pub(crate) fn settled(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let metadata = match fastctx_platform::disk::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_file() {
        return Ok(None);
    }
    let first = fastctx_platform::disk::read(path)?;
    let second = fastctx_platform::disk::read(path)?;
    Ok((first == second).then_some(first))
}

/// Puts `text` at `path`. What stands there and is neither `text` nor what
/// this computer projected there (`projected`, or for a copy that never kept
/// it, `previous`) was changed out of band: it is moved under `tampering/`,
/// never submitted and never deleted. What `path` holds now.
pub(crate) fn publish(
    path: &Path,
    text: &str,
    projected: Option<&Projected>,
    previous: Option<&Text>,
) -> io::Result<Projected> {
    publish_as(path, text, projected, previous, true)
}

/// `publish`, leaving the file writable where `readonly` is false: other
/// programs may write it, and what they write is taken in (`super::intake`).
pub(crate) fn publish_as(
    path: &Path,
    text: &str,
    projected: Option<&Projected>,
    previous: Option<&Text>,
    readonly: bool,
) -> io::Result<Projected> {
    let parent = path.parent().ok_or_else(|| io::Error::other("a replica has no parent directory"))?;
    directory(parent)?;
    let named = Text::of(text);
    if !set_aside(path, Some(&named), projected, previous)? {
        protect(path, readonly)?;
        return stamp(path, named);
    }
    fastctx_platform::publish(path, text.as_bytes(), fastctx_platform::Permissions::Private)?;
    protect(path, readonly)?;
    stamp(path, named)
}

/// Writes `text` at `path` in place of what this computer last wrote there,
/// read whole just now and found unchanged by anyone else: nothing is kept
/// aside, the file stays writable, and what it holds afterwards is noted.
pub(crate) fn replace(path: &Path, text: &str) -> io::Result<Projected> {
    let parent = path.parent().ok_or_else(|| io::Error::other("a replica has no parent directory"))?;
    directory(parent)?;
    if fastctx_platform::disk::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file()) {
        writable(path)?;
    }
    fastctx_platform::publish(path, text.as_bytes(), fastctx_platform::Permissions::Private)?;
    stamp(path, Text::of(text))
}

/// Notes what `path` holds now, `text` as this computer last saw it written
/// there by another program and took it in.
pub(crate) fn noted(path: &Path, text: Text) -> io::Result<Projected> {
    stamp(path, text)
}

/// Takes a retired document's projection away, keeping what was changed in
/// it out of band as `publish` does.
pub(crate) fn retire(path: &Path, projected: Option<&Projected>, previous: Option<&Text>) -> io::Result<()> {
    if set_aside(path, None, projected, previous)? {
        match fastctx_platform::disk::symlink_metadata(path) {
            Ok(_) => delete(path)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn stamp(path: &Path, text: Text) -> io::Result<Projected> {
    Ok(Projected { text, modified: modified(&fastctx_platform::disk::metadata(path)?), file: number(path) })
}

/// Readies `path` to hold `text`, or nothing. False when it holds `text`
/// already.
fn set_aside(
    path: &Path,
    text: Option<&Text>,
    projected: Option<&Projected>,
    previous: Option<&Text>,
) -> io::Result<bool> {
    let metadata = match fastctx_platform::disk::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_file() {
        quarantine(path, None)?;
        return Ok(true);
    }
    // Read whole: a change that kept the file's length and time is still a
    // change, and replacing a projection is rare enough to afford it.
    let bytes = fastctx_platform::disk::read(path)?;
    let held = Text::of_bytes(&bytes);
    if text.is_some_and(|text| *text == held) {
        return Ok(false);
    }
    let ours =
        projected.is_some_and(|projected| projected.text == held) || previous.is_some_and(|previous| *previous == held);
    writable(path)?;
    if !ours {
        quarantine(path, Some(&bytes[..]))?;
    }
    Ok(true)
}

/// Keeps what replaced a projection under `tampering/<file name>/`, one
/// entry each time it is found, never over an earlier one.
fn quarantine(path: &Path, bytes: Option<&[u8]>) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("a replica has no parent directory"))?;
    let name = path.file_name().ok_or_else(|| io::Error::other("a replica has no filename"))?;
    let archive = parent.join("tampering");
    directory(&archive)?;
    let archive = archive.join(name);
    directory(&archive)?;
    let stamp = jiff::Timestamp::now().as_nanosecond();
    for attempt in 0_u32.. {
        let kept = archive.join(if attempt == 0 { format!("{stamp}") } else { format!("{stamp}-{attempt}") });
        let result = match bytes {
            Some(bytes) => fastctx_platform::publish_new(&kept, bytes, fastctx_platform::Permissions::Private)
                .and_then(|()| fastctx_platform::disk::remove_file(path)),
            // Not a file, or not read: what stands there is moved aside whole.
            None if fastctx_platform::disk::symlink_metadata(&kept).is_ok() => {
                Err(io::Error::from(io::ErrorKind::AlreadyExists))
            }
            None => fastctx_platform::disk::rename(path, &kept),
        };
        match result {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result,
        }
    }
    unreachable!("the attempts are unbounded")
}

/// Removes this projection and its quarantined edits when access is withdrawn.
pub(crate) fn withdraw(world: &fastctx_types::layout::WorldDir, path: &Path) -> io::Result<()> {
    if super::removal::redirected(world, path)? {
        return Ok(());
    }
    delete(path)?;
    let Some(parent) = path.parent() else { return Ok(()) };
    let Some(name) = path.file_name() else { return Ok(()) };
    let prefix = format!("{}.", name.to_string_lossy());
    let archive = parent.join("tampering");
    if fastctx_platform::disk::symlink_metadata(&archive)
        .is_ok_and(|metadata| fastctx_platform::owned_directory::is_link(&metadata))
    {
        return delete(&archive);
    }
    delete(&archive.join(name))?;
    // Releases before format 3 kept them beside each other.
    match fastctx_platform::disk::read_dir(archive) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                if entry.file_name().to_string_lossy().starts_with(&prefix) {
                    delete(&entry.path())?;
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

/// Makes the file read-only, or writable where it was made read-only before.
fn protect(path: &Path, readonly: bool) -> io::Result<()> {
    let mut permissions = fastctx_platform::disk::metadata(path)?.permissions();
    if permissions.readonly() != readonly {
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(readonly);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}
