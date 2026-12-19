//! Guest scratch can expire only while its room is idle.

use crate::{Node, job_files::Files};
use fastctx_hands::run::record;
use fastctx_platform::disk as fs;
use fastctx_types::layout::WorldDir;
use jiff::Timestamp;
use std::{io, path::Path};

/// Guest rooms belong to conversations running elsewhere. Local homes
/// are never expired by the guest policy.
pub(super) fn collect(node: &Node) -> io::Result<()> {
    let days = super::guest_days(&node.world)?;
    let now = jiff::Timestamp::now();
    for directory in super::entries(&node.world.conversations())? {
        let Some(name) = directory.file_name().and_then(|name| name.to_str()) else { continue };
        if !fs::is_dir(&directory) || fastctx_platform::owned_directory::is_link(&fs::symlink_metadata(&directory)?) {
            continue;
        }
        let kind = fastctx_types::layout::Kind::of(name);
        if matches!(kind, Some(fastctx_types::layout::Kind::Home(_))) {
            let retired = directory.join(EMPTIED);
            if fs::exists(&retired)?
                && let Ok(_claimed) = node.job_files.collect(vec![retired.clone()])
            {
                delete_owned(&retired)?;
            }
            continue;
        }
        if !matches!(kind, Some(fastctx_types::layout::Kind::Guest(_) | fastctx_types::layout::Kind::Visiting { .. })) {
            continue;
        }
        match empty(&node.world, &node.job_files, &directory, now, days) {
            Ok(false) => {}
            Ok(true) => node.log.line(format_args!(
                "emptied the scratch of guest room {name}: its guest ran nothing here for {} days",
                days
            )),
            Err(error) => node.log.line(format_args!("emptying the scratch of guest room {name}: {error}")),
        }
    }
    Ok(())
}

/// Where an emptied scratch waits to be deleted, inside its room: moved
/// there at once, so a command the guest starts meanwhile gets a new one.
const EMPTIED: &str = "scratch.emptied";

fn empty(world: &WorldDir, files: &Files, directory: &Path, now: Timestamp, days: u32) -> io::Result<bool> {
    let emptied = directory.join(EMPTIED);
    if fs::exists(&emptied)? {
        let Ok(_claimed) = files.collect(vec![emptied.clone()]) else { return Ok(false) };
        // Left by a pass that stopped before deleting it.
        delete_owned(&emptied)?;
    }
    if days == 0 {
        return Ok(false);
    }
    let scratch = directory.join("scratch");
    if !fs::is_dir(&scratch) || fastctx_platform::owned_directory::is_link(&fs::symlink_metadata(&scratch)?) {
        return Ok(false);
    }
    {
        // A scan may read thousands of old records. New commands must be
        // free to start throughout it. The lease cannot turn exclusive
        // after a concurrent launch, even one that has already finished.
        let Some(room) = files.hold(directory) else { return Ok(false) };
        let keep = jiff::SignedDuration::from_hours(i64::from(days) * 24);
        if guest_active(directory, now, keep)?
            || crate::job_index::running(world)?.iter().any(|(_, path)| path.starts_with(directory))
        {
            return Ok(false);
        }
        let Ok(_claimed) = room.collect() else { return Ok(false) };
        if recent_change(directory, now, keep)? {
            return Ok(false);
        }
        fs::rename(&scratch, &emptied)?;
    }
    delete_owned(&emptied)?;
    Ok(true)
}

fn delete_owned(path: &Path) -> io::Result<()> {
    if fastctx_platform::owned_directory::is_link(&fs::symlink_metadata(path)?) {
        return fs::remove_file(path);
    }
    fastctx_platform::owned_directory::delete(path)
}

fn recent_change(directory: &Path, now: Timestamp, keep: jiff::SignedDuration) -> io::Result<bool> {
    let touched = Timestamp::try_from(fs::metadata(directory)?.modified()?).map_err(io::Error::other)?;
    Ok(now.duration_since(touched) < keep)
}

/// An active or unreadable record is enough to leave the whole room alone.
fn guest_active(directory: &Path, now: Timestamp, keep: jiff::SignedDuration) -> io::Result<bool> {
    if recent_change(directory, now, keep)? {
        return Ok(true);
    }
    let entries = match fs::read_dir(directory.join("jobs")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        match record::read(&path) {
            Ok(job) => {
                if job.end.is_none_or(|end| now.duration_since(end.at.max(job.started_at)) < keep) {
                    return Ok(true);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Ok(true),
        }
    }
    Ok(false)
}
