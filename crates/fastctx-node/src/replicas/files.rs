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
            // Made writable where it can be: a file this user may not change
            // is still taken away where its folder lets it, and a folder kept
            // read-only gives up what it holds only once it may be written.
            if metadata.file_type().is_file() || metadata.permissions().readonly() {
                let _ = writable(path);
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

#[cfg(unix)]
fn same_file(_path: &Path, metadata: &std::fs::Metadata, expected: &str) -> bool {
    use fastctx_types::sync::cursor::Count;
    use std::os::unix::fs::MetadataExt as _;
    let id =
        fastctx_platform::file_read::FileIdentity::Unix { device: Count(metadata.dev()), inode: Count(metadata.ino()) };
    serde_json::to_string(&id).is_ok_and(|value| value == expected)
}

#[cfg(windows)]
fn same_file(path: &Path, _metadata: &std::fs::Metadata, expected: &str) -> bool {
    number(path).as_deref() == Some(expected)
}

/// Whether `path` still holds what was projected there, by its length,
/// modification time and file alone: a file noted with no number, on a
/// filesystem that gives none, by its length and time.
pub(crate) fn intact(path: &Path, projected: &Projected) -> bool {
    fastctx_platform::disk::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.file_type().is_file()
            && metadata.len() == projected.text.len
            && modified(&metadata).is_some_and(|time| Some(time) == projected.modified)
            && projected.file.as_ref().is_none_or(|file| file.is_empty() || same_file(path, &metadata, file))
    })
}

/// Publish a new projection. Keep any unknown contents while the exchanged
/// file is still on disk, including a save made after the original check.
fn put(
    path: &Path,
    text: &str,
    known: &[&Text],
    keep: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Projected> {
    let named = Text::of(text);
    let noted = fastctx_platform::publish_noted(path, text.as_bytes(), fastctx_platform::Permissions::Private)?;
    if let Some(displaced) = &noted.displaced {
        let bytes = fastctx_platform::disk::read(displaced)?;
        if !named.held_in(&bytes) && !known.iter().any(|known| known.held_in(&bytes)) {
            keep(&bytes)?;
        }
        let _ = writable(displaced);
        fastctx_platform::disk::remove_file(displaced)?;
    }
    let modified = noted
        .modified
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|since| i128::try_from(since.as_nanos()).ok());
    let file = noted.identity.as_ref().and_then(|identity| serde_json::to_string(identity).ok()).unwrap_or_default();
    Ok(Projected { text: named, modified, file: Some(file) })
}

/// The bytes at `path` once two reads of it agree, none while it is being
/// written or is no file: what a program wrote is taken whole, not half. A
/// file with another name linked to it, or longer than `most`, is not read.
pub(crate) fn settled(path: &Path, most: u64) -> io::Result<Option<Vec<u8>>> {
    let metadata = match fastctx_platform::disk::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_file() || linked(&metadata) {
        return Ok(None);
    }
    if metadata.len() > most {
        return Err(io::Error::other(format!("it is {} bytes, more than the {most} a document holds", metadata.len())));
    }
    let first = fastctx_platform::disk::read(path)?;
    let second = fastctx_platform::disk::read(path)?;
    Ok((first == second).then_some(first))
}

/// What `settled` reads, with the file's length, time and number as they
/// were across both reads: what the file held is noted by them, never by a
/// look after a program may have saved over it.
pub(crate) struct Read {
    pub bytes: Vec<u8>,
    pub modified: Option<i128>,
    pub file: String,
}

/// `settled`, the file noted as it was read.
pub(crate) fn settled_noted(path: &Path, most: u64) -> io::Result<Option<Read>> {
    let before =
        fastctx_platform::disk::symlink_metadata(path).ok().map(|metadata| (metadata.len(), modified(&metadata)));
    let number_before = number(path);
    let Some(bytes) = settled(path, most)? else { return Ok(None) };
    let after =
        fastctx_platform::disk::symlink_metadata(path).ok().map(|metadata| (metadata.len(), modified(&metadata)));
    if before != after || number(path) != number_before || before.is_some_and(|(len, _)| len != bytes.len() as u64) {
        return Ok(None);
    }
    let modified = before.and_then(|(_, modified)| modified);
    Ok(Some(Read { bytes, modified, file: number_before.unwrap_or_default() }))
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
    publish_as(path, text, projected, previous, true, &mut |bytes| archive(path, bytes))
}

