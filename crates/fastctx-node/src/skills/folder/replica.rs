//! The account's skills as this computer's replica of its records holds them:
//! each skill kept as a tree, its newest head and its files (`skills/tree`),
//! and each skill still kept as one record (`skills`). A tree's version is
//! whole here once the files held make up the tree its head names and every
//! object they refer to is here; till then it is not written out.

use fastctx_content::ObjectRef;
use fastctx_content::v2::{AccountSkill, AccountSkillFile, AccountSkillHead, Kind as _, Lease, Library, SKILL_TREE};
use fastctx_types::account_records::Record;
use fastctx_types::skill_tree::{self, Entry, FileRecord, Head};
use fastctx_types::skills::{self, Skill};
use std::collections::BTreeMap;

/// Where a file's bytes are.
#[derive(Clone, Debug)]
pub(super) enum Held {
    /// An object of the library.
    Object(ObjectRef),
    /// In the record itself, as a skill kept as one record holds them.
    Inline(Vec<u8>),
    /// None: a folder, or an empty file.
    Nothing,
}

/// A version of a skill, whole here: its head and each file by its path.
#[derive(Clone, Debug)]
pub(super) struct Version {
    pub head: Head,
    pub files: BTreeMap<String, (Entry, Held)>,
}

impl Version {
    pub(super) fn entries(&self) -> BTreeMap<String, Entry> {
        self.files.iter().map(|(path, (entry, _))| (path.clone(), entry.clone())).collect()
    }
}

/// One account's records as this computer holds them.
#[derive(Clone)]
pub(super) struct Replica {
    library: Library,
    scope: String,
}

fn failed(error: fastctx_content::Error) -> String {
    error.to_string()
}

impl Replica {
    pub(super) fn new(library: Library, scope: String) -> Self {
        Self { library, scope }
    }

    /// Whether the account's records are held here and pulled whole.
    pub(super) fn held(&self) -> bool {
        self.library
            .held_scopes()
            .ok()
            .and_then(|held| held.into_iter().find(|held| held.key == self.scope))
            .is_some_and(|held| held.pulled == Some(held.holding))
    }

    /// The newest head of every skill kept as a tree, those taken down too.
    pub(super) fn heads(&self) -> Result<Vec<Head>, String> {
        self.library
            .items_under(&self.scope, SKILL_TREE, skill_tree::HEADS.as_bytes())
            .map_err(failed)?
            .into_iter()
            .filter(|entry| entry.kind == AccountSkillHead::KIND)
            .map(|entry| serde_json::from_slice::<Head>(&entry.body).map_err(|error| error.to_string()))
            .collect()
    }

    /// The version `head` names, where it is whole here.
    pub(super) fn version(&self, head: &Head) -> Result<Option<Version>, String> {
        let mut files = BTreeMap::new();
        let prefix = skill_tree::files_of(&head.skill);
        for entry in self.library.items_under(&self.scope, SKILL_TREE, prefix.as_bytes()).map_err(failed)? {
            if entry.kind != AccountSkillFile::KIND {
                continue;
            }
            let record: FileRecord = serde_json::from_slice(&entry.body).map_err(|error| error.to_string())?;
            let held = match entry.objects.first() {
                Some(object) if self.library.size(&object.hash).map_err(failed)? == Some(object.size) => {
                    Held::Object(*object)
                }
                // Its bytes are not here yet: the version waits for them.
                Some(_) => return Ok(None),
                None => Held::Nothing,
            };
            files.insert(record.path.clone(), (Entry::from(&record), held));
        }
        let tree = skill_tree::tree_digest(files.values().map(|(entry, _)| entry));
        Ok((tree == head.tree).then(|| Version { head: head.clone(), files }))
    }

