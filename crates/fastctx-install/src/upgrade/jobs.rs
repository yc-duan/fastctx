use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Plan;

#[derive(Deserialize, Serialize)]
pub(super) struct Metadata {
    pub schema_version: u32,
    pub command: String,
    pub cwd: String,
    pub started_at: String,
    #[serde(default)]
    started_at_unix_nanos: u64,
    pub supervisor: Supervisor,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Supervisor {
    pid: u32,
    started: String,
}

pub(super) fn name(directory: &Path) -> Option<&str> {
    directory.file_name()?.to_str().filter(|name| {
        name.len() == 8
            && name.starts_with("j-")
            && name[2..].bytes().all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase())
    })
}

pub(super) fn metadata(directory: &Path) -> std::io::Result<Option<Metadata>> {
    use std::io::{Error, ErrorKind, Read};
    let path = directory.join("meta.json");
    super::files::check_path(&path)?;
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Ok(m) if !m.is_file() => return Err(Error::other("job metadata is not a regular file")),
        Err(e) => return Err(e),
        _ => {}
    }
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 4 << 20 {
        return Err(Error::other("unrecognized job metadata"));
    }
    let record: Metadata =
        serde_json::from_reader(std::io::BufReader::new(file.take(4 << 20))).map_err(Error::other)?;
    if !(1..=3).contains(&record.schema_version) || record.supervisor.pid == 0 || record.supervisor.started.is_empty() {
        return Err(Error::other("unsupported job metadata"));
    }
    Ok(Some(record))
}

pub(super) fn inspect(root: &Path, plan: &mut Plan) {
    for directory in super::entries(&root.join("jobs"), plan) {
        // Names alone do not establish ownership. Unfinished reservations
        // and unrelated files must remain at their original paths.
        if name(&directory).is_none()
            || !std::fs::symlink_metadata(&directory).is_ok_and(|m| m.is_dir() && !crate::disk::is_link(&m))
        {
            continue;
        }
        let metadata = match metadata(&directory) {
            Ok(Some(record)) => record,
            Ok(None) => continue,
            Err(e) => {
                plan.leave(&directory, format!("job left in place: {e}"));
                continue;
            }
        };
        match alive(&metadata.supervisor) {
            Ok(true) => {
                plan.active(
                    &directory,
                    format!(
                        "user job supervisor PID {} is still running; no process was stopped",
                        metadata.supervisor.pid
                    ),
                );
            }
            Err(error) => {
                plan.active(&directory, format!("cannot determine supervisor lifetime: {error}; preserved"));
            }
            Ok(false) => {
                if plan.quiet(&directory, false) && plan.unused(&directory, true) {
                    plan.archive(
                        &directory,
                        "jobs",
                        "ended job: records, output and user additions retained unchanged",
                    );
                }
            }
        }
    }
    plan.empty_after(&root.join("jobs"));
}

pub(super) fn alive(supervisor: &Supervisor) -> std::io::Result<bool> {
    Ok(super::processes::legacy_token(supervisor.pid)?.as_deref() == Some(supervisor.started.as_str()))
}
