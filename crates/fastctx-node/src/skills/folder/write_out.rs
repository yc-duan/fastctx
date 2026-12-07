//! Bringing a skill's folder to a version whole here (`design-3`, 3.3): what
//! changed since the version written before is put in place a file at a
//! time, new and changed files first, `SKILL.md` after them, files gone
//! last; a file another program holds open is tried again at the next pass.
//! What was set to change is kept first, so a stop meanwhile is taken up
//! where it stood: a file found as this version has it is noted, one as the
//! version before had it is written, and one that is neither, another
//! program's, is kept aside before it is written over.

use super::disk;
use super::replica::{Replica, Version};
use super::state::{Noted, Root, Writing, Written};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

/// Whether `error` says another program holds the file open: tried again.
fn busy(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(32 | 33)) && cfg!(windows)
}

/// Brings the folder of `version` under `root` to it, from what was written
/// there before (`written`). What stood in a file and was neither, another
/// program's, is given to `kept`, which keeps it aside, before it is written
/// over, and nothing is written over where that fails; a file or folder
/// standing where the other goes is moved aside whole by `aside`, as it is.
/// What is written now, and whether all of it was.
pub(super) fn bring(
    root: &Root,
    replica: &Replica,
    version: &Version,
    written: Option<&Written>,
    kept: &mut dyn FnMut(&str, Vec<u8>) -> io::Result<()>,
    aside: &mut dyn FnMut(&str, &std::path::Path) -> io::Result<()>,
) -> io::Result<(Written, bool)> {
    let name = &version.head.name;
    let folder = root.folder(name);
    let target = version.entries();
    let before: BTreeMap<String, Noted> = written.map(|written| written.files.clone()).unwrap_or_default();
    // Its version counted as the skill it names: none where another skill
    // stood here before.
    let mut journal = Written {
        skill: version.head.skill.clone(),
        name: name.clone(),
        version: written.filter(|written| written.skill == version.head.skill).map_or(0, |written| written.version),
        files: before.clone(),
        writing: Some(Writing { version: version.head.version, files: target.clone() }),
    };
    root.save(&journal)?;
    fastctx_platform::disk::create_dir_all(&folder)?;
    let here = disk::scan(&folder, &before)?;
    let mut noted: BTreeMap<String, Noted> = BTreeMap::new();
    let mut whole = here.moving.is_empty();
    // `SKILL.md` last: a folder read meanwhile never names files not there yet.
    let mut order: Vec<&String> = target.keys().filter(|path| path.as_str() != "SKILL.md").collect();
    order.extend(target.keys().filter(|path| path.as_str() == "SKILL.md"));
    for path in order {
        let entry = &target[path];
        let standing = here.found.get(path.as_str());
        let as_wanted = standing.is_some_and(|standing| {
            standing.digest == entry.digest && (entry.is_folder() || standing.executable == entry.executable)
        });
        if as_wanted {
            noted.insert(path.clone(), standing.cloned().unwrap_or_default());
            continue;
        }
        // A file where a folder goes, or the other way round: moved aside
        // first, as it is.
        disk::make_way(&folder, path, entry.is_folder(), aside)?;
        if entry.is_folder() {
            fastctx_platform::disk::create_dir_all(folder.join(path))?;
            noted.insert(path.clone(), Noted::default());
            continue;
        }
        let was = before.get(path.as_str()).and_then(|was| was.digest.clone());
        // Neither what was written before nor this version: another
        // program's, kept before it is written over.
        if let Some(standing) = standing
            && standing.digest != was
            && let Ok(bytes) = disk::read(&folder.join(path), u64::MAX)
        {
            kept(path, bytes)?;
        }
        // Standing under another case of the name, the same file where cases
        // are not told apart: written over too, so kept first where it is not
        // as written before.
        if standing.is_none()
            && let Some(other) = recased(&here.found, path)
            && disk::same_file(&folder.join(other), &folder.join(path))
            && here.found.get(other).map(|noted| &noted.digest) != before.get(other).map(|noted| &noted.digest)
            && let Ok(bytes) = disk::read(&folder.join(other), u64::MAX)
        {
            kept(other, bytes)?;
        }
        let bytes = replica.bytes(&version.files[path].1).map_err(io::Error::other)?;
        let expected = standing.and_then(|standing| standing.digest.clone());
        match disk::write(&folder.join(path), &bytes, entry.executable, expected.as_deref()) {
            Ok((written, raced)) => {
                if let Some(raced) = raced {
                    kept(path, raced)?;
                }
                noted.insert(path.clone(), written);
            }
            Err(error) if busy(&error) => {
                whole = false;
                if let Some(was) = before.get(path.as_str()) {
                    noted.insert(path.clone(), was.clone());
                }
            }
            Err(error) => return Err(error),
        }
    }
    for (path, was) in &before {
        if target.contains_key(path) || was.digest.is_none() {
            continue;
        }
        let file = folder.join(path);
        // Only recased by this version, on a file system that does not tell
        // cases apart: it is the file just written, given this version's case
        // in one move where it does not have it yet.
        if let Some(recased) = recased(&target, path)
            && disk::same_file(&file, &folder.join(recased))
        {
            let _ = fastctx_platform::disk::rename(&file, folder.join(recased));
            continue;
        }
        if let Some(standing) = here.found.get(path.as_str())
            && standing.digest != was.digest
            && let Ok(bytes) = disk::read(&file, u64::MAX)
        {
            kept(path, bytes)?;
        }
        match disk::remove_left(&file) {
            Ok(()) => {}
            Err(error) if busy(&error) => {
                whole = false;
                noted.insert(path.clone(), was.clone());
            }
            Err(error) => return Err(error),
        }
    }
    let folders: BTreeSet<String> =
        target.iter().filter(|(_, entry)| entry.is_folder()).map(|(path, _)| path.clone()).collect();
    disk::prune(&folder, &folders)?;
    if whole {
        journal.version = version.head.version;
        journal.writing = None;
    }
    journal.files = noted;
    root.save(&journal)?;
    Ok((journal, whole))
}

/// The path of `tree` that `path` differs from only by case, other than it.
pub(super) fn recased<'a, T>(tree: &'a BTreeMap<String, T>, path: &str) -> Option<&'a String> {
    let key = fastctx_types::skill_files::path_key(path);
    tree.keys().find(|other| other.as_str() != path && fastctx_types::skill_files::path_key(other) == key)
}

/// Takes the files of a skill taken down or deleted away from its folder,
/// and the folder where nothing else is left in it: what is left alone (a
/// cache, a version control's folder) stays. What another program changed
/// or added since it was written is given to `kept` first.
pub(super) fn take_away(
    root: &Root,
    written: &Written,
    kept: &mut dyn FnMut(&str, Vec<u8>) -> io::Result<()>,
) -> io::Result<()> {
    let folder = root.folder(&written.name);
    if fastctx_platform::disk::symlink_metadata(&folder).is_err() {
        return root.forget(&written.name);
    }
    let here = disk::scan(&folder, &written.files)?;
    for (path, standing) in &here.found {
        if standing.digest.is_none() {
            continue;
        }
        let file = folder.join(path);
        let changed = written.files.get(path).is_none_or(|was| was.digest != standing.digest);
        if changed && let Ok(bytes) = disk::read(&file, u64::MAX) {
            kept(path, bytes)?;
        }
        disk::remove(&file)?;
    }
    disk::prune(&folder, &BTreeSet::new())?;
    let _ = fastctx_platform::disk::remove_dir(&folder);
    root.forget(&written.name)
}
