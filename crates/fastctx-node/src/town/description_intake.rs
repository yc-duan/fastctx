//! What other programs write into a project's `description.md` is taken in as
//! the record's next version, as `write` on it would be, merged line by line
//! with a version written meanwhile (`design-3`, 收改动). The baseline is the
//! text this computer last wrote there, kept beside the file with the file's
//! length, time and number as it was written (`description.written`); never
//! a guess. A file written by another program and not yet taken in is not
//! written over: it is taken in first. A machine shared whole takes nothing
//! in, and writes the file from the record as before.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use fastctx_types::TownName;
use fastctx_types::ipc::Failure;
use fastctx_types::project::{MAX_DESCRIPTION_BYTES, Record};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Node;
use crate::replicas::intake::Answering;
use crate::town::caller::Caller;

/// What this computer last wrote into a project's description file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Written {
    /// When the project it was written for was opened, and the version of
    /// its record.
    opened: jiff::Timestamp,
    version: u32,
    sha256: String,
    len: u64,
    modified: Option<i128>,
    file: Option<String>,
}

fn written_path(file: &Path) -> PathBuf {
    file.with_extension("written")
}

fn base_path(file: &Path) -> PathBuf {
    file.with_extension("base")
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read_written(file: &Path) -> Option<Written> {
    serde_json::from_slice(&fastctx_platform::disk::read(written_path(file)).ok()?).ok()
}

/// The file's length, time and number as the filesystem has them now.
fn stamp(file: &Path) -> Option<(u64, Option<i128>, Option<String>)> {
    let opened = fastctx_platform::file_read::open(file).ok()?;
    let metadata = opened.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|since| i128::try_from(since.as_nanos()).ok());
    let number = fastctx_platform::file_read::snapshot(&opened, &metadata)
        .ok()
        .and_then(|snapshot| serde_json::to_string(&snapshot.identity()).ok());
    Some((metadata.len(), modified, number))
}

/// Notes that `text`, as `version` of the record of the project opened at
/// `opened`, was just written into `file` by this computer.
pub(super) fn wrote(file: &Path, opened: jiff::Timestamp, version: u32, text: &str) -> std::io::Result<()> {
    let (len, modified, number) = stamp(file).unwrap_or((text.len() as u64, None, None));
    let written = Written { opened, version, sha256: digest(text.as_bytes()), len, modified, file: number };
    fastctx_platform::publish(&base_path(file), text.as_bytes(), fastctx_platform::Permissions::Private)?;
    fastctx_platform::publish(
        &written_path(file),
        &serde_json::to_vec(&written).map_err(std::io::Error::other)?,
        fastctx_platform::Permissions::Private,
    )
}

/// Lets go of what was noted of `file`, gone with its project.
pub(super) fn forget(file: &Path) {
    let _ = fastctx_platform::disk::remove_file(written_path(file));
    let _ = fastctx_platform::disk::remove_file(base_path(file));
}

