//! Signed project history revisions. Bodies are read on demand, never indexed.
//! A document deleted for good keeps its revisions in the ledger, which only
//! grows, but leaves the catalog, is read no more, and gives its place back.
//! Written again under its name, it continues the name's version numbers and
//! shows only what was written since.

use crate::ledger::{Entry, File};
use crate::sign::Bytes;
use fastctx_types::history::{Author, Catalog, Document, HistoryRevision, markdown};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    #[serde(flatten)]
    pub revision: HistoryRevision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submission: Option<String>,
}

pub fn path(name: &str, version: u64, extension: &str) -> String {
    format!("history/{name}/v{version:020}.{extension}")
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    documents: BTreeMap<String, Vec<Revision>>,
    receipts: BTreeMap<(String, String), u64>,
    live: usize,
}

impl Index {
    /// The number of distinct documents, including retired ones, not those
    /// deleted for good.
    pub fn document_count(&self) -> usize {
        self.documents.keys().filter(|name| !self.deleted(name)).count()
    }

    /// Whether `name` stands deleted for good.
    pub fn deleted(&self, name: &str) -> bool {
        self.latest(name).is_some_and(|revision| revision.deleted)
    }

    /// The latest revision of `name`, a deletion included.
    pub fn latest(&self, name: &str) -> Option<&HistoryRevision> {
        self.documents.get(name).and_then(|versions| versions.last()).map(|stored| &stored.revision)
    }

    /// The revisions of `name` written since it was last deleted.
    fn life(&self, name: &str) -> &[Revision] {
        let versions = self.documents.get(name).map_or(&[][..], Vec::as_slice);
        let start = versions.iter().rposition(|stored| stored.revision.deleted).map_or(0, |at| at + 1);
        &versions[start..]
    }

    /// Every revision of `name` since it was last deleted, oldest first.
    pub fn versions(&self, name: &str) -> Vec<HistoryRevision> {
        self.life(name).iter().map(|stored| stored.revision.clone()).collect()
    }

    pub fn get(&self, name: &str, version: Option<u64>) -> Option<&HistoryRevision> {
        let life = self.life(name);
        match version {
            None => life.last(),
            Some(version) => life.iter().find(|stored| stored.revision.version == version),
        }
        .map(|stored| &stored.revision)
    }

    pub fn submitted(&self, name: &str, submission: &str) -> Option<&HistoryRevision> {
        self.get(name, Some(*self.receipts.get(&(name.into(), submission.into()))?))
    }

    pub fn catalog(&self) -> Catalog {
        let mut catalog = Catalog::default();
        for latest in self.documents.values().filter_map(|versions| versions.last()) {
            if latest.revision.deleted {
                catalog.deleted.insert(latest.revision.name.clone(), latest.revision.version);
            } else {
                catalog.documents.push(latest.revision.clone());
            }
        }
        catalog.sort();
        catalog
    }

    pub fn check(&self, stored: &Revision) -> Result<(), String> {
        let latest = self.latest(&stored.revision.name);
        if stored.revision.deleted && latest.is_none_or(|latest| latest.deleted) {
            return Err("there is no such history document to delete".into());
        }
        let current = latest.map(|revision| revision.version);
        if current.unwrap_or(0).checked_add(1) != Some(stored.revision.version) {
            return Err(fastctx_types::history::conflict(current));
        }
        Ok(())
    }

    /// Excludes retired versions and tombstones, without cloning the catalog.
    pub fn live_count(&self) -> usize {
        self.live
    }

    pub fn append(&mut self, revision: Revision) {
        let live = |r: &HistoryRevision| !r.deleted && !r.retired;
        self.live -= usize::from(self.latest(&revision.revision.name).is_some_and(live));
        self.live += usize::from(live(&revision.revision));
        if let Some(submission) = &revision.submission {
            self.receipts.insert((revision.revision.name.clone(), submission.clone()), revision.revision.version);
        }
        self.documents.entry(revision.revision.name.clone()).or_default().push(revision);
    }

    pub fn take(&mut self, entry: &Entry) -> Result<(), String> {
        if let Some(revision) = decode(&entry.files)? {
            self.check(&revision)?;
            self.append(revision);
        }
        Ok(())
    }

