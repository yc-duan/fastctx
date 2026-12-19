//! A pause hides published copies. Unsynchronized user work is retained
//! only while this owner is still entitled to keep the scope on this device.

use super::{Library, Node, disk as copies, markdown, paths};
use crate::replicas::{bodies::Text, displaced};
use fastctx_platform::{Permissions, disk, publish};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

pub(super) fn oversized(node: &Node, library: &Library, path: &Path) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("a topic needs a folder"))?.join(".sync").join("unsaved");
    paths::directory(&dir, true)?;
    let target = dir.join(format!("oversize-{}.txt", jiff::Timestamp::now().as_nanosecond()));
    disk::rename(path, &target)?;
    copies::tell(node, library, format!("Memory edit too large. The file was kept at {}", target.display()));
    Ok(())
}

pub(super) fn suspend(folder: &Path, scope: &str) -> io::Result<()> {
    if !paths::directory(folder, false)? {
        return Ok(());
    }
    let private = folder.join(".sync");
    paths::directory(&private, true)?;
    let paused = private.join("paused");
    let versions = copies::versions(folder).unwrap_or_default();
    let known = versions
        .entries
        .iter()
        .map(|(id, v)| (copies::name(scope, *id, v.intro), &v.projected.text))
        .collect::<BTreeMap<_, _>>();
    for name in paths::existing(folder)?.into_iter().filter(|n| n.ends_with(".md")) {
        let path = folder.join(&name);
        let meta = disk::symlink_metadata(&path)?;
        if !meta.is_file() || fastctx_platform::owned_directory::is_link(&meta) {
            continue;
        }
        if meta.len() > markdown::MAX {
            paths::directory(&paused, true)?;
            let to = paused.join(&name);
            if disk::exists(&to)? {
                return Err(io::Error::other("an earlier memory draft is still pending"));
            }
            disk::rename(&path, &to)?;
            continue;
        }
        displaced::remove(&path, |moved| {
            let bytes = disk::read(moved)?;
            if !known.get(&name).is_some_and(|t| t.held_in(&bytes)) {
                paths::directory(&paused, true)?;
                let mut to = paused.join(&name);
                if disk::exists(&to)? {
                    let dest = private.join("unsaved");
                    paths::directory(&dest, true)?;
                    to = dest.join(format!("paused-{}.txt", jiff::Timestamp::now().as_nanosecond()));
                }
                publish(&to, &bytes, Permissions::Private)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

pub(super) fn resume(folder: &Path) -> io::Result<()> {
    let paused = folder.join(".sync").join("paused");
    if !paths::directory(&paused, false)? {
        return Ok(());
    }
    for name in paths::existing(&paused)?.into_iter().filter(|n| n.ends_with(".md")) {
        let path = folder.join(&name);
        let from = paused.join(name);
        let meta = disk::symlink_metadata(&from)?;
        if !meta.is_file() || fastctx_platform::owned_directory::is_link(&meta) {
            continue;
        }
        // Never overwrite a new edit made while the feature was disabled.
        if !disk::exists(&path)? {
            match disk::hard_link(&from, &path) {
                Ok(()) => disk::remove_file(from)?,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }
    let _ = disk::remove_dir(paused);
    Ok(())
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Attempt {
    version: Option<u64>,
    text: Text,
}

fn marker(folder: &Path, file: &str) -> PathBuf {
    folder.join(".sync").join(format!("adding-{}", Text::of(file).hash))
}

/// A missing receipt must never recreate a topic after someone changed
/// or removed it. Retry against the original version only. The caller
/// recognizes the already-accepted text before consulting this marker.
pub(super) fn begin(folder: &Path, file: &str, seen: &Text, version: Option<u64>) -> io::Result<bool> {
    let path = marker(folder, file);
    let expected = Attempt { version, text: seen.clone() };
    match disk::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            publish(&path, &serde_json::to_vec(&expected).map_err(io::Error::other)?, Permissions::Private)?;
            Ok(true)
        }
        Ok(m) if m.is_file() && !fastctx_platform::owned_directory::is_link(&m) && m.len() < 2048 => {
            let pending: Attempt = serde_json::from_slice(&disk::read(&path)?).map_err(io::Error::other)?;
            Ok(pending == expected)
        }
        Ok(_) => Err(io::Error::other("the memory draft receipt was redirected")),
        Err(e) => Err(e),
    }
}

pub(super) fn finish(folder: &Path, file: &str) -> io::Result<()> {
    match disk::remove_file(marker(folder, file)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
