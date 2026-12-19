//! The folders in a folder of this machine, for the user choosing one on it
//! from any device (`world-gui.md`, 新对话): names and paths only, never
//! what is in a file.

use std::path::Path;

use fastctx_types::MachineName;
use fastctx_types::focus::{Folder, Folders};
use fastctx_types::ipc::Failure;

use crate::run::present::display_path;

/// The folders in `path`, or with none the places a choice starts from: the
/// user's home, and each local disk (`/` on Unix).
pub fn list(machine: MachineName, path: Option<&str>) -> Result<Folders, Failure> {
    list_page(machine, path, None)
}

/// Folders one listing from the first gives at most, and pages of a
/// folder's entries it looks through for them.
const FOLDERS_MOST: usize = 4096;
const PAGES_MOST: usize = 256;
const PAGE_BYTES: usize = 512 * 1024;

/// One bounded page of child directories and ordinary files. The caller
/// keeps the enumeration cursor rather than reopening the directory.
pub fn entries(machine: MachineName, path: Option<&str>, cursor: Option<&str>) -> Result<Folders, Failure> {
    one_page(machine, path, cursor, true)
}

/// The folders in `path` from `cursor` on (from the first when none), page
/// after page of its entries until at least `FOLDERS_MOST` folders or
/// `PAGES_MOST` pages were looked through: a folder whose first pages are
/// all files still shows the folders after them. Every folder of a page
/// looked through is given, so the cursor given back goes on from just
/// after them.
pub fn list_page(machine: MachineName, path: Option<&str>, cursor: Option<&str>) -> Result<Folders, Failure> {
    let mut whole = one_page(machine.clone(), path, cursor, false)?;
    let mut bytes = weight(&whole.folders);
    let mut pages = 1;
    while let Some(next) = whole.next_cursor.clone()
        && whole.folders.len() < FOLDERS_MOST
        && pages < PAGES_MOST
        && bytes < PAGE_BYTES
    {
        // A folder changed as it is read keeps what was read so far, said so.
        let Ok(page) = one_page(machine.clone(), path, Some(&next), false) else { break };
        bytes += weight(&page.folders);
        whole.folders.extend(page.folders);
        whole.next_cursor = page.next_cursor;
        whole.truncated = page.truncated;
        pages += 1;
    }
    whole.folders.sort_by(by_name);
    Ok(whole)
}

fn weight(entries: &[Folder]) -> usize {
    entries.iter().map(|entry| entry.name.len() + entry.path.len() + 48).sum()
}

fn by_name(a: &Folder, b: &Folder) -> std::cmp::Ordering {
    a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name))
}

fn one_page(
    machine: MachineName,
    path: Option<&str>,
    cursor: Option<&str>,
    include_files: bool,
) -> Result<Folders, Failure> {
    let mut files = include_files.then(Vec::new);
    if let Some(path) = path {
        fastctx_types::file_limits::text(path, fastctx_types::file_limits::PATH_BYTES, "path")
            .map_err(Failure::not_run)?;
    }
    if let Some(cursor) = cursor {
        fastctx_types::file_limits::text(cursor, 128, "directory cursor").map_err(Failure::not_run)?;
    }
    let home =
        fastctx_platform::user_home().map_err(|error| Failure::not_run(format!("finding the home folder: {error}")))?;
    let home = written(&home);
    let Some(path) = path else {
        let mut folders = vec![Folder { name: home.clone(), path: home.clone(), hidden: false }];
        for root in roots().map_err(Failure::not_run)? {
            if !folders.iter().any(|folder| same(&folder.path, &root)) {
                folders.push(Folder { name: root.clone(), path: root, hidden: false });
            }
        }
        if cursor.is_some() {
            return Err(Failure::not_run("the root places have no continuation"));
        }
        return Ok(Folders {
            machine,
            path: None,
            parent: None,
            home,
            folders,
            files,
            next_cursor: None,
            truncated: false,
        });
    };
    let folder = Path::new(path);
    if !folder.is_absolute() {
        return Err(Failure::not_run(format!("{path} is not an absolute path")));
    }
    // A folder macOS keeps private is said as that, with where to allow it.
    let unread = |error: std::io::Error| {
        if fastctx_platform::privacy::refused(path, &error) {
            Failure::mac_privacy(fastctx_platform::privacy::said(path))
        } else {
            Failure::not_run(format!("{path}: {error}"))
        }
    };
    let page = crate::directory_page::read(folder, cursor).map_err(unread)?;
    let mut folders = Vec::new();
    let mut next = page.next;
    let mut entries = page.entries.into_iter();
    let mut bytes = 0;
    while let Some(entry) = entries.next() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        let target = if kind.is_dir() || (kind.is_symlink() && path.is_dir()) {
            &mut folders
        } else if include_files && (kind.is_file() || (kind.is_symlink() && path.is_file())) {
            files.as_mut().expect("the browser requested file names")
        } else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let hidden = name.starts_with('.') || hidden(&entry);
        let item = Folder { path: written(&path), name, hidden };
        let cost = weight(std::slice::from_ref(&item));
        if bytes > 0 && bytes + cost > PAGE_BYTES {
            let rest = std::iter::once(entry).chain(entries).collect();
            next = Some(crate::directory_page::prepend(folder, rest, next, &page.identity).map_err(unread)?);
            break;
        }
        target.push(item);
        bytes += cost;
    }
    if let Some(items) = &mut files {
        items.sort_by(by_name);
    }
    folders.sort_by(by_name);
    crate::directory_page::unchanged(folder, &page.identity).map_err(unread)?;
    let parent = folder.parent().map(written);
    Ok(Folders {
        machine,
        path: Some(written(folder)),
        parent,
        home,
        folders,
        files,
        truncated: next.is_some(),
        next_cursor: next,
    })
}

/// A path as this machine's folders are written to the model and the user:
/// absolute, with `/` on Windows too.
fn written(path: &Path) -> String {
    display_path(&path.to_string_lossy())
}

fn same(a: &str, b: &str) -> bool {
    if cfg!(windows) { a.trim_end_matches('/').eq_ignore_ascii_case(b.trim_end_matches('/')) } else { a == b }
}

#[cfg(windows)]
fn roots() -> Result<Vec<String>, String> {
    let disks = fastctx_platform::disks::fixed_disks().map_err(|error| format!("listing the disks: {error}"))?;
    Ok(disks.iter().map(|disk| written(disk)).collect())
}

#[cfg(not(windows))]
fn roots() -> Result<Vec<String>, String> {
    Ok(vec!["/".to_string()])
}

#[cfg(windows)]
fn hidden(entry: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    /// `FILE_ATTRIBUTE_HIDDEN`.
    const HIDDEN: u32 = 0x2;
    entry.metadata().is_ok_and(|metadata| metadata.file_attributes() & HIDDEN != 0)
}

#[cfg(not(windows))]
fn hidden(_: &std::fs::DirEntry) -> bool {
    false
}
