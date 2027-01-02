//! Personal working copies never share the project's common folder.
//! Derive every path from authenticated IDs, never from a topic title.

use super::{Library, Node};
use crate::replicas::{files, publication};
use fastctx_net::{link::Link, memories::private};
use fastctx_platform::{disk, ensure_private_dir, owned_directory};
use fastctx_types::{
    AccountName,
    access::{HubId, TownId},
    memories::{PERSONAL, scope_key},
};
use jiff::Timestamp;
use sha2::{Digest, Sha256};
use std::{
    io,
    path::{Path, PathBuf},
};

pub(super) fn owner_id(account: &AccountName, opened: Timestamp) -> String {
    let digest = Sha256::digest(format!("{account}\n{}", opened.as_nanosecond()));
    format!("a-{:.24}", format!("{digest:x}"))
}

pub(super) fn base(node: &Node, library: &Library) -> PathBuf {
    node.root
        .join("memory")
        .join(library.account().hub.as_str())
        .join(owner_id(&library.account().account, library.owner.opened))
}

pub(in crate::memories) fn enabled(node: &Node, library: &Library) -> bool {
    if !library.current(node) || library.settings.import.is_some() {
        return false;
    }
    let view = library.link.view();
    view.memory_files
        && view.me().is_some_and(|m| m.is_machine())
        && crate::assets::shared_elsewhere(node, &library.account().hub).is_none()
}

pub(super) fn permitted(node: &Node, library: &Library, scope: &str) -> bool {
    enabled(node, library)
        && (scope == PERSONAL
            || TownId::try_from(scope.to_owned())
                .is_ok_and(|id| library.link.view().in_project(&library.account().account, &id)))
}

/// Reject directory links at every level, including the metadata directory.
pub(super) fn directory(path: &Path, create: bool) -> io::Result<bool> {
    let allowed = |m: &std::fs::Metadata| m.is_dir() && !owned_directory::is_link(m);
    match disk::symlink_metadata(path) {
        Ok(m) if allowed(&m) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if !create {
                return Ok(false);
            }
            ensure_private_dir(path)?;
            if !allowed(&disk::symlink_metadata(path)?) {
                return Err(io::Error::other("memory directory was redirected"));
            }
            Ok(true)
        }
        Ok(_) => Err(io::Error::other(format!("{} is not a private memory directory", path.display()))),
        Err(error) => Err(error),
    }
}

pub(super) fn account(node: &Node, library: &Library) -> io::Result<PathBuf> {
    let path = base(node, library);
    for folder in path.ancestors().take(3).collect::<Vec<_>>().into_iter().rev() {
        directory(folder, true)?;
    }
    Ok(path)
}

pub(super) fn folder(node: &Node, library: &Library, scope: &str) -> io::Result<PathBuf> {
    if !permitted(node, library, scope) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "memory access changed"));
    }
    let path = account(node, library)?.join(scope);
    directory(&path, true)?;
    directory(&path.join(".sync"), true)?;
    super::recovery::resume(&path)?;
    Ok(path)
}

/// The writer holds the publication lock for a short local operation.
pub(super) fn existing(path: &Path) -> io::Result<Vec<String>> {
    if !directory(path, false)? {
        return Ok(Vec::new());
    }
    disk::read_dir(path)?
        .filter_map(|item| match item {
            Err(error) => Some(Err(error)),
            Ok(e) => e.file_name().into_string().ok().map(Ok),
        })
        .collect()
}

fn retains(node: &Node, link: &Link, owner: &str, scope: &str) -> bool {
    if crate::assets::shared_elsewhere(node, link.hub()).is_some() || publication::left(link) {
        return false;
    }
    let view = link.view();
    if !link.view_current() {
        return true;
    }
    let Some(me) = view.me().filter(|me| me.is_machine()) else { return false };
    let Some(name) = &me.home else { return false };
    let Some(user) = view.account(name) else { return false };
    !user.locked
        && !user.history
        && private(&view, name, &view.me)
        && owner == owner_id(name, user.opened)
        && (scope == PERSONAL || TownId::try_from(scope.to_owned()).is_ok_and(|id| view.in_project(name, &id)))
}

/// Losing access is authoritative. A transient disconnect by itself keeps
/// local edits. A failure on one path must not prevent other withdrawals.
pub(crate) fn prune(node: &Node) -> io::Result<()> {
    let root = node.root.join("memory");
    let mut error = None;
    for network in existing(&root)? {
        let Ok(id) = HubId::try_from(network) else { continue };
        let hub = root.join(id.as_str());
        let owners = match existing(&hub) {
            Ok(v) => v,
            Err(e) => {
                error.get_or_insert(e);
                continue;
            }
        };
        for owner in owners {
            if owner.len() != 26 || !owner.starts_with("a-") || !owner[2..].bytes().all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            let account = hub.join(&owner);
            let scopes = match existing(&account) {
                Ok(v) => v,
                Err(e) => {
                    error.get_or_insert(e);
                    continue;
                }
            };
            for key in scopes.into_iter().filter(|k| scope_key(k)) {
                let result = (|| {
                    let _held = node.replicas.state.publication.write();
                    let link = node.link_of(&id);
                    let allowed = link.as_ref().is_some_and(|link| retains(node, link, &owner, &key));
                    let paused = node.memories.disabled(&id)
                        || link.as_ref().is_some_and(|link| link.view_current() && !link.view().memory_files);
                    if allowed && !paused {
                        return Ok(());
                    }
                    if !directory(&root, false)? || !directory(&hub, false)? || !directory(&account, false)? {
                        return Ok(());
                    }
                    let path = account.join(&key);
                    if allowed { super::recovery::suspend(&path, &key) } else { files::delete(&path) }
                })();
                if let Err(e) = result {
                    error.get_or_insert(e);
                }
            }
        }
    }
    error.map_or(Ok(()), Err)
}
