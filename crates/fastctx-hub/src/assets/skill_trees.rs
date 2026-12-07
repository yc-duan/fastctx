//! An account's skills kept as trees in its records scope, in the stream the
//! hub orders (`skills/tree`, `fastctx_types::skill_tree`): what the library
//! holds of them now and held of each version, and the frames the hub writes
//! of a new version, its changed files first and its head last.

use super::{Assets, mirror, scopes};
use fastctx_content::v2::{AccountSkillFile, AccountSkillHead, Kind as _, KindRecord, LEASE, Lease, Library};
use fastctx_content::{ObjectRef, Record as Item, State};
use fastctx_types::AccountName;
use fastctx_types::skill_tree::{self, FileRecord, Head, STREAM};
use std::collections::BTreeMap;

/// A skill's files by path: each one's record and the object its bytes are.
pub(crate) type Files = BTreeMap<String, (FileRecord, Option<ObjectRef>)>;

/// One change of a version: a file written, or gone (`None`).
pub(crate) type Written = (String, Option<(FileRecord, Option<ObjectRef>)>);

/// The trees of one account, where the hub described its records' scope.
pub(crate) struct Trees {
    scope: scopes::Scope,
    library: Library,
    key: String,
}

fn failed(error: fastctx_content::Error) -> String {
    error.to_string()
}