/// Whether `file` holds what this computer last wrote there, or nothing it
/// knows of having written: one written by another program and not taken
/// in yet is not written over.
pub(super) fn unchanged(file: &Path) -> bool {
    let Some(written) = read_written(file) else { return true };
    if stamp(file).is_some_and(|(len, modified, number)| {
        len == written.len && modified == written.modified && (written.file.is_none() || number == written.file)
    }) {
        return true;
    }
    match fastctx_platform::disk::read(file) {
        Ok(bytes) => digest(&bytes) == written.sha256,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Takes in what other programs wrote into the description files of the
/// projects kept here.
pub(crate) async fn take_in_all(node: &Arc<Node>, answering: Answering) {
    let towns = node.world.clone();
    let names = fastctx_platform::task::blocking(move || {
        let mut found = Vec::new();
        if let Ok(entries) = fastctx_platform::disk::read_dir(towns.path().join("towns")) {
            for entry in entries.flatten() {
                if let Some(town) = entry.file_name().to_str().and_then(|name| TownName::try_from(name).ok()) {
                    found.push(town);
                }
            }
        }
        Ok::<_, std::io::Error>(found)
    })
    .await
    .unwrap_or_default();
    for town in names {
        if let Err(failure) = take_in(node, &town, answering).await {
            node.log.line(format_args!("taking in the description of {town}: {}", failure.message));
        }
    }
}

/// Takes in what another program wrote into the description file of `town`.
pub(crate) async fn take_in(node: &Arc<Node>, town: &TownName, answering: Answering) -> Result<(), Failure> {
    let world = node.world.clone();
    if !super::description::kept_here(&world, town) {
        return Ok(());
    }
    let Some(place) = crate::ledger::names::place(&world, town).map_err(|error| Failure::new(error.to_string()))?
    else {
        return Ok(());
    };
    if crate::replicas::intake::shared_whole(node, &place.hub) {
        return Ok(());
    }
    let file = super::description::path(&world, town);
    let (looked, checked) = (file.clone(), file.clone());
    let found = fastctx_platform::task::blocking(move || -> std::io::Result<Option<(Written, String, Vec<u8>)>> {
        let Some(written) = read_written(&looked) else { return Ok(None) };
        if unchanged(&checked) {
            return Ok(None);
        }
        let Some(bytes) = crate::replicas::files::settled(&looked)? else { return Ok(None) };
        let base =
            String::from_utf8(fastctx_platform::disk::read(base_path(&looked))?).map_err(std::io::Error::other)?;
        Ok(Some((written, base, bytes)))
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))?;
    let Some((written, base, bytes)) = found else { return Ok(()) };
    let read = super::description::read_record(node, town).await?;
    let Some((latest, opened)) = read else { return Ok(()) };
    if opened.at != written.opened {
        return Ok(());
    }
    let told = |said: String| {
        let line = format!("{}: {said}", file.display());
        node.log.line(format_args!("{line}"));
        node.replicas.told.push_project(town, line);
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        let kept = keep_aside(node, &file, &bytes).await?;
        put_back(node, town).await?;
        told(format!(
            "not taken: it is not UTF-8 text; what was written is kept at {}, and the file holds version {} again",
            kept.display(),
            latest.version
        ));
        return Ok(());
    };
    let proposed = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
    if proposed.len() > MAX_DESCRIPTION_BYTES {
        let kept = keep_aside(node, &file, &bytes).await?;
        put_back(node, town).await?;
        told(format!(
            "not taken: it is {} bytes, and a project's description holds at most {MAX_DESCRIPTION_BYTES}; what was \
             written is kept at {}, and the file holds version {} again",
            proposed.len(),
            kept.display(),
            latest.version
        ));
        return Ok(());
    }
    let mut current = latest;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(55);
    let (after, version, merged) = loop {
        let merged = fastctx_net::plan_merge::try_merge(&base, &current.description, &proposed);
        let (text, merged) = match merged {
            Some(text) => {
                let merged = text != proposed;
                (text, merged)
            }
            // No one waits to be told to do it again: what was written is
            // the latest version, the one before kept among the versions.
            None if answering == Answering::Nobody => (proposed.clone(), false),
            None => {
                let kept = keep_aside(node, &file, &bytes).await?;
                put_back(node, town).await?;
                told(format!(
                    "not taken: version {} was written meanwhile and changes the same lines; what was written is \
                     kept at {}, and the file holds version {} again: make the change again on it",
                    current.version,
                    kept.display(),
                    current.version
                ));
                return Ok(());
            }
        };
        if text == current.description {
            break (text, current.version, merged);
        }
        let next = Record {
            version: current.version + 1,
            description: text.clone(),
            by: Caller::User.writer(),
            on: Some(node.machine()),
            at: jiff::Timestamp::now(),
            ..current.clone()
        };
        match super::project::write(node, town, &next).await {
            Ok(()) => break (text, next.version, merged),
            Err(error) if error.message.contains("already") && tokio::time::Instant::now() < deadline => {
                current = super::description::read_record(node, town)
                    .await?
                    .map(|(record, _)| record)
                    .ok_or_else(|| Failure::new(format!("the record of the project {town} is gone")))?;
            }
            Err(error) => return Err(error),
        }
    };
    // The file holds what was taken in, where it still holds what was read.
    let (target, read_bytes, kept) = (file.clone(), bytes.clone(), after.clone());
    fastctx_platform::task::blocking(move || -> std::io::Result<()> {
        match crate::replicas::files::settled(&target)? {
            Some(now) if now == read_bytes => {}
            _ => return Ok(()),
        }
        if read_bytes != kept.as_bytes() {
            fastctx_platform::publish(&target, kept.as_bytes(), fastctx_platform::Permissions::Private)?;
        }
        wrote(&target, opened.at, version, &kept)
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))?;
    told(if merged {
        format!("written by another program and merged with what was written meanwhile; taken in as version {version}")
    } else {
        format!("written by another program; taken in as version {version}")
    });
    Ok(())
}

/// Writes the latest version into the description file of `town` again.
async fn put_back(node: &Arc<Node>, town: &TownName) -> Result<(), Failure> {
    let (world, town) = (node.world.clone(), town.clone());
    fastctx_platform::task::blocking(move || super::description::put_back(&world, &town))
        .await
        .map_err(|error| Failure::new(error.to_string()))
}

async fn keep_aside(node: &Arc<Node>, file: &Path, bytes: &[u8]) -> Result<PathBuf, Failure> {
    let (world, id, path, bytes) = (node.world.clone(), file.display().to_string(), file.to_path_buf(), bytes.to_vec());
    fastctx_platform::task::blocking(move || crate::replicas::intake::keep_aside(&world, &id, &path, &bytes))
        .await
        .map_err(|error| Failure::new(error.to_string()))
}
