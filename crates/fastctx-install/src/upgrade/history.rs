//! Local, read-only access to 0.x jobs on either side of archival.
//! A selector includes the immutable start record, so a repeated short
//! job id cannot silently redirect a request after a move.

use super::{files, jobs, record};
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

mod local;
mod segments;

pub use local::{Preview, available, local_brief, local_job, local_list};

#[derive(Clone, Debug, Serialize)]
pub struct Job {
    pub id: String,
    pub selector: String,
    pub command: String,
    pub cwd: String,
    pub started_at: String,
    pub schema: u32,
    pub status: State,
    pub incomplete: bool,
    pub directory: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum State {
    Running,
    Exited { code: i32 },
    Killed,
    Interrupted,
    Unknown,
}

#[derive(Debug, Serialize)]
pub struct Inventory {
    pub jobs: Vec<Job>,
    pub problems: Vec<String>,
}

#[derive(Deserialize)]
struct End {
    exit_code: i32,
    termination: Option<String>,
    #[serde(default)]
    had_loss: bool,
}

fn file(path: &Path) -> io::Result<std::fs::File> {
    files::check_path(path)?;
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other("expected a regular file"));
    }
    fastctx_platform::file_read::open(path)
}

fn describe(dir: &Path, archived: bool) -> Result<Option<Job>> {
    let Some(name) = jobs::name(dir) else { return Ok(None) };
    let Some(meta) = jobs::metadata(dir)? else { return Ok(None) };
    let end = match file(&dir.join("exit.json")) {
        Ok(f) => Some(serde_json::from_reader::<_, End>(f.take(1 << 20))?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let id = files::hash(&serde_json::to_vec(&meta)?);
    let incomplete = end.as_ref().is_some_and(|e| e.had_loss)
        || dir.join("output-truncated.json").exists()
        || dir.join("capture-error.json").exists();
    let status = match end {
        Some(end) if end.termination.as_deref() == Some("killed") => State::Killed,
        Some(end) => State::Exited { code: end.exit_code },
        None if archived => State::Interrupted,
        None => match jobs::alive(&meta.supervisor) {
            Ok(true) => State::Running,
            Ok(false) => State::Interrupted,
            Err(_) => State::Unknown,
        },
    };
    Ok(Some(Job {
        id: name.into(),
        selector: format!("{}@{}", name, &id[..16]),
        command: meta.command,
        cwd: meta.cwd,
        started_at: meta.started_at,
        status,
        schema: meta.schema_version,
        incomplete,
        directory: dir.into(),
    }))
}

pub fn list(root: &Path) -> Result<Inventory> {
    collect(root, false)
}

fn collect(root: &Path, brief: bool) -> Result<Inventory> {
    let mut paths = files::entries(&root.join("jobs"))?;
    let live = paths.len();
    let mut problems = Vec::new();
    match record::job_paths(root, record::Jobs::All) {
        Ok(archived) => paths.extend(archived),
        Err(error) => problems.push(error.to_string()),
    }
    let mut found = Vec::new();
    let read = |chunk: &[(usize, PathBuf)]| {
        let mut rows = Vec::new();
        let mut errors = Vec::new();
        for (index, dir) in chunk {
            match describe(dir, *index >= live) {
                Ok(Some(mut job)) => {
                    if brief {
                        for field in [&mut job.command, &mut job.cwd, &mut job.started_at] {
                            if field.len() > 1024 {
                                field.truncate(field.floor_char_boundary(1024));
                                field.push('…');
                                field.shrink_to_fit();
                            }
                        }
                    }
                    rows.push(job);
                }
                Ok(None) => {}
                Err(e) => errors.push(format!("{}: {e}", dir.display())),
            }
        }
        (rows, errors)
    };
    let paths: Vec<_> = paths.into_iter().enumerate().collect();
    if paths.len() < 128 {
        let (jobs, issues) = read(&paths);
        found = jobs;
        problems.extend(issues);
    } else {
        // A large retained history is metadata-bound on Windows. A fixed
        // number of readers keeps the directory and handle cost bounded.
        std::thread::scope(|scope| -> Result<()> {
            let mut workers = Vec::new();
            for chunk in paths.chunks(paths.len().div_ceil(4)) {
                workers.push(std::thread::Builder::new().spawn_scoped(scope, move || read(chunk))?);
            }
            for worker in workers {
                let (jobs, issues) = worker.join().map_err(|_| anyhow::anyhow!("reading retained jobs stopped"))?;
                found.extend(jobs);
                problems.extend(issues);
            }
            Ok(())
        })?;
    }
    found.sort_unstable_by(|a, b| b.started_at.cmp(&a.started_at).then_with(|| a.selector.cmp(&b.selector)));
    found.dedup_by(|a, b| a.selector == b.selector);
    Ok(Inventory { jobs: found, problems })
}

pub fn find(root: &Path, selector: &str) -> Result<Job> {
    let id = selector.split_once('@').map_or(selector, |(id, _)| id);
    ensure!(jobs::name(Path::new(id)) == Some(id), "invalid 0.x job id");
    let mut found: Option<Job> = None;
    let mut consider = |path: &Path, archived| -> Result<()> {
        if let Some(job) = describe(path, archived)?
            && (job.id == selector || job.selector == selector)
        {
            if let Some(other) = &found {
                ensure!(
                    other.selector == job.selector,
                    "more than one job has this id; choose a full id from the list"
                );
            } else {
                found = Some(job);
            }
        }
        Ok(())
    };
    // A move can finish during the lookup. Check the live location
    // first, and only read archived start records with the same short id.
    consider(&root.join("jobs").join(id), false)?;
    for path in record::job_paths(root, record::Jobs::Named(id))? {
        consider(&path, true)?;
    }
    found.context("no matching 0.x job; list the retained jobs again")
}

impl Job {
    /// Never execute a stored command. Stream the log as recorded, including
    /// its original encoding, or reconstruct the retained segment lines.
    pub fn output(&self, to: &mut impl Write) -> Result<bool> {
        let current = describe(&self.directory, false)?.context("this job moved; list the jobs again")?;
        ensure!(current.selector == self.selector, "this job changed; list the jobs again");
        let mut partial = current.incomplete;
        if current.schema == 3 {
            let log = file(&self.directory.join("output.log")).context("reading the retained output.log")?;
            let length = log.metadata()?.len();
            ensure!(io::copy(&mut log.take(length), to)? == length, "output changed during reading");
        } else {
            partial |= segments::read(&self.directory, to)?;
        }
        Ok(partial || matches!(current.status, State::Running | State::Unknown | State::Interrupted))
    }

    pub fn save(&self, destination: &Path) -> Result<bool> {
        let mut temp = tempfile::NamedTempFile::new_in(destination.parent().context("no output folder")?)?;
        let partial = self.output(temp.as_file_mut())?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(destination)?;
        Ok(partial)
    }
}