/// The object `digest` names, `size` bytes long.
pub(crate) fn object_of(digest: &str, size: u64) -> Result<ObjectRef, String> {
    let bytes: Vec<u8> = (0..digest.len())
        .step_by(2)
        .map(|at| digest.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect::<Option<_>>()
        .ok_or_else(|| format!("{digest} is not a digest"))?;
    let hash: [u8; 32] = bytes.try_into().map_err(|_| format!("{digest} is not a digest"))?;
    Ok(ObjectRef { hash, size })
}

impl Trees {
    /// The trees of `account` (opened at `opened`); none while the hub has
    /// not described its records' scope.
    pub(crate) fn of(assets: &Assets, account: &AccountName, opened: jiff::Timestamp) -> Result<Option<Self>, String> {
        let key = mirror::account_scope(assets, account, opened);
        let Some(scope) = scopes::scope(assets, &key)? else { return Ok(None) };
        let library = scopes::library(assets, &scope)?;
        Ok(Some(Self { scope, library, key }))
    }

    /// The live items of the stream whose order keys begin with `prefix`.
    fn under(&self, prefix: &str) -> Result<Vec<fastctx_content::v2::Entry>, String> {
        self.library.items_under(&self.key, STREAM, prefix.as_bytes()).map_err(failed)
    }

    /// The newest head of every skill kept as a tree, those taken down too.
    pub(crate) fn heads(&self) -> Result<Vec<Head>, String> {
        self.under(skill_tree::HEADS)?
            .into_iter()
            .filter(|entry| entry.kind == AccountSkillHead::KIND)
            .map(|entry| serde_json::from_slice::<Head>(&entry.body).map_err(|error| error.to_string()))
            .collect()
    }

    /// The newest head of the skill called `name`, however its letters are
    /// cased, taken down or not.
    pub(crate) fn named(&self, name: &str) -> Result<Option<Head>, String> {
        let key = fastctx_types::skill_files::path_key(name);
        Ok(self.heads()?.into_iter().find(|head| fastctx_types::skill_files::path_key(&head.name) == key))
    }

    /// Every file of the skill numbered `skill`, as it is now.
    pub(crate) fn files(&self, skill: &str) -> Result<Files, String> {
        let mut files = Files::new();
        for entry in self.under(&skill_tree::files_of(skill))? {
            if entry.kind != AccountSkillFile::KIND {
                continue;
            }
            let record: FileRecord = serde_json::from_slice(&entry.body).map_err(|error| error.to_string())?;
            files.insert(record.path.clone(), (record, entry.objects.first().copied()));
        }
        Ok(files)
    }

    /// The bytes of `object`, whole.
    pub(crate) fn read(&self, object: &ObjectRef) -> Result<Vec<u8>, String> {
        self.library.read_whole(object).map_err(failed)
    }

    /// Keeps `bytes` as an object, leased until a record refers to it.
    pub(crate) fn put(&self, bytes: &[u8]) -> Result<Lease, String> {
        self.library.put(&mut &bytes[..], "skill-tree", LEASE).map_err(failed)
    }

    /// A lease on `object`, kept while a version referring to it is written;
    /// none when the hub does not hold it whole.
    pub(crate) fn lease(&self, object: ObjectRef) -> Result<Option<Lease>, String> {
        self.library.lease(object, "skill-tree", LEASE).map_err(failed)
    }

    /// Lets the leases go once what refers to their objects is written.
    pub(crate) fn release(&self, leases: Vec<Lease>) {
        for lease in leases {
            let _ = self.library.release(lease);
        }
    }

    /// Writes a version of a skill as frames the hub orders: `files` first,
    /// each written or gone, then `head` — its head, or none to take the
    /// skill away for good — and tells the devices holding the scope.
    pub(crate) fn write(
        &self,
        assets: &Assets,
        skill: &str,
        files: Vec<Written>,
        head: Option<&Head>,
    ) -> Result<(), String> {
        let mut records = Vec::with_capacity(files.len() + 1);
        for (path, written) in files {
            let item = skill_tree::file_item(skill, &path).into_bytes();
            let state = match written {
                Some((record, object)) => State::Is {
                    body: serde_json::to_vec(&record).map_err(|error| error.to_string())?,
                    objects: object.into_iter().collect(),
                },
                None => State::Gone,
            };
            records.push(KindRecord {
                kind: AccountSkillFile::KIND,
                schema: AccountSkillFile::SCHEMA,
                record: Item { item: item.clone(), order: item, state },
            });
        }
        let item = skill_tree::head_item(skill).into_bytes();
        let state = match head {
            Some(head) => {
                State::Is { body: serde_json::to_vec(head).map_err(|error| error.to_string())?, objects: Vec::new() }
            }
            None => State::Gone,
        };
        records.push(KindRecord {
            kind: AccountSkillHead::KIND,
            schema: AccountSkillHead::SCHEMA,
            record: Item { item: item.clone(), order: item, state },
        });
        let _writing = mirror::writing(&self.key);
        mirror::apply(assets, &self.scope, &self.library, STREAM, records)
    }

    /// Goes through the stream's records from its first, in order.
    fn each(&self, seen: impl FnMut(&KindRecord) -> bool) -> Result<(), String> {
        self.library.each_record(&self.key, STREAM, seen).map_err(failed)
    }

    /// Every version of the skill numbered `skill` the stream holds, oldest
    /// first.
    pub(crate) fn versions(&self, skill: &str) -> Result<Vec<Head>, String> {
        let item = skill_tree::head_item(skill).into_bytes();
        let mut versions = Vec::new();
        let mut broken = None;
        self.each(|record| {
            if record.kind == AccountSkillHead::KIND
                && record.record.item == item
                && let State::Is { body, .. } = &record.record.state
            {
                match serde_json::from_slice::<Head>(body) {
                    Ok(head) => versions.push(head),
                    Err(error) => broken = Some(error.to_string()),
                }
            }
            true
        })?;
        match broken {
            Some(error) => Err(error),
            None => Ok(versions),
        }
    }

    /// The files of the skill numbered `skill` as they were at `version`;
    /// none when the stream holds no such version.
    pub(crate) fn files_at(&self, skill: &str, version: u64) -> Result<Option<Files>, String> {
        let (head, prefix) = (skill_tree::head_item(skill).into_bytes(), skill_tree::files_of(skill).into_bytes());
        let mut paths: BTreeMap<Vec<u8>, String> = BTreeMap::new();
        let mut files = Files::new();
        let (mut reached, mut broken) = (false, None);
        self.each(|record| {
            let at = &record.record.item;
            if record.kind == AccountSkillFile::KIND && at.starts_with(&prefix) {
                match &record.record.state {
                    State::Is { body, objects } => match serde_json::from_slice::<FileRecord>(body) {
                        Ok(file) => {
                            paths.insert(at.clone(), file.path.clone());
                            files.insert(file.path.clone(), (file, objects.first().copied()));
                        }
                        Err(error) => broken = Some(error.to_string()),
                    },
                    State::Gone => {
                        if let Some(path) = paths.remove(at) {
                            files.remove(&path);
                        }
                    }
                }
            } else if record.kind == AccountSkillHead::KIND
                && *at == head
                && let State::Is { body, .. } = &record.record.state
                && serde_json::from_slice::<Head>(body).is_ok_and(|said| said.version == version)
            {
                reached = true;
                return false;
            }
            broken.is_none()
        })?;
        if let Some(error) = broken {
            return Err(error);
        }
        Ok(reached.then_some(files))
    }
}
