//! Same-volume recovery when the normal recovery directory cannot take a
//! skill. Only fresh, marked directories at the root of the skills are ours.

use fastctx_platform::{Permissions, disk, owned_directory, publish_new};
use std::io;
use std::path::{Path, PathBuf};

const PREFIX: &str = ".fastctx-kept-";
const STAMP: &str = ".fastctx-recovery";
const WEEK: std::time::Duration = std::time::Duration::from_secs(7 * 86400);

fn beside(root: &Path) -> io::Result<PathBuf> {
    let name = format!("{PREFIX}{}.tmp", jiff::Timestamp::now().as_nanosecond());
    let holder = root.join(&name);
    disk::create_dir(&holder)?;
    fastctx_platform::ensure_private_dir(&holder)?;
    publish_new(&holder.join(STAMP), name.as_bytes(), Permissions::Private)?;
    let contents = holder.join("files");
    disk::create_dir(&contents)?;
    Ok(contents)
}

pub(super) fn save(root: &Path, file: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let name = file.file_name().ok_or_else(|| io::Error::other("a skill file has no name"))?;
    let path = beside(root)?.join(name);
    publish_new(&path, bytes, Permissions::Private)?;
    Ok(path)
}

pub(super) fn move_aside(root: &Path, standing: &Path, name: &str) -> io::Result<PathBuf> {
    let path = beside(root)?.join(name);
    disk::rename(standing, &path)?;
    Ok(path)
}

pub(super) fn prune(root: &Path) {
    let Ok(entries) = disk::read_dir(root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with(PREFIX) || !name.ends_with(".tmp") {
            continue;
        }
        let folder = entry.path();
        let marker = folder.join(STAMP);
        if disk::symlink_metadata(&folder).is_ok_and(|m| m.is_dir() && !owned_directory::is_link(&m))
            && disk::symlink_metadata(&marker).is_ok_and(|m| {
                m.is_file()
                    && !owned_directory::is_link(&m)
                    && m.len() == name.len() as u64
                    && m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|age| age >= WEEK))
            })
            && disk::read(&marker).is_ok_and(|stamp| stamp == name.as_bytes())
            && owned_directory::delete(&folder.join("files")).is_ok()
        {
            let _ = disk::remove_file(marker);
            let _ = disk::remove_dir(folder);
        }
    }
}
