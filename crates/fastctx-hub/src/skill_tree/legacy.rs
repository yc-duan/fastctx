//! What a release before trees asks of skills. A skill kept as a tree that
//! fits what that release knows (`skill_tree::earlier_visible`) is read as
//! the skill it knows, put together from the tree; one that does not is not
//! there for it, and its name is taken. Writing one is refused in words that
//! release shows, never as a conflict it would answer by taking the newest
//! version and writing over it. The index it lists skills from is kept by
//! the hub: the skills kept as records, and those of the trees it may see.

use super::Skills;
use crate::Hub;
use crate::assets::skill_trees::{Files, Trees};
use fastctx_content::ObjectRef;
use fastctx_types::AccountName;
use fastctx_types::account_records::{Metadata, Record};
use fastctx_types::skill_files::{File, Reply, Request, Snapshot, path_key};
use fastctx_types::skill_tree::{self, FileRecord, Head, words};
use fastctx_types::skills::{self, Index, Listed, Skill};

/// Answers what a release before trees asks of a skill kept as a tree; none
/// for one kept as a record, which is answered as before.
pub(super) fn ask(at: &mut Skills<'_>, request: &Request) -> Result<Option<Reply>, String> {
    let Some(name) = request.name() else { return Ok(None) };
    let Some(trees) = at.trees()? else { return Ok(None) };
    let Some(head) = trees.named(name)? else { return Ok(None) };
    match request {
        Request::Read { .. } => {
            let skill = synthesized(&trees, &head)?;
            let metadata = skill.as_ref().map(|_| metadata_of(&head, false));
            Ok(Some(Reply::Read { snapshot: Box::new(Snapshot { metadata, skill }) }))
        }
        Request::ReadFile { path, .. } => {
            if head.retired || head.name != name {
                return Err(skills::words::missing(name));
            }
            let files = trees.files(&head.skill)?;
            let file = files.get(path).map(|(record, object)| file_of(&trees, record, object.as_ref())).transpose()?;
            Ok(Some(Reply::File { version: head.version, file }))
        }
        Request::Write { expected: None, .. } => Err(words::taken(&head.name)),
        Request::Write { .. } | Request::Edit { .. } | Request::Delete { .. } => Err(words::EARLIER_CLIENT.into()),
        _ => Ok(None),
    }
}

/// The record a release before trees reads for the skill `key`, where a
/// tree is kept by that name: the skill it knows, or a deletion where the
/// tree is not one it can show.
pub(crate) fn record_read(
    hub: &Hub,
    account: &AccountName,
    opened: jiff::Timestamp,
    key: &str,
) -> Result<Option<Record>, String> {
    let Some(trees) = Trees::of(&hub.assets, account, opened)? else { return Ok(None) };
    let Some(head) = trees.named(key)? else { return Ok(None) };
    Ok(Some(match synthesized(&trees, &head)? {
        Some(skill) => Record {
            metadata: metadata_of(&head, false),
            body: serde_json::to_value(skill).map_err(|error| error.to_string())?,
        },
        None => Record { metadata: metadata_of(&head, true), body: serde_json::Value::Null },
    }))
}

/// The trees a release before trees may list, each by its name and what it
/// says it is for: what an index that release writes may name besides the
/// skills kept as records.
pub(crate) fn listed_trees(hub: &Hub, account: &AccountName, opened: jiff::Timestamp) -> Result<Vec<Listed>, String> {
    let Some(trees) = Trees::of(&hub.assets, account, opened)? else { return Ok(Vec::new()) };
    Ok(trees
        .heads()?
        .into_iter()
        .filter(skill_tree::earlier_visible)
        .map(|head| Listed { name: head.name, description: head.description.trim().to_string() })
        .collect())
}

/// Why a release before trees may not write the skill record `key`: a tree
/// is kept by that name.
pub(crate) fn record_write_refused(
    hub: &Hub,
    account: &AccountName,
    opened: jiff::Timestamp,
    key: &str,
) -> Result<Option<String>, String> {
    let Some(trees) = Trees::of(&hub.assets, account, opened)? else { return Ok(None) };
    Ok(trees.named(key)?.map(|_| words::EARLIER_CLIENT.to_string()))
}

fn metadata_of(head: &Head, deleted: bool) -> Metadata {
    Metadata {
        kind: skills::KIND.into(),
        key: head.name.clone(),
        version: head.version,
        by: head.by.clone(),
        at: head.at,
        deleted,
    }
}