/// The caller keeps unexpected saves before the projection replaces them.
pub(crate) fn publish_as(
    path: &Path,
    text: &str,
    projected: Option<&Projected>,
    previous: Option<&Text>,
    readonly: bool,
    keep: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Projected> {
    let parent = path.parent().ok_or_else(|| io::Error::other("a replica has no parent directory"))?;
    directory(parent)?;
    let named = Text::of(text);
    // On a machine shared whole what another program wrote goes under
    // `tampering/`, as before; elsewhere it comes back for the caller.
    let found = match looked(path, Some(&named), projected, previous)? {
        Looked::Same => {
            protect(path, readonly)?;
            return stamp(path, named);
        }
        Looked::Ready => None,
        Looked::Other(_) if readonly => {
            quarantine(path)?;
            None
        }
        Looked::Other(bytes) => {
            // A program wrote over the very text that is to be written:
            // nothing newer is to be shown over what it wrote, which stays
            // for the intake to take in, the file noted as it was.
            if let Some(projected) = projected.filter(|projected| projected.text == named) {
                return Ok(projected.clone());
            }
            keep(&bytes)?;
            Some(bytes)
        }
    };
    let other = found.as_deref().map(Text::of_bytes);
    let known: Vec<&Text> =
        projected.map(|projected| &projected.text).into_iter().chain(previous).chain(other.as_ref()).collect();
    let published = put(path, text, &known, keep)?;
    protect(path, readonly)?;
    Ok(published)
}

/// Writes `text` at `path` in place of what this computer last wrote there,
/// `found`, read whole just now: nothing is kept aside, the file stays
/// writable, and what it holds afterwards is noted.
pub(crate) fn replace(
    path: &Path,
    text: &str,
    found: &Text,
    keep: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Projected> {
    let parent = path.parent().ok_or_else(|| io::Error::other("a replica has no parent directory"))?;
    directory(parent)?;
    if fastctx_platform::disk::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file()) {
        writable(path)?;
    }
    put(path, text, &[found], keep)
}

/// Notes what `path` holds now, `text` as this computer last saw it written
/// there by another program and took it in, read-only or writable as
/// `readonly` says.
pub(crate) fn noted(path: &Path, text: Text, readonly: bool) -> io::Result<Projected> {
    protect(path, readonly)?;
    stamp(path, text)
}

/// Whether the file `metadata` describes has other names linked to it: one
/// written through would change them too.
fn linked(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        metadata.nlink() > 1
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

/// Keeps `bytes`, saved at `path` just as it was written over, under
/// `tampering/` beside it.
fn archive(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("a replica has no parent directory"))?;
    let name = path.file_name().ok_or_else(|| io::Error::other("a replica has no filename"))?;
    let archive = parent.join("tampering");
    directory(&archive)?;
    let archive = archive.join(name);
    directory(&archive)?;
    let stamp = jiff::Timestamp::now().as_nanosecond();
    for attempt in 0_u32.. {
        let kept = archive.join(if attempt == 0 { format!("{stamp}") } else { format!("{stamp}-{attempt}") });
        match fastctx_platform::publish_new(&kept, bytes, fastctx_platform::Permissions::Private) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result,
        }
    }
    unreachable!("the attempts are unbounded")
}

/// Takes a retired document's projection away, keeping what was changed in
/// it out of band as `publish` does.
pub(crate) fn retire(path: &Path, projected: Option<&Projected>, previous: Option<&Text>) -> io::Result<()> {
    match fastctx_platform::disk::symlink_metadata(path) {
        Ok(m) if !m.is_file() => return quarantine(path),
        Ok(_) => writable(path)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    super::displaced::remove(path, |moved| {
        let bytes = fastctx_platform::disk::read(moved)?;
        if !projected.is_some_and(|p| p.text.held_in(&bytes)) && !previous.is_some_and(|p| p.held_in(&bytes)) {
            archive(path, &bytes)?;
        }
        Ok(())
    })?;
    Ok(())
}

/// What `path` holds, noted by its length, time and number: a filesystem that
/// numbers no file notes an empty number, never none, which only a release
/// before these notes leaves.
fn stamp(path: &Path, text: Text) -> io::Result<Projected> {
    Ok(Projected {
        text,
        modified: modified(&fastctx_platform::disk::metadata(path)?),
        file: Some(number(path).unwrap_or_default()),
    })
}

/// What stands at a path about to be written.
enum Looked {
    /// What is to be written, there already.
    Same,
    /// Nothing, or what this computer projected there.
    Ready,
    /// Something else, read whole and left in place.
    Other(Vec<u8>),
}

/// Looks at what stands at `path`, made writable to be written over; what is
/// no file is moved under `tampering/` whole.
fn looked(
    path: &Path,
    text: Option<&Text>,
    projected: Option<&Projected>,
    previous: Option<&Text>,
) -> io::Result<Looked> {
    let metadata = match fastctx_platform::disk::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Looked::Ready),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_file() {
        quarantine(path)?;
        return Ok(Looked::Ready);
    }
    // Read whole: a change that kept the file's length and time is still a
    // change, and replacing a projection is rare enough to afford it.
    let bytes = fastctx_platform::disk::read(path)?;
    let held = Text::of_bytes(&bytes);
    if text.is_some_and(|text| *text == held) {
        return Ok(Looked::Same);
    }
    // The text to be written, or what this computer projected, saved again
    // with a byte order mark or CRLF line ends is no other program's change.
    let ours = text.is_some_and(|text| text.held_in(&bytes))
        || projected.is_some_and(|projected| projected.text.held_in(&bytes))
        || previous.is_some_and(|previous| previous.held_in(&bytes));
    writable(path)?;
    Ok(if ours { Looked::Ready } else { Looked::Other(bytes) })
}

/// Keeps what replaced a projection under `tampering/<file name>/`, one
/// entry each time it is found, never over an earlier one.
fn quarantine(path: &Path) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("a replica has no parent directory"))?;
    let name = path.file_name().ok_or_else(|| io::Error::other("a replica has no filename"))?;
    let archive = parent.join("tampering");
    directory(&archive)?;
    let archive = archive.join(name);
    directory(&archive)?;
    let stamp = jiff::Timestamp::now().as_nanosecond();
    for attempt in 0_u32.. {
        let kept = archive.join(if attempt == 0 { format!("{stamp}") } else { format!("{stamp}-{attempt}") });
        if fastctx_platform::disk::exists(&kept)? {
            continue;
        }
        let result = fastctx_platform::disk::rename(path, &kept);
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
