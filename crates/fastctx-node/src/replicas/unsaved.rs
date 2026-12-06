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

/// The folder of what is kept aside for the copy `id`.
fn folder(world: &WorldDir, id: &str) -> PathBuf {
    let named: String = format!("{:x}", Sha256::digest(id.as_bytes())).chars().take(24).collect();
    world.path().join("unsaved").join(named)
}

/// Keeps `text`, written as the file `file` and not taken in; where it is.
pub(crate) fn keep(world: &WorldDir, id: &str, file: &Path, text: &[u8]) -> io::Result<PathBuf> {
    prune(world)?;
    let directory = folder(world, id);
    fastctx_platform::ensure_private_dir(&directory)?;
    let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let stamp = jiff::Timestamp::now().as_nanosecond();
    let path = directory.join(format!("{stamp}-{name}"));
    fastctx_platform::publish_new(&path, text, fastctx_platform::Permissions::Private)?;
    Ok(path)
}

/// Moves what stands at `standing`, a file or a whole folder, aside into
/// what is kept for the copy `id`, as it is: in a folder of its own made now,
/// so that it is kept as long as what is written there. Where it went.
pub(crate) fn set_aside(world: &WorldDir, id: &str, standing: &Path) -> io::Result<PathBuf> {
    prune(world)?;
    let directory = folder(world, id);
    fastctx_platform::ensure_private_dir(&directory)?;
    let name = standing.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let holder = directory.join(format!("{}-{name}", jiff::Timestamp::now().as_nanosecond()));
    fastctx_platform::ensure_private_dir(&holder)?;
    let path = holder.join(&name);
    fastctx_platform::disk::rename(standing, &path)?;
    Ok(path)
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
    for folder in folders {
        let folder = folder?.path();
        let Ok(entries) = fastctx_platform::disk::read_dir(&folder) else { continue };
        let mut left = 0;
        for entry in entries {
            let entry = entry?;
            let old = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age >= KEPT_FOR));
            if old {
                super::files::delete(&entry.path())?;
            } else {
                left += 1;
            }
        }
        if left == 0 {
            let _ = fastctx_platform::disk::remove_dir(&folder);
        }
    }
    Ok(())
}
