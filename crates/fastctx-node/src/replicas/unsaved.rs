//! What was written into a document's file and could not be taken in as its
//! next version, kept aside where the telling says: the World's
//! `unsaved/<document>/<when>-<name>`. Kept seven days, never synchronized,
//! and gone with the document's copy when this computer lets it go.

use fastctx_types::layout::WorldDir;
use sha2::{Digest, Sha256};
use std::io;
use std::path::{Path, PathBuf};

/// How long what is kept aside stays.
const KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);
/// The longest name of one part of a path most file systems take, in bytes.
const NAME_MOST: usize = 255;

/// `<stamp>-<name>` for what is kept aside now, cut at a character so that
/// it stays one part of a path any file system takes.
fn stamped(name: &str) -> String {
    let mut named = format!("{}-{name}", jiff::Timestamp::now().as_nanosecond());
    if named.len() > NAME_MOST {
        let mut end = NAME_MOST;
        while !named.is_char_boundary(end) {
            end -= 1;
        }
        named.truncate(end);
    }
    named
}

/// The folder of what is kept aside for the copy `id`.
fn folder(world: &WorldDir, id: &str) -> PathBuf {
    let named: String = format!("{:x}", Sha256::digest(id.as_bytes())).chars().take(24).collect();
    world.path().join("unsaved").join(named)
}

/// Keeps `text`, written as the file `file` and not taken in; where it is.
pub(crate) fn keep(world: &WorldDir, id: &str, file: &Path, text: &[u8]) -> io::Result<PathBuf> {
    // What was kept long ago and cannot go stays for a later pruning; it
    // never stands in the way of keeping this.
    let _ = prune(world);
    let directory = folder(world, id);
    fastctx_platform::ensure_private_dir(&directory)?;
    let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let path = directory.join(stamped(&name));
    fastctx_platform::publish_new(&path, text, fastctx_platform::Permissions::Private)?;
    Ok(path)
}

/// Moves what stands at `standing`, a file or a whole folder, aside into
/// what is kept for the copy `id`, as it is: in a folder of its own made now,
/// so that it is kept as long as what is written there. On another volume
/// it is copied there and then taken away. Where it went.
pub(crate) fn set_aside(world: &WorldDir, id: &str, standing: &Path) -> io::Result<PathBuf> {
    let _ = prune(world);
    let directory = folder(world, id);
    fastctx_platform::ensure_private_dir(&directory)?;
    let name = standing.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let holder = directory.join(stamped(&name));
    fastctx_platform::ensure_private_dir(&holder)?;
    let path = holder.join(&name);
    if fastctx_platform::disk::rename(standing, &path).is_err() {
        copied(standing, &path)?;
        super::files::delete(standing)?;
    }
    Ok(path)
}

/// Copies the file or folder at `from` to `to`: files by their bytes, a link
/// as a file saying where it led.
fn copied(from: &Path, to: &Path) -> io::Result<()> {
    let metadata = fastctx_platform::disk::symlink_metadata(from)?;
    if metadata.is_dir() {
        fastctx_platform::disk::create_dir_all(to)?;
        for entry in fastctx_platform::disk::read_dir(from)? {
            let entry = entry?;
            copied(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if metadata.file_type().is_file() {
        return fastctx_platform::disk::copy(from, to).map(|_| ());
    }
    let led = fastctx_platform::disk::read_link(from)?;
    fastctx_platform::publish_new(to, led.to_string_lossy().as_bytes(), fastctx_platform::Permissions::Private)
        .map(|_| ())
}

/// Lets go of what is kept aside for the copy `id`.
pub(crate) fn forget(world: &WorldDir, id: &str) -> io::Result<()> {
    super::files::delete(&folder(world, id))
}

/// Removes what was kept aside more than `KEPT_FOR` ago.
pub(crate) fn prune(world: &WorldDir) -> io::Result<()> {
    let root = world.path().join("unsaved");
    let folders = match fastctx_platform::disk::read_dir(&root) {
        Ok(folders) => folders,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    // One that cannot go stays, counted as left; the rest go on.
    for folder in folders {
        let Ok(folder) = folder else { continue };
        let folder = folder.path();
        let Ok(entries) = fastctx_platform::disk::read_dir(&folder) else { continue };
        let mut left = 0;
        for entry in entries {
            let Ok(entry) = entry else { continue };
            let old = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age >= KEPT_FOR));
            if !old || super::files::delete(&entry.path()).is_err() {
                left += 1;
            }
        }
        if left == 0 {
            let _ = fastctx_platform::disk::remove_dir(&folder);
        }
    }
    Ok(())
}