    /// Every skill still kept as one record, as a version with no number of
    /// its own.
    pub(super) fn records(&self) -> Result<Vec<Version>, String> {
        let mut found = Vec::new();
        for entry in self.library.items_under(&self.scope, AccountSkill::STREAM, b"").map_err(failed)? {
            if entry.kind != AccountSkill::KIND {
                continue;
            }
            let said: serde_json::Value = serde_json::from_slice(&entry.body).map_err(|error| error.to_string())?;
            let body = match said.get("in_object").and_then(serde_json::Value::as_bool) {
                Some(true) => match entry.objects.first() {
                    Some(object) if self.library.size(&object.hash).map_err(failed)? == Some(object.size) => {
                        self.library.read_whole(object).map_err(failed)?
                    }
                    _ => continue,
                },
                _ => entry.body.clone(),
            };
            let record: Record = serde_json::from_slice(&body).map_err(|error| error.to_string())?;
            if record.metadata.kind != skills::KIND || record.metadata.deleted {
                continue;
            }
            let skill: Skill = serde_json::from_value(record.body).map_err(|error| error.to_string())?;
            let mut files = BTreeMap::new();
            for file in skill.folder()? {
                let (entry, held) = match file.bytes()? {
                    Some(bytes) => (
                        Entry {
                            path: file.path.clone(),
                            digest: Some(skill_tree::digest_of(&bytes)),
                            size: bytes.len() as u64,
                            executable: file.executable,
                        },
                        Held::Inline(bytes),
                    ),
                    None => {
                        (Entry { path: file.path.clone(), digest: None, size: 0, executable: false }, Held::Nothing)
                    }
                };
                files.insert(file.path, (entry, held));
            }
            let entries: Vec<&Entry> = files.values().map(|(entry, _)| entry).collect();
            let head = Head {
                skill: String::new(),
                version: record.metadata.version,
                base: None,
                name: skill.name.clone(),
                title: String::new(),
                description: skill.description.clone(),
                tree: skill_tree::tree_digest(entries.iter().copied()),
                files: entries.len() as u64,
                bytes: entries.iter().map(|entry| entry.size).sum(),
                by: record.metadata.by.clone(),
                at: record.metadata.at,
                retired: false,
            };
            found.push(Version { head, files });
        }
        Ok(found)
    }

    /// The bytes `held` names.
    pub(super) fn bytes(&self, held: &Held) -> Result<Vec<u8>, String> {
        match held {
            Held::Object(object) => self.library.read_whole(object).map_err(failed),
            Held::Inline(bytes) => Ok(bytes.clone()),
            Held::Nothing => Ok(Vec::new()),
        }
    }

    /// The bytes of the file `digest` names, `size` long, where the library
    /// holds them: what a version written out before had.
    pub(super) fn object(&self, digest: &str, size: u64) -> Option<Vec<u8>> {
        let object = object_of(digest, size)?;
        if self.library.size(&object.hash).ok()? != Some(size) {
            return None;
        }
        self.library.read_whole(&object).ok()
    }

    /// Keeps `bytes` in the library as an object while a commit names it,
    /// put to the hub from here; let go of once the commit is answered
    /// (`let_go`).
    pub(super) fn keep(&self, bytes: &[u8]) -> Result<Lease, String> {
        self.library.put(&mut &bytes[..], "skill-folder", fastctx_content::v2::LEASE).map_err(failed)
    }

    /// `keep`, of the file at `path`, read as it is kept.
    pub(super) fn keep_file(&self, path: &std::path::Path) -> Result<Lease, String> {
        let mut file = fastctx_platform::file_read::open(path).map_err(|error| error.to_string())?;
        self.library.put(&mut file, "skill-folder", fastctx_content::v2::LEASE).map_err(failed)
    }

    /// Lets go of what `keep` kept: the hub has it, and this computer's
    /// records refer to it once the commit comes back to them; one collected
    /// meanwhile is fetched again as any is. Kept, an object no record
    /// refers to stays a day, and a machine shared whole is not cleared for
    /// its new holder till then.
    pub(super) fn let_go(&self, leases: Vec<Lease>) {
        for lease in leases {
            let _ = self.library.release(lease);
        }
    }

    pub(super) fn scope(&self) -> &str {
        &self.scope
    }
}

/// The object `digest` names, `size` bytes long.
pub(crate) fn object_of(digest: &str, size: u64) -> Option<ObjectRef> {
    let bytes: Vec<u8> = (0..digest.len())
        .step_by(2)
        .map(|at| digest.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect::<Option<_>>()?;
    Some(ObjectRef { hash: bytes.try_into().ok()?, size })
}
