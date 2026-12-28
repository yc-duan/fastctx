//! A project's description: the agents working in it keep one coherent
//! account of the project as it stands, as part of its record. Each computer
//! keeping the project has it in `description.md` beside the ledger; `edit`
//! and `write` on that file write the record's next version, merged with one
//! written meanwhile, and the file is written again from the record whenever
//! it is read for a session. A computer given only the project's index
//! keeps no such file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use fastctx_types::project::{DESCRIPTION_FILE, MAX_DESCRIPTION_BYTES, Record};
use fastctx_types::write::{ChangeKind, FileChange, WriteOp, WriteOutcome, WriteResult};
use fastctx_types::{JobId, TownName, ipc::Failure};

use crate::Node;
use crate::town::caller::Caller;

/// How long a write keeps merging with versions written meanwhile.
const MERGING: std::time::Duration = std::time::Duration::from_secs(55);

fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}

/// Where this computer keeps the description of `town`.
pub(crate) fn path(world: &fastctx_types::layout::WorldDir, town: &TownName) -> PathBuf {
    world.town(town).path().join(DESCRIPTION_FILE)
}

/// Of each description file, the project it was last written for, by when
/// that project was opened, and the version of its record: a version read
/// before a newer one was written does not put the older text back, and a
/// project opened again under the same name starts over.
type Written = HashMap<PathBuf, (jiff::Timestamp, u32)>;
static WRITTEN: LazyLock<fastctx_platform::sync::Mutex<Written>> = LazyLock::new(Default::default);

// Serialize publication, intake and removal only for the affected working copy.
pub(super) static PUBLICATIONS: LazyLock<crate::record_gates::Gates> =
    LazyLock::new(|| crate::record_gates::Gates::new(fastctx_platform::doing::Rank::RECORDS, "project description"));

/// Writes the description file of `town` from `record`, of the project
/// opened as `opened` says, when it says otherwise; written empty for a
/// record without one, so that it can be written.
pub(crate) fn keep_copy(
    world: &fastctx_types::layout::WorldDir,
    town: &TownName,
    record: &Record,
    opened: &fastctx_types::project::Stamp,
) -> std::io::Result<Vec<PathBuf>> {
    publish(world, town, (opened.at, record.version), &record.description)
}

/// Writes the description file of `town` as `version` of the record of the
/// project opened at `opened` says, unless a later version of that project
/// was written already; only while this computer keeps that very project,
/// judged again as it is written. Where what stood there was kept aside,
/// never written over: what an earlier release's user left, or a program's
/// save just before.
fn publish(
    world: &fastctx_types::layout::WorldDir,
    town: &TownName,
    (opened, version): (jiff::Timestamp, u32),
    text: &str,
) -> std::io::Result<Vec<PathBuf>> {
    let file = path(world, town);
    let gate = PUBLICATIONS.get(&file);
    let _publication = gate.lock();
    if !kept_here(world, town) {
        return Ok(Vec::new());
    }
    let last = WRITTEN.lock().get(&file).copied();
    if last == Some((opened, version)) && super::description_intake::published(&file, opened, version, text) {
        return Ok(Vec::new());
    }
    // Read of a project since gone from here, another now kept under its
    // name: not put where that one is kept.
    if super::read::current(world, town)?.is_none_or(|(_, kept)| kept.at != opened) {
        return Ok(Vec::new());
    }
    // A later version of the same project was written already: an older
    // one read before it is not put back, though the file be gone meanwhile.
    if last.is_some_and(|last| last.0 == opened && last.1 > version) {
        return Ok(Vec::new());
    }
    // What another program wrote there and is not taken in yet is not
    // written over: it is taken in first (`description_intake`).
    let mut kept = Vec::new();
    let Some(current) = super::description_intake::before_publish(world, &file, text, &mut kept)? else {
        return Ok(kept);
    };
    kept.extend(super::description_intake::write(world, &file, opened, version, text, &current)?);
    WRITTEN.lock().insert(file, (opened, version));
    Ok(kept)
}

