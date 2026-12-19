//! Locate the files involved in deleting one conversation. A directory
//! is evidence about files to retire, never about what the user can open.

use super::recordings::{Index, Recording};
use crate::Node;
use fastctx_platform::disk;
use fastctx_types::layout::Kind;
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

pub(super) use crate::retention::entries;

pub(super) fn tally(path: &Path) -> io::Result<u64> {
    let mut size = 0;
    fastctx_platform::disk_usage::visit(path, |_, _, bytes| size += bytes)?;
    Ok(size)
}

#[derive(Default)]
pub(super) struct Measured {
    pub local_bytes: u64,
    pub host_bytes: u64,
    pub host_files: Vec<PathBuf>,
    pub places: Vec<PathBuf>,
    pub sessions: Vec<String>,
    pub running: Vec<String>,
    pub unreadable_jobs: Vec<String>,
}

fn add(one: &mut Measured, path: PathBuf) -> io::Result<()> {
    if one.places.contains(&path) {
        return Ok(());
    }
    let metadata = match disk::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !metadata.is_dir() {
        return Ok(());
    }
    if !fastctx_platform::owned_directory::is_link(&metadata) {
        add_jobs(one, &path.join("jobs"))?;
        for legacy in entries(&path.join("legacy"))? {
            add_jobs(one, &legacy.join("jobs"))?;
        }
    }
    one.places.push(path);
    Ok(())
}

pub(super) fn conversation(node: &Node, name: &str) -> io::Result<Option<Measured>> {
    let Some(kind) = Kind::of(name) else { return Ok(None) };
    let mut one = Measured::default();
    let path = node.world.conversations().join(name);
    add(&mut one, path.clone())?;
    if !one.places.is_empty() {
        let directory = fastctx_types::layout::ConversationDir::at(&path);
        match disk::read(directory.aliases()) {
            Ok(bytes) => {
                let aliases: BTreeMap<PathBuf, PathBuf> = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
                for alias in aliases.into_keys() {
                    match disk::symlink_metadata(&alias) {
                        Ok(_) => one.places.push(alias),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e),
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    for parent in node.world.earlier().parents()? {
        add(&mut one, parent.join(name))?;
    }
    if one.places.is_empty() {
        return Ok(None);
    }
    if let Kind::Home(id) = kind {
        let mut index = Index::default();
        let directory = node.world.conversation(&id);
        let about = match crate::residents::read_about(&directory) {
            Ok(a) => Some(a),
            Err(e) if e.kind() == io::ErrorKind::NotFound => crate::forks::retained(&directory)?,
            Err(e) => return Err(e),
        };
        let Recording { sessions, exchanges, files, .. } = index.locate(node, &id, about.as_ref())?;
        one.sessions = sessions;
        one.places.extend(exchanges);
        one.host_files = files;
        for file in &one.host_files {
            one.host_bytes += tally(file)?;
        }
    }
    fastctx_platform::disk_usage::visit_many(one.places.iter().map(PathBuf::as_path), |_, _, bytes| {
        one.local_bytes += bytes
    })?;
    Ok(Some(one))
}

fn add_jobs(one: &mut Measured, jobs: &Path) -> io::Result<()> {
    for record in entries(jobs)? {
        if record.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let job = match fastctx_hands::run::record::read(&record) {
            Ok(job) => job,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                one.unreadable_jobs.push(format!(
                    "cannot determine whether a job is running from {}: {error}; its conversation cannot be deleted",
                    record.display()
                ));
                continue;
            }
            Err(error) => return Err(error),
        };
        if job.end.is_none() || fastctx_hands::run::program::in_use(&job)? {
            one.running.push(job.id.to_string());
        }
    }
    Ok(())
}
