//! Running jobs, recent completions and new registrations have separate
//! indexes. The file is always authoritative for the selected jobs.

mod catalog;

use catalog::{Candidate, Catalog};
use fastctx_hands::run::record;
use fastctx_platform::sync::Mutex;
use fastctx_types::layout::WorldDir;
use fastctx_types::run::JobRecord;
use jiff::Timestamp;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

const KEPT: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

#[derive(Default)]
struct Index {
    catalog: Mutex<Catalog>,
    loading: Mutex<()>,
}

static INDEXES: LazyLock<Mutex<HashMap<PathBuf, Arc<Index>>>> = LazyLock::new(Default::default);

fn of(world: &WorldDir) -> Arc<Index> {
    INDEXES.lock().entry(world.path().to_path_buf()).or_default().clone()
}

/// Do not wait for directory discovery while registering a launch.
pub(crate) fn started(world: &WorldDir, path: &Path) {
    of(world).catalog.lock().register(path);
}

/// Serialise only the initial discovery. Concurrent starts are already
/// in the live index and take precedence over the scan.
fn ready(world: &WorldDir) -> io::Result<Arc<Index>> {
    let index = of(world);
    if index.catalog.lock().ready {
        return Ok(index);
    }
    let loading = index.loading.lock();
    if !index.catalog.lock().ready {
        let since = Timestamp::now() - KEPT;
        for path in all_paths(world)? {
            let end = match record::read(&path) {
                Ok(job) => job.end.map(|end| end.at),
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                // Keep unreadable records as candidates. A failed listing
                // must not be taken for proof that no process is using them.
                Err(_) => None,
            };
            if end.is_none_or(|at| at >= since) {
                index.catalog.lock().seed(path, end);
            }
        }
        index.catalog.lock().ready = true;
    }
    drop(loading);
    Ok(index)
}

/// A snapshot of paths, not of job bodies. No file I/O takes place under
/// the lock. An observer of a previous registration cannot retire a new one.
pub(crate) struct Records {
    index: Arc<Index>,
    files: std::vec::IntoIter<Candidate>,
    include_ended: Option<Timestamp>,
}

impl Iterator for Records {
    type Item = io::Result<(JobRecord, PathBuf)>;

    fn next(&mut self) -> Option<Self::Item> {
        for file in &mut self.files {
            let record = match record::read(&file.path) {
                Ok(job) => job,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.index.catalog.lock().observe(&file, None);
                    continue;
                }
                Err(error) => return Some(Err(error)),
            };
            if let Some(end) = &record.end {
                self.index.catalog.lock().observe(&file, Some(end.at));
                if self.include_ended.is_none_or(|since| end.at < since) {
                    continue;
                }
            }
            return Some(Ok((record, file.path.to_path_buf())));
        }
        None
    }
}

/// The startup reconciler can examine a faulty record without losing the
/// remaining candidates. Any errors are retried on the next pass.
pub(crate) fn unfinished(world: &WorldDir) -> io::Result<Vec<PathBuf>> {
    Ok(ready(world)?.catalog.lock().live(None).into_iter().map(|file| file.path.to_path_buf()).collect())
}

pub(crate) fn running(world: &WorldDir) -> io::Result<Vec<(JobRecord, PathBuf)>> {
    active_in(world, None)?.collect()
}

pub(crate) fn active_in(world: &WorldDir, directories: Option<&[PathBuf]>) -> io::Result<Records> {
    let index = ready(world)?;
    let files = {
        let mut catalog = index.catalog.lock();
        catalog.expire(Timestamp::now() - KEPT);
        catalog.live(directories)
    };
    Ok(Records { index, files: files.into_iter(), include_ended: None })
}

/// Capture the last registration before scanning for the asset writer.
pub(crate) fn through(world: &WorldDir) -> u64 {
    of(world).catalog.lock().through
}

/// Return no snapshot if the reader fell behind the oldest retained
/// registration. It can restore from disk without relying on wall time.
pub(crate) fn additions(world: &WorldDir, after: u64) -> io::Result<Option<Records>> {
    let index = ready(world)?;
    let files = {
        let mut catalog = index.catalog.lock();
        catalog.expire(Timestamp::now() - KEPT);
        catalog.additions(after)
    };
    Ok(files.map(|files| Records { index, files: files.into_iter(), include_ended: Some(Timestamp::MIN) }))
}

/// Full recovery may reach beyond the in-memory day. Keep only paths in
/// memory, and read each script when it is about to be processed.
pub(crate) fn ended_since(
    world: &WorldDir,
    since: Timestamp,
    directories: Option<&[PathBuf]>,
) -> io::Result<impl Iterator<Item = io::Result<(JobRecord, PathBuf)>> + use<>> {
    let files = match directories {
        Some(paths) => {
            let mut files = Vec::new();
            for directory in paths {
                append(directory, &mut files)?;
            }
            files
        }
        None => all_paths(world)?,
    };
    Ok(files.into_iter().filter_map(move |path| match record::read(&path) {
        Ok(job) if job.end.as_ref().is_none_or(|end| end.at >= since) => Some(Ok((job, path))),
        Ok(_) => None,
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => Some(Err(error)),
    }))
}

fn all_paths(world: &WorldDir) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for parent in world.job_parents()? {
        for owner in entries(&parent)? {
            append(&owner.join("jobs"), &mut files)?;
        }
    }
    Ok(files)
}

fn append(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    files.extend(entries(directory)?.into_iter().filter(|path| path.extension().is_some_and(|ext| ext == "json")));
    Ok(())
}

fn entries(path: &Path) -> io::Result<Vec<PathBuf>> {
    match fastctx_platform::disk::read_dir(path) {
        Ok(entries) => entries.map(|entry| entry.map(|entry| entry.path())).collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}
