//! A small, disposable record of the exact versions projected here. It
//! contains no text, titles or search index. The account ledger owns those.

use super::{Library, Node, markdown, paths};
use crate::replicas::{bodies::Text, displaced, files, state::Projected};
use fastctx_platform::{Permissions, disk, owned_directory, publish};
use fastctx_types::memories::{Entry, PERSONAL};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Local {
    pub digest: String,
    pub projected: Projected,
    pub intro: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Versions {
    /// Only a fully projected, acknowledged directory receives a version.
    #[serde(default)]
    pub revision: Option<u64>,
    pub entries: BTreeMap<u64, Local>,
}

pub(super) struct Draft {
    pub name: String,
    pub id: Option<u64>,
}

#[derive(Default)]
pub(super) struct Scan {
    pub versions: Versions,
    pub edits: Vec<Draft>,
    pub missing: BTreeSet<u64>,
    pub dirty: bool,
}

fn versions_path(folder: &Path) -> PathBuf {
    folder.join(".sync").join("versions")
}

pub(super) fn save(folder: &Path, versions: &Versions) -> io::Result<()> {
    let bytes = serde_json::to_vec(versions).map_err(io::Error::other)?;
    publish(&versions_path(folder), &bytes, Permissions::Private)
}

pub(super) fn name(scope: &str, id: u64, intro: bool) -> String {
    markdown::name(scope == PERSONAL, id, intro)
}

fn reserved(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".md") else { return false };
    stem.strip_prefix(['p', 't']).is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

pub(super) fn versions(folder: &Path) -> io::Result<Versions> {
    let path = versions_path(folder);
    match disk::symlink_metadata(&path) {
        Ok(m) if m.is_file() && !owned_directory::is_link(&m) && m.len() <= 64 << 20 => {
            serde_json::from_slice(&disk::read(&path)?).map_err(io::Error::other)
        }
        Ok(_) => Err(io::Error::other("invalid local memory version record")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Versions::default()),
        Err(e) => Err(e),
    }
}

/// Read directory attributes in bulk. Opening every topic on Windows just
/// to learn its file ID is particularly expensive on a large archive.
pub(super) fn scan(node: &Node, library: &Library, folder: &Path, scope: &str, thorough: bool) -> io::Result<Scan> {
    let mut result = Scan { versions: versions(folder)?, ..Scan::default() };
    let mut paths = result
        .versions
        .entries
        .iter()
        .map(|(&id, entry)| (name(scope, id, entry.intro), id))
        .collect::<BTreeMap<_, _>>();
    for item in disk::read_dir(folder)? {
        let item = item?;
        let Ok(file) = item.file_name().into_string() else { continue };
        if file.starts_with('.') || !file.ends_with(".md") {
            continue;
        }
        let meta = item.metadata()?;
        if meta.is_file() && meta.len() > markdown::MAX {
            if let Some(id) = paths.remove(&file) {
                super::recovery::oversized(node, library, &item.path())?;
                result.missing.insert(id);
            }
            continue;
        }
        let Some(id) = paths.remove(&file) else {
            if !reserved(&file) && item.file_type()?.is_file() {
                result.edits.push(Draft { name: file, id: None });
            }
            continue;
        };
        let prior = &mut result.versions.entries.get_mut(&id).expect("known topic").projected;
        let modified = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|d| i128::try_from(d.as_nanos()).ok());
        if !thorough
            && meta.is_file()
            && meta.len() == prior.text.len
            && modified.is_some()
            && modified == prior.modified
        {
            continue;
        }
        if let Some(found) = files::settled_noted(&item.path(), markdown::MAX)? {
            if prior.text.held_in(&found.bytes) {
                let observed =
                    Projected { text: Text::of_bytes(&found.bytes), modified: found.modified, file: Some(found.file) };
                if *prior != observed {
                    *prior = observed;
                    result.dirty = true;
                }
            } else {
                result.edits.push(Draft { name: file, id: Some(id) });
            }
        } else {
            result.missing.insert(id);
        }
    }
    result.missing.extend(paths.into_values());
    if result.dirty {
        save(folder, &result.versions)?;
    }
    Ok(result)
}

pub(super) fn tell(node: &Node, library: &Library, message: String) {
    node.log.line(&message);
    node.replicas.told.push_account(node, library.account(), message);
}

pub(super) fn keep(node: &Node, library: &Library, path: &Path, bytes: &[u8], why: &str) -> io::Result<()> {
    let folder = path.parent().ok_or_else(|| io::Error::other("a memory needs a directory"))?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let dest = folder.join(".sync").join("unsaved");
    paths::directory(&dest, true)?;
    let target =
        dest.join(format!("{}-{}.txt", jiff::Timestamp::now().as_nanosecond(), &Text::of_bytes(bytes).hash[..16]));
    publish(&target, bytes, Permissions::Private)?;
    tell(node, library, format!("Memory {name}: {why}. Your edit was kept at {}", target.display()));
    Ok(())
}

pub(super) fn present(
    node: &Node,
    library: &Library,
    folder: &Path,
    scope: &str,
    versions: &mut Versions,
    entry: &Entry,
) -> io::Result<()> {
    let path = folder.join(name(scope, entry.id, entry.about_owner()));
    let previous = versions.entries.get(&entry.id).filter(|v| v.intro == entry.about_owner());
    let text = markdown::render(entry);
    // A program may have saved an equivalent heading with plain YAML or
    // CRLF. Recognize our own receipt before normalizing the visible file.
    let accepted = files::settled(&path, markdown::MAX)?
        .filter(|raw| {
            markdown::parse(raw, library.revision, None, entry.about_owner()).is_ok_and(|draft| {
                draft.name == entry.title && draft.description == entry.description && draft.text == entry.text.trim()
            })
        })
        .map(|raw| Text::of_bytes(&raw));
    let projected =
        files::publish_as(&path, &text, previous.map(|v| &v.projected), accepted.as_ref(), false, &mut |bytes| {
            keep(node, library, &path, bytes, "a newer revision arrived")
        })?;
    versions.entries.insert(entry.id, Local { digest: entry.stamp(), projected, intro: entry.about_owner() });
    Ok(())
}

pub(super) fn retire(node: &Node, library: &Library, path: &Path, prior: &Text) -> io::Result<()> {
    displaced::remove(path, |moved| {
        let bytes = disk::read(moved)?;
        if !prior.held_in(&bytes) {
            keep(node, library, path, &bytes, "the original article was removed or replaced")?;
        }
        Ok(())
    })?;
    Ok(())
}