/// Writes the description file of `town` from its record kept here, over
/// what another program wrote there and was just kept aside, not taken in
/// (`description_intake`): only while the file still holds `read`, what was
/// kept; a later save is taken in at the next look instead.
pub(super) fn put_back(
    world: &fastctx_types::layout::WorldDir,
    town: &TownName,
    read: &[u8],
) -> std::io::Result<Option<PathBuf>> {
    let file = path(world, town);
    let gate = PUBLICATIONS.get(&file);
    let _publication = gate.lock();
    if !kept_here(world, town) {
        return Ok(None);
    }
    match fastctx_platform::disk::read(&file) {
        Ok(now) if now != read => return Ok(None),
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let Some((record, opened)) = super::read::current(world, town)? else { return Ok(None) };
    let kept = super::description_intake::write(world, &file, opened.at, record.version, &record.description, read)?;
    WRITTEN.lock().insert(file, (opened.at, record.version));
    Ok(kept)
}

/// Removes the description file of `town` from a computer that does not
/// keep the project's records, judged again as it is removed: one an
/// earlier release wrote there from the project's index would be read as
/// current. Only the World's own: in a project directory this computer
/// knows the project by, not a link, as to a folder of the user's, and a
/// file, not a link; where whether the records are kept cannot be told,
/// nothing is removed.
fn let_go(world: &fastctx_types::layout::WorldDir, town: &TownName) -> std::io::Result<()> {
    let file = path(world, town);
    let gate = PUBLICATIONS.get(&file);
    let _publication = gate.lock();
    match fastctx_platform::disk::metadata(world.town(town).ledger().join("project")) {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let real = |path: &Path, dir: bool| {
        fastctx_platform::disk::symlink_metadata(path)
            .is_ok_and(|kind| !kind.file_type().is_symlink() && if dir { kind.is_dir() } else { kind.is_file() })
    };
    if !real(world.town(town).path(), true)
        || !real(&file, false)
        || crate::ledger::names::place(world, town)?.is_none()
    {
        return Ok(());
    }
    WRITTEN.lock().remove(&file);
    super::description_intake::forget(&file);
    remove_file(&file)
}

/// Removes the description file of `town` as the project's records go from
/// this computer, once they are gone: a write of it judged before then
/// ends before it is removed, and one after writes nothing.
pub(crate) fn forget(world: &fastctx_types::layout::WorldDir, town: &TownName) -> std::io::Result<()> {
    let file = path(world, town);
    let gate = PUBLICATIONS.get(&file);
    let _publication = gate.lock();
    WRITTEN.lock().remove(&file);
    super::description_intake::forget(&file);
    remove_file(&file)
}

fn remove_file(file: &Path) -> std::io::Result<()> {
    match fastctx_platform::disk::remove_file(file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

/// Writes each project's description file again from its record, and
/// removes those of projects this computer does not keep, off the runtime,
/// as the node starts: every project directory, as one an earlier release
/// left with its description beside an index alone is no project to
/// `WorldDir::towns`.
pub(crate) fn start(node: &Node) {
    let (world, log) = (node.world.clone(), node.log.clone());
    drop(fastctx_platform::task::spawn_blocking(move || {
        let towns = match fastctx_platform::disk::read_dir(world.path().join("towns")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                log.line(format_args!("listing the projects to keep their descriptions: {error}"));
                return;
            }
        };
        for entry in towns.flatten() {
            let Some(town) = entry.file_name().to_str().and_then(|name| TownName::try_from(name).ok()) else {
                continue;
            };
            match refreshed(&world, &town) {
                Ok(kept) => said_kept(&log, &town, &kept),
                Err(error) => log.line(format_args!("keeping the description of {town}: {error}")),
            }
        }
    }));
}

/// Logs where what stood in the description file of `town` was kept aside.
fn said_kept(log: &crate::log::Log, town: &TownName, kept: &[PathBuf]) {
    for kept in kept {
        log.line(format_args!(
            "the description of {town}: what stood in its file was not the record, and is kept at {}",
            kept.display()
        ));
    }
}

/// Whether this computer keeps the ledger of `town` itself: not only the
/// index an assisting host is given to tell a session of it.
pub(crate) fn kept_here(world: &fastctx_types::layout::WorldDir, town: &TownName) -> bool {
    fastctx_platform::disk::is_dir(world.town(town).ledger().join("project"))
}

/// Whether a session working for `acting` is told the description of
/// `town` here: it can work on this computer, and this computer keeps the
/// project. Any other is told a computer it works on that does
/// (`town::described`).
pub(crate) fn told_here(node: &Node, acting: &fastctx_types::access::Acting, town: &TownName) -> bool {
    node.works_here(acting).is_ok() && kept_here(&node.world, town)
}

/// Writes the description file of `town` again from the record kept here,
/// off the runtime, once its record changed here: a computer keeping the
/// project keeps its description beside it, for a session working there to
/// change it, whether or not any lives there. One given only the project's
/// index keeps no file of it.
pub(crate) fn refresh(node: &Node, town: &TownName) {
    let (world, town, log) = (node.world.clone(), town.clone(), node.log.clone());
    drop(fastctx_platform::task::spawn_blocking(move || match refreshed(&world, &town) {
        Ok(kept) => said_kept(&log, &town, &kept),
        Err(error) => log.line(format_args!("keeping the description of {town}: {error}")),
    }));
}

/// `refresh`, done before it returns.
pub(crate) async fn refresh_now(node: &Node, town: &TownName) -> std::io::Result<()> {
    let (world, name) = (node.world.clone(), town.clone());
    let kept = fastctx_platform::task::blocking(move || refreshed(&world, &name)).await?;
    said_kept(&node.log, town, &kept);
    Ok(())
}

fn refreshed(world: &fastctx_types::layout::WorldDir, town: &TownName) -> std::io::Result<Vec<PathBuf>> {
    if !kept_here(world, town) {
        return let_go(world, town).map(|()| Vec::new());
    }
    match super::read::current(world, town)? {
        Some((record, opened)) => keep_copy(world, town, &record, &opened),
        None => Ok(Vec::new()),
    }
}

/// The town whose description file `path` is, on this machine: by where it
/// is, whether or not the project's record is here, so that a write of one
/// whose record is not here yet is refused rather than written as a file.
fn locate(node: &Node, path: &Path) -> Result<Option<TownName>, Failure> {
    let path = fastctx_platform::local_path(path).map_err(failure)?;
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else { return Ok(None) };
    if !name.eq_ignore_ascii_case(DESCRIPTION_FILE) {
        return Ok(None);
    }
    let Some(parent) = path.parent() else { return Ok(None) };
    // A town's name is lowercase: a path that names it otherwise is its own
    // where the file system ignores case, as `path_key` tells.
    let Some(town) = parent.file_name().and_then(|name| TownName::try_from(name.to_str()?.to_lowercase()).ok()) else {
        return Ok(None);
    };
    // The directory as the file system tells it, through any link to it and
    // in whatever case it takes as the same: the place a session is told is
    // the World's own path. One there that cannot be told so is told by its
    // name; one not there is another where the project's is there, and else
    // the same only under the very name, in the same directory.
    let kept = node.world.town(&town).path().to_path_buf();
    let by_name = |a: &Path, b: &Path| crate::replicas::state::path_key(a) == crate::replicas::state::path_key(b);
    let same = match one_file(parent, &kept) {
        Some(same) => same,
        None => match (fastctx_platform::disk::is_there(parent), fastctx_platform::disk::is_there(&kept)) {
            (true, true) => by_name(parent, kept.as_path()),
            (true, false) | (false, true) => false,
            (false, false) => {
                parent.file_name() == kept.file_name()
                    && parent
                        .parent()
                        .zip(kept.parent())
                        .is_some_and(|(a, b)| one_file(a, b).unwrap_or_else(|| by_name(a, b)))
            }
        },
    };
    if !same {
        return Ok(None);
    }
    // Named otherwise in case, it is the file where the file system takes it
    // as that: as it is one with the description, through a link too, or as
    // the directory takes names in any case, which tells it where the
    // description is written anew as it is looked at.
    if name != DESCRIPTION_FILE && !one_file(&path, &kept.join(DESCRIPTION_FILE)).unwrap_or(false) && !case_blind(&kept)
    {
        return Ok(None);
    }
    Ok(Some(town))
}

/// Whether the project directory `dir` takes names in any case: as an entry
/// of it that stays while its description is written anew, its ledger or its
/// record of where it is kept, is the same one named in capitals. Where none
/// is there to tell by, it is taken as telling case apart.
fn case_blind(dir: &Path) -> bool {
    ["ledger", "project.json"]
        .into_iter()
        .any(|name| one_file(&dir.join(name), &dir.join(name.to_uppercase())) == Some(true))
}

/// Whether `a` and `b` are one file or directory, where both are there, as
/// the file system identifies each (`disk::identity`): a folder that tells
/// case apart, as one shared from Linux, holds two entries named alike, and
/// a server's name written in another case is the same server.
fn one_file(a: &Path, b: &Path) -> Option<bool> {
    Some(fastctx_platform::disk::identity(a).ok()? == fastctx_platform::disk::identity(b).ok()?)
}

/// An `edit` or `write` of a project's description file, as the next version
/// of its record; none when the write is of another file.
pub(crate) async fn intercept(
    node: &Arc<Node>,
    caller: &Caller,
    operation: &WriteOp,
    job: Option<&JobId>,
    town: Option<&TownName>,
) -> Result<Option<WriteOutcome>, Failure> {
    let paths = fastctx_hands::write::touched_paths(operation).map_err(failure)?;
    // A patch writes the file itself, as any program may; what it wrote is
    // taken in as the record's next version (`description_intake`).
    if matches!(operation, WriteOp::ApplyPatch(_)) {
        return Ok(None);
    }
    let Some(path) = paths.first() else { return Ok(None) };
    let Some(project) = locate(node, path)? else { return Ok(None) };
    // What another program wrote into the file is taken in first.
    super::description_intake::take_in(node, &project, crate::replicas::intake::Answering::Nobody).await?;
    // Written as the caller, whose accounts must be of the project: this
    // machine's own standing in it is not theirs.
    super::access::check(node, &crate::around::acting_of(node, caller), &project)?;
    // Changed only where the project's records are kept.
    if !kept_here(&node.world, &project) {
        return Err(Failure::new(format!(
            "this computer does not keep the records of the project {project}; its description is changed on a \
             computer that keeps them"
        )));
    }
    let Some((latest, opened)) = read(node, &project).await? else {
        return Err(Failure::new(format!("no record of the project {project} is on this machine")));
    };
    let previous = latest.description.clone();
    if matches!(operation, WriteOp::Write(_))
        && !previous.is_empty()
        && let Caller::Resident(owner) = caller
    {
        let seen = crate::write::load_seen(&node.world.owner(&node.names(), owner).seen()).map_err(failure)?;
        let canonical = fastctx_hands::files::canonical_path(path).map_err(failure)?;
        match seen.get(&canonical).map(|seen| &seen.version) {
            Some(fastctx_types::files::SeenVersion::Full { sha256 })
                if fastctx_hands::files::content_hash(previous.as_bytes()) == *sha256 => {}
            Some(_) => {
                return Ok(Some(Err("the description changed since it was viewed; view it again before \
                     replacing it, or change part of it with edit"
                    .to_string()
                    .into())));
            }
            None => {
                return Ok(Some(Err("write replaces the whole description; view it with fastctx view before \
                     replacing it, or change part of it with edit"
                    .to_string()
                    .into())));
            }
        }
    }
    let proposed = String::from_utf8(
        fastctx_hands::write::candidate::prepare(operation, Some(previous.as_bytes())).map_err(failure)?,
    )
    .map_err(failure)?;
    let mut current = latest;
    let deadline = tokio::time::Instant::now() + MERGING;
    let (after, version) = loop {
        let text = if matches!(operation, WriteOp::Write(_)) {
            fastctx_net::plan_merge::try_merge(&previous, &current.description, &proposed).ok_or_else(|| {
                failure("the description changed elsewhere and this write conflicts with it; view it again")
            })?
        } else {
            String::from_utf8(
                fastctx_hands::write::candidate::prepare(operation, Some(current.description.as_bytes()))
                    .map_err(failure)?,
            )
            .map_err(failure)?
        };
        if text.len() > MAX_DESCRIPTION_BYTES {
            return Ok(Some(Err(format!(
                "the description would be {} bytes; a project's description holds at most {MAX_DESCRIPTION_BYTES}",
                text.len()
            )
            .into())));
        }
        let next = Record {
            version: current.version + 1,
            description: text.clone(),
            by: caller.writer(),
            on: Some(node.machine()),
            at: jiff::Timestamp::now(),
            ..current.clone()
        };
        match super::project::write(node, &project, &next, caller).await {
            Ok(()) => break (text, next.version),
            Err(error) if error.message.contains("already") && tokio::time::Instant::now() < deadline => {
                current = read(node, &project)
                    .await?
                    .map(|(record, _)| record)
                    .ok_or_else(|| Failure::new(format!("the record of the project {project} is gone")))?;
            }
            Err(error) => return Err(error),
        }
    };
    let (world, name, text) = (node.world.clone(), project.clone(), after.clone());
    match fastctx_platform::task::blocking(move || publish(&world, &name, (opened.at, version), &text)).await {
        Ok(kept) => said_kept(&node.log, &project, &kept),
        Err(error) => node.log.line(format_args!("keeping the description of {project}: {error}")),
    }
    let note = format!("{} {}: saved", operation.tool(), path.display());
    let mut result = WriteResult {
        note_prefix: note.len(),
        text: note,
        changes: vec![FileChange {
            fact: None,
            path: path.clone(),
            kind: if previous.is_empty() { ChangeKind::Added } else { ChangeKind::Modified },
            before_hash: Some(fastctx_hands::files::content_hash(previous.as_bytes())),
            after_hash: Some(fastctx_hands::files::content_hash(after.as_bytes())),
            encoding: Some("utf-8".into()),
            encoding_selection: None,
        }],
        changed_since_seen: Vec::new(),
    };
    if let Caller::Resident(owner) = caller {
        result = crate::write::record::record(
            &node.world,
            &node.names(),
            owner,
            path,
            Some(previous.as_bytes()),
            after.as_bytes(),
            job,
            town,
            result,
        )
        .map_err(failure)?;
    }
    Ok(Some(Ok(result)))
}

/// The record of `town` as kept here, and when the project was opened.
pub(super) async fn read_record(
    node: &Arc<Node>,
    town: &TownName,
) -> Result<Option<(Record, fastctx_types::project::Stamp)>, Failure> {
    read(node, town).await
}

async fn read(node: &Arc<Node>, town: &TownName) -> Result<Option<(Record, fastctx_types::project::Stamp)>, Failure> {
    let (world, name) = (node.world.clone(), town.clone());
    fastctx_platform::task::spawn_blocking(move || super::read::current(&world, &name))
        .await
        .map_err(|error| Failure::new(format!("reading {town}'s ledger: {error}")))?
        .map_err(|error| Failure::new(format!("reading {town}'s ledger: {error}")))
}