    pub fn document(&self, name: &str, version: Option<u64>, files: &[File]) -> Result<Document, String> {
        if self.deleted(name) {
            return Err(fastctx_types::history::gone(name));
        }
        let versions = self.versions(name);
        let revision = match version {
            Some(version) => versions.iter().find(|revision| revision.version == version),
            None => versions.last(),
        }
        .ok_or("the history document or revision does not exist")?
        .clone();
        let text = files
            .iter()
            .find(|file| file.path == path(name, revision.version, "md"))
            .ok_or("the history revision has no Markdown text")?;
        let text = String::from_utf8(text.bytes.0.clone()).map_err(|error| error.to_string())?;
        Ok(Document { revision, text, versions })
    }
}

pub fn has_history(files: &[File]) -> bool {
    files.iter().any(|file| file.path.split('/').next().is_some_and(|part| part.eq_ignore_ascii_case("history")))
}

pub fn decode(files: &[File]) -> Result<Option<Revision>, String> {
    if !has_history(files) {
        return Ok(None);
    }
    if files.len() != 2 || files.iter().any(|file| !file.path.starts_with("history/")) {
        return Err("a history append contains exactly one revision and its Markdown text".into());
    }
    for file in files {
        crate::ledger::check_path(&file.path)?;
    }
    let metadata =
        files.iter().find(|file| file.path.ends_with(".json")).ok_or("the history append has no metadata")?;
    let stored: Revision = serde_json::from_slice(&metadata.bytes.0).map_err(|error| error.to_string())?;
    let revision = &stored.revision;
    markdown::check_name(&revision.name)?;
    if revision.version == 0 || metadata.path != path(&revision.name, revision.version, "json") {
        return Err("the history metadata path does not match its revision".into());
    }
    let text = files
        .iter()
        .find(|file| file.path == path(&revision.name, revision.version, "md"))
        .ok_or("the history append has no matching Markdown text")?;
    let text = std::str::from_utf8(&text.bytes.0).map_err(|error| error.to_string())?;
    let parsed = markdown::parse(&revision.name, text)?;
    if parsed.description != revision.description {
        return Err("the history description differs from its Markdown header".into());
    }
    if stored.submission.as_ref().is_some_and(|id| id.len() != 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit())) {
        return Err("invalid history submission identity".into());
    }
    Ok(Some(stored))
}

pub fn revision_files(
    name: &str,
    text: &str,
    expected: Option<u64>,
    retired: bool,
    author: Author,
    submission: Option<String>,
) -> Result<(HistoryRevision, Vec<File>), String> {
    let description = markdown::parse(name, text)?.description;
    let version = expected.unwrap_or(0).checked_add(1).ok_or("history revision numbers are exhausted")?;
    let revision = HistoryRevision { name: name.into(), description, version, retired, deleted: false, author };
    let stored = Revision { revision: revision.clone(), submission };
    let files = vec![
        File {
            path: path(name, version, "json"),
            bytes: Bytes(serde_json::to_vec(&stored).map_err(|error| error.to_string())?),
        },
        File { path: path(name, version, "md"), bytes: Bytes(text.as_bytes().to_vec()) },
    ];
    decode(&files)?;
    Ok((revision, files))
}

/// The revision that deletes `name` for good, as it stands at `expected`
/// with `description`: retired as well, and holding no more than its header,
/// so what it said goes no further than the revisions before it.
pub fn deletion_files(
    name: &str,
    description: &str,
    expected: u64,
    author: Author,
) -> Result<(HistoryRevision, Vec<File>), String> {
    let quoted = serde_json::to_string(description).map_err(|error| error.to_string())?;
    let text = format!("---\nname: {name}\ndescription: {quoted}\n---\n");
    let version = expected.checked_add(1).ok_or("history revision numbers are exhausted")?;
    let revision = HistoryRevision {
        name: name.into(),
        description: description.into(),
        version,
        retired: true,
        deleted: true,
        author,
    };
    let stored = Revision { revision: revision.clone(), submission: None };
    let files = vec![
        File {
            path: path(name, version, "json"),
            bytes: Bytes(serde_json::to_vec(&stored).map_err(|error| error.to_string())?),
        },
        File { path: path(name, version, "md"), bytes: Bytes(text.into_bytes()) },
    ];
    decode(&files)?;
    Ok((revision, files))
}