/// One file of a tree as a release before trees keeps it: its bytes inline.
fn file_of(trees: &Trees, record: &FileRecord, object: Option<&ObjectRef>) -> Result<File, String> {
    if record.dir {
        return Ok(File::folder(record.path.clone()));
    }
    let bytes = match object {
        Some(object) => trees.read(object)?,
        None => Vec::new(),
    };
    Ok(File::of(record.path.clone(), &bytes, record.executable))
}

/// The skill a release before trees knows, put together from the tree
/// `head` heads, where it fits that release; none where it does not.
fn synthesized(trees: &Trees, head: &Head) -> Result<Option<Skill>, String> {
    if !skill_tree::earlier_visible(head) {
        return Ok(None);
    }
    let files: Files = trees.files(&head.skill)?;
    let mut folder = Vec::with_capacity(files.len());
    for (record, object) in files.values() {
        folder.push(file_of(trees, record, object.as_ref())?);
    }
    folder.sort_by(|a, b| a.path.cmp(&b.path));
    let said = folder
        .iter()
        .find(|file| file.path == "SKILL.md")
        .and_then(|file| file.bytes().ok().flatten())
        .map(|bytes| skill_tree::said(&String::from_utf8_lossy(&bytes)).body)
        .unwrap_or_default();
    let instructions = if said.trim().is_empty() { head.description.clone() } else { said };
    Ok(Some(Skill {
        name: head.name.clone(),
        description: head.description.clone(),
        instructions,
        files: Some(folder),
    }))
}

/// Keeps the index a release before trees lists skills from as the skills
/// are now, written only where it changed; the failure logged.
pub(super) fn refresh(at: &mut Skills<'_>, trees: &Trees) {
    if let Err(error) = refreshed(at, trees, None, None) {
        at.hub.log.line(format_args!("keeping the skills' index of {}: {error}", at.account));
    }
}

/// The skill kept as the record `name` became a tree: the record is left as
/// a tombstone, the index as the skills are now.
pub(super) fn record_converted(at: &mut Skills<'_>, name: &str, metadata: &Metadata, trees: &Trees) {
    let tombstone = crate::skill_files::metadata(at.asker.0, skills::KIND, name, Some(metadata), true)
        .map(|metadata| Record { metadata, body: serde_json::Value::Null });
    let done = tombstone.and_then(|tombstone| refreshed(at, trees, Some(tombstone), None));
    if let Err(error) = done {
        at.hub.log.line(format_args!("leaving the skill record {name} of {} as it became a tree: {error}", at.account));
    }
}

/// The skill kept as the record `name` deleted for good.
pub(super) fn record_forgotten(
    at: &mut Skills<'_>,
    name: &str,
    metadata: &Metadata,
    trees: &Trees,
) -> Result<(), String> {
    let tombstone = Record {
        metadata: crate::skill_files::metadata(at.asker.0, skills::KIND, name, Some(metadata), true)?,
        body: serde_json::Value::Null,
    };
    refreshed(at, trees, Some(tombstone), Some(name))
}

/// Writes `also`, a skill record, and the index as the skills are now: those
/// kept as records but `dropping`, and the trees a release before trees can
/// show. The index alone is written only where it changed.
fn refreshed(at: &mut Skills<'_>, trees: &Trees, also: Option<Record>, dropping: Option<&str>) -> Result<(), String> {
    let heads = trees.heads()?;
    let shadowed: std::collections::BTreeSet<String> = heads.iter().map(|head| path_key(&head.name)).collect();
    let (index, before) = crate::skill_files::index(at.slot, at.records)?;
    let live = |name: &str| {
        at.records
            .entries
            .get(&(skills::KIND.to_string(), name.to_string()))
            .is_some_and(|entry| !entry.metadata.deleted)
    };
    let mut listed: Vec<Listed> = index
        .skills
        .iter()
        .filter(|listed| {
            !shadowed.contains(&path_key(&listed.name)) && live(&listed.name) && Some(listed.name.as_str()) != dropping
        })
        .cloned()
        .collect();
    listed.extend(
        heads
            .iter()
            .filter(|head| skill_tree::earlier_visible(head))
            .map(|head| Listed { name: head.name.clone(), description: head.description.trim().to_string() }),
    );
    listed.sort_by(|a, b| a.name.cmp(&b.name));
    if listed == index.skills && also.is_none() {
        return Ok(());
    }
    let mut changes: Vec<Record> = also.into_iter().collect();
    changes.push(Record {
        metadata: crate::skill_files::metadata(
            at.asker.0,
            skills::INDEX_KIND,
            skills::INDEX_KEY,
            before.as_ref(),
            false,
        )?,
        body: serde_json::to_value(Index { skills: listed }).map_err(|error| error.to_string())?,
    });
    crate::skill_files::commit(at.hub, at.slot, at.records, at.asker, at.account, at.opened, changes)
}
