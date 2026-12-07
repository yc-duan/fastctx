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

/// The longest description file read to be taken in: a longer one is no
/// description, and stays as it is.
const READ_MOST: u64 = 64 * 1024 * 1024;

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

/// What this computer is about to write into a project's description file,
/// kept before it writes (`design-3`, 3.2.12): a stop between the write and
/// what is noted after it finds the file holding this, which is this
/// computer's own writing, not an edit to take in on an older baseline.
#[derive(Serialize, Deserialize)]
struct Intended {
    opened: jiff::Timestamp,
    version: u32,
    sha256: String,
}

fn written_path(file: &Path) -> PathBuf {
    file.with_extension("written")
}

fn intended_path(file: &Path) -> PathBuf {
    file.with_extension("intended")
}

fn read_intended(file: &Path) -> Option<Intended> {
    serde_json::from_slice(&fastctx_platform::disk::read(intended_path(file)).ok()?).ok()
}

/// Notes that `text`, as `version` of the record of the project opened at
/// `opened`, is about to be written into `file`.
pub(super) fn intend(file: &Path, opened: jiff::Timestamp, version: u32, text: &str) -> std::io::Result<()> {
    let intended = Intended { opened, version, sha256: digest(text.as_bytes()) };
    fastctx_platform::publish(
        &intended_path(file),
        &serde_json::to_vec(&intended).map_err(std::io::Error::other)?,
        fastctx_platform::Permissions::Private,
    )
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

/// Writes `text` into `file` whole as `version` of the record of the project
/// opened at `opened`, noted by the new file as it was before it moved into
/// place. What it displaced, where that was not what stood there when it was
/// looked at, a program's save just before, is kept aside: where.
pub(super) fn write(
    world: &fastctx_types::layout::WorldDir,
    file: &Path,
    opened: jiff::Timestamp,
    version: u32,
    text: &str,
) -> std::io::Result<Option<PathBuf>> {
    let current = match fastctx_platform::disk::read(file) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    intend(file, opened, version, text)?;
    if current.as_deref() == Some(text.as_bytes()) {
        wrote(file, opened, version, text, None)?;
        return Ok(None);
    }
    let noted = fastctx_platform::publish_noted(file, text.as_bytes(), fastctx_platform::Permissions::Private)?;
    let raced = match &noted.displaced {
        Some(displaced) => {
            let bytes = fastctx_platform::disk::read(displaced)?;
            fastctx_platform::disk::remove_file(displaced)?;
            (Some(&bytes) != current.as_ref() && bytes != text.as_bytes()).then_some(bytes)
        }
        None => None,
    };
    let stamp = noted.identity.as_ref().and_then(|identity| serde_json::to_string(identity).ok());
    let modified = noted
        .modified
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|since| i128::try_from(since.as_nanos()).ok());
    wrote(file, opened, version, text, Some((noted.len, modified, stamp)))?;
    match raced {
        Some(bytes) => crate::replicas::intake::keep_aside(world, &file.display().to_string(), file, &bytes).map(Some),
        None => Ok(None),
    }
}

/// Before this release first writes `file`, what stands there and is not
/// `text` was written by an earlier one's user or program, not taken in:
/// kept aside rather than written over (`design-3`, 3.2.3). Where.
pub(super) fn kept_before_first(
    world: &fastctx_types::layout::WorldDir,
    file: &Path,
    text: &str,
) -> std::io::Result<Option<PathBuf>> {
    if read_written(file).is_some() {
        return Ok(None);
    }
    match fastctx_platform::disk::read(file) {
        Ok(bytes) if bytes != text.as_bytes() && !bytes.is_empty() => {
            crate::replicas::intake::keep_aside(world, &file.display().to_string(), file, &bytes).map(Some)
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(None),
    }
}

/// Notes that `text`, as `version` of the record of the project opened at
/// `opened`, was just written into `file` by this computer: by `noted`, the
/// file's length, time and number as it was written, else as it is now.
pub(super) fn wrote(
    file: &Path,
    opened: jiff::Timestamp,
    version: u32,
    text: &str,
    noted: Option<(u64, Option<i128>, Option<String>)>,
) -> std::io::Result<()> {
    let (len, modified, number) = noted.or_else(|| stamp(file)).unwrap_or((text.len() as u64, None, None));
    let written = Written { opened, version, sha256: digest(text.as_bytes()), len, modified, file: number };
    fastctx_platform::publish(&base_path(file), text.as_bytes(), fastctx_platform::Permissions::Private)?;
    fastctx_platform::publish(
        &written_path(file),
        &serde_json::to_vec(&written).map_err(std::io::Error::other)?,
        fastctx_platform::Permissions::Private,
    )?;
    match fastctx_platform::disk::remove_file(intended_path(file)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Lets go of what was noted of `file`, gone with its project.
pub(super) fn forget(file: &Path) {
    let _ = fastctx_platform::disk::remove_file(written_path(file));
    let _ = fastctx_platform::disk::remove_file(base_path(file));
    let _ = fastctx_platform::disk::remove_file(intended_path(file));
}

/// Whether `file` holds what this computer was about to write there when it
/// last stopped; noted then as written.
fn adopted(file: &Path) -> std::io::Result<bool> {
    let Some(intended) = read_intended(file) else { return Ok(false) };
    let bytes = match fastctx_platform::disk::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if digest(&bytes) != intended.sha256 {
        return Ok(false);
    }
    let text = String::from_utf8(bytes).map_err(std::io::Error::other)?;
    wrote(file, intended.opened, intended.version, &text, None)?;
    Ok(true)
}

/// Whether `file` holds what this computer last wrote there, or nothing it
/// knows of having written: one written by another program and not taken
/// in yet is not written over.
pub(super) fn unchanged(file: &Path) -> bool {
    if adopted(file).unwrap_or(false) {
        return true;
    }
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
    let file = super::description::path(&world, town);
    let told = |said: String| {
        let line = format!("{}: {said}", file.display());
        node.log.line(format_args!("{line}"));
        node.replicas.told.push_project(town, line);
    };
    // A machine shared whole takes nothing in: what another program wrote is
    // kept aside and the record written back, as before.
    if crate::replicas::intake::shared_whole(node, &place.hub) {
        let (looked, world, name) = (file.clone(), world.clone(), town.clone());
        let kept = fastctx_platform::task::blocking(move || -> std::io::Result<Option<PathBuf>> {
            if unchanged(&looked) {
                return Ok(None);
            }
            let Some(bytes) = crate::replicas::files::settled(&looked, READ_MOST)? else { return Ok(None) };
            let kept = crate::replicas::intake::keep_aside(&world, &looked.display().to_string(), &looked, &bytes)?;
            super::description::put_back(&world, &name, &bytes)?;
            Ok(Some(kept))
        })
        .await
        .map_err(|error| Failure::new(error.to_string()))?;
        if let Some(kept) = kept {
            told(format!(
                "not taken: this computer is shared whole, and its owner's records are written only by Fastctx's own \
                 tools here; what was written is kept at {}, and the file holds the record again",
                kept.display()
            ));
        }
        return Ok(());
    }
    let (looked, checked) = (file.clone(), file.clone());
    let found = fastctx_platform::task::blocking(move || -> std::io::Result<Option<(Written, String, Vec<u8>)>> {
        let Some(written) = read_written(&looked) else { return Ok(None) };
        if unchanged(&checked) {
            return Ok(None);
        }
        let Some(bytes) = crate::replicas::files::settled(&looked, READ_MOST)? else { return Ok(None) };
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
    let Ok(text) = std::str::from_utf8(&bytes) else {
        let kept = keep_aside(node, &file, &bytes).await?;
        put_back(node, town, &bytes).await?;
        told(format!(
            "not taken: it is not UTF-8 text; what was written is kept at {}, and the file holds version {} again",
            kept.display(),
            latest.version
        ));
        return Ok(());
    };
    let proposed = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
    let too_long = |length: usize| {
        format!("it is {length} bytes, and a project's description holds at most {MAX_DESCRIPTION_BYTES}")
    };
    if proposed.len() > MAX_DESCRIPTION_BYTES {
        let kept = keep_aside(node, &file, &bytes).await?;
        put_back(node, town, &bytes).await?;
        told(format!(
            "not taken: {}; what was written is kept at {}, and the file holds version {} again",
            too_long(proposed.len()),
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
                put_back(node, town, &bytes).await?;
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
        // Merged with what came meanwhile, it may outgrow what a description
        // holds: kept aside then, as one too long when written.
        if text.len() > MAX_DESCRIPTION_BYTES {
            let kept = keep_aside(node, &file, &bytes).await?;
            put_back(node, town, &bytes).await?;
            told(format!(
                "not taken: merged with version {}, {}; what was written is kept at {}, and the file holds version {} again",
                current.version,
                too_long(text.len()),
                kept.display(),
                current.version
            ));
            return Ok(());
        }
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
                let (record, now) = super::description::read_record(node, town)
                    .await?
                    .ok_or_else(|| Failure::new(format!("the record of the project {town} is gone")))?;
                // The project opened anew under the name meanwhile: what was
                // read was written for the one before, and goes into no other.
                if now.at != written.opened {
                    let kept = keep_aside(node, &file, &bytes).await?;
                    told(format!(
                        "not taken: the project was made anew under its name meanwhile; what was written is kept at {}",
                        kept.display()
                    ));
                    return Ok(());
                }
                current = record;
            }
            Err(error) => return Err(error),
        }
    };
    // The file holds what was taken in, where it still holds what was read.
    let (world, target, read_bytes, kept) = (node.world.clone(), file.clone(), bytes.clone(), after.clone());
    let raced = fastctx_platform::task::blocking(move || -> std::io::Result<Option<PathBuf>> {
        match crate::replicas::files::settled(&target, READ_MOST)? {
            Some(now) if now == read_bytes => {}
            _ => return Ok(None),
        }
        if read_bytes == kept.as_bytes() {
            wrote(&target, opened.at, version, &kept, None)?;
            return Ok(None);
        }
        write(&world, &target, opened.at, version, &kept)
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))?;
    if let Some(raced) = raced {
        told(format!(
            "saved by another program just as version {version} was written over it; what was saved is kept at {}",
            raced.display()
        ));
    }
    told(if merged {
        format!("written by another program and merged with what was written meanwhile; taken in as version {version}")
    } else {
        format!("written by another program; taken in as version {version}")
    });
    Ok(())
}

/// Writes the latest version into the description file of `town` again,
/// where it still holds `read`, what was kept aside.
async fn put_back(node: &Arc<Node>, town: &TownName, read: &[u8]) -> Result<(), Failure> {
    let (world, name, read) = (node.world.clone(), town.clone(), read.to_vec());
    let raced = fastctx_platform::task::blocking(move || super::description::put_back(&world, &name, &read))
        .await
        .map_err(|error| Failure::new(error.to_string()))?;
    if let Some(raced) = raced {
        let file = super::description::path(&node.world, town);
        let line = format!(
            "{}: saved by another program just as the record was written over it; what was saved is kept at {}",
            file.display(),
            raced.display()
        );
        node.log.line(format_args!("{line}"));
        node.replicas.told.push_project(town, line);
    }
    Ok(())
}

async fn keep_aside(node: &Arc<Node>, file: &Path, bytes: &[u8]) -> Result<PathBuf, Failure> {
    let (world, id, path, bytes) = (node.world.clone(), file.display().to_string(), file.to_path_buf(), bytes.to_vec());
    fastctx_platform::task::blocking(move || crate::replicas::intake::keep_aside(&world, &id, &path, &bytes))
        .await
        .map_err(|error| Failure::new(error.to_string()))
}
