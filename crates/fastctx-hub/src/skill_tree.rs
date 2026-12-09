//! Skills kept as trees of files (`fastctx_types::skill_tree`): what the hub
//! answers of them and the versions it takes. A commit made from the newest
//! version becomes the next; one made from another is answered with the
//! newest and the paths changed since, for the computer to merge and commit
//! again. A skill kept as one record becomes a tree the first time a computer
//! commits to it, its versions going on from the record's, the record left
//! as a tombstone. What a release before trees asks of a skill kept as a tree
//! is answered from the tree (`legacy`).

mod legacy;

pub(crate) use legacy::{listed_trees, record_read, record_write_refused};

use crate::Hub;
use crate::account_records::storage::{Account, Slot};
use crate::assets::skill_trees::{Files, Trees, Written, object_of};
use fastctx_content::ObjectRef;
use fastctx_content::v2::Lease;
use fastctx_net::sign::PublicKey;
use fastctx_types::account_records::Metadata;
use fastctx_types::skill_files::{Reply, Request};
use fastctx_types::skill_tree::{self, Change, Entry, FileRecord, Head, words};
use fastctx_types::skills::{self, Skill};
use fastctx_types::{AccountName, MachineName};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Who asks: the machine and the key it spoke with.
type Asker<'a> = (&'a MachineName, &'a PublicKey);

/// The most bytes of a `SKILL.md` read to learn what it says of its skill.
const SAID_MOST: u64 = 4 * 1024 * 1024;

/// What one account's skills are asked through: the hub, its records and
/// where its trees are.
pub(super) struct Skills<'a> {
    hub: &'a Arc<Hub>,
    slot: &'a Slot,
    records: &'a mut Account,
    asker: Asker<'a>,
    account: &'a AccountName,
    opened: jiff::Timestamp,
}

/// Answers `request` where it is of a tree, or of a skill kept as one; none
/// for what the hub answers from the skills' records as before.
pub(crate) fn ask(
    hub: &Arc<Hub>,
    slot: &Slot,
    records: &mut Account,
    asker: Asker<'_>,
    account: &AccountName,
    opened: jiff::Timestamp,
    request: &Request,
) -> Result<Option<Reply>, String> {
    let mut at = Skills { hub, slot, records, asker, account, opened };
    Ok(Some(match request {
        Request::Trees => at.listed()?,
        Request::Tree { name } => at.tree(name)?,
        Request::Commit { name, base, changes, skill } => at.commit(name, *base, changes, skill.as_deref())?,
        Request::Retire { name, version } => at.retire(name, *version)?,
        Request::Restore { name, version } => at.restore(name, *version)?,
        Request::Forget { name, version } => at.forget(name, *version)?,
        Request::Rename { name, to } => at.rename(name, to)?,
        Request::Log { name } => at.log(name)?,
        _ => return legacy::ask(&mut at, request),
    }))
}

/// A new skill's own number.
fn new_number() -> Result<String, String> {
    let bytes = fastctx_net::sign::random::<8>().map_err(|error| error.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn entries(files: &Files) -> Vec<Entry> {
    files.values().map(|(record, _)| Entry::from(record)).collect()
}

/// A file of a skill kept as one record: its entry, and its bytes where it
/// is a file.
type RecordFile = (Entry, Option<Vec<u8>>);

/// The files of `skill`, kept as one record, as entries of a tree.
fn record_entries(skill: &Skill) -> Result<Vec<RecordFile>, String> {
    skill
        .folder()?
        .into_iter()
        .map(|file| {
            Ok(match file.bytes()? {
                Some(bytes) => (
                    Entry {
                        path: file.path,
                        digest: Some(skill_tree::digest_of(&bytes)),
                        size: bytes.len() as u64,
                        executable: file.executable,
                    },
                    Some(bytes),
                ),
                None => (Entry { path: file.path, digest: None, size: 0, executable: false }, None),
            })
        })
        .collect()
}

/// A skill kept as one record, as a tree's head would say it: no number of
/// its own.
fn record_head(metadata: &Metadata, skill: &Skill, entries: &[Entry]) -> Head {
    Head {
        skill: String::new(),
        version: metadata.version,
        base: None,
        name: skill.name.clone(),
        title: String::new(),
        description: skill.description.clone(),
        tree: skill_tree::tree_digest(entries),
        files: entries.len() as u64,
        bytes: entries.iter().map(|entry| entry.size).sum(),
        by: metadata.by.clone(),
        at: metadata.at,
        retired: false,
    }
}

impl Skills<'_> {
    pub(super) fn trees(&self) -> Result<Option<Trees>, String> {
        Trees::of(&self.hub.assets, self.account, self.opened)
    }

    /// The account's trees, which a request of trees needs.
    fn described(&self) -> Result<Trees, String> {
        self.trees()?.ok_or_else(|| {
            "the account's records are not in the hub's asset library yet; connect one of its computers and try again"
                .to_string()
        })
    }

    /// The skill kept as one record called `name`, live.
    fn record(&self, name: &str) -> Result<Option<(Metadata, Skill)>, String> {
        if !skills::valid_name(name) {
            return Ok(None);
        }
        let record = crate::skill_files::read(self.slot, self.records, skills::KIND, name)?;
        let metadata = record.as_ref().map(|record| record.metadata.clone());
        Ok(crate::skill_files::skill(&record)?.zip(metadata).map(|(skill, metadata)| (metadata, skill)))
    }

    /// Whether a skill kept as one record has a name `name` is alike to,
    /// however its letters are cased.
    fn record_named_like(&self, name: &str) -> bool {
        let key = fastctx_types::skill_files::path_key(name);
        self.records.entries.values().any(|entry| {
            entry.metadata.kind == skills::KIND
                && !entry.metadata.deleted
                && fastctx_types::skill_files::path_key(&entry.metadata.key) == key
        })
    }

    /// Every skill as a head: those kept as trees, then those kept as one
    /// record, the sentence of each as the index says.
    fn listed(&mut self) -> Result<Reply, String> {
        let mut heads = match self.trees()? {
            Some(trees) => trees.heads()?,
            None => Vec::new(),
        };
        let taken: std::collections::BTreeSet<String> =
            heads.iter().map(|head| fastctx_types::skill_files::path_key(&head.name)).collect();
        let (index, _) = crate::skill_files::index(self.slot, self.records)?;
        let sentences: BTreeMap<String, String> =
            index.skills.into_iter().map(|listed| (listed.name, listed.description)).collect();
        for entry in self.records.entries.values() {
            let metadata = &entry.metadata;
            if metadata.kind != skills::KIND
                || metadata.deleted
                || taken.contains(&fastctx_types::skill_files::path_key(&metadata.key))
            {
                continue;
            }
            heads.push(Head {
                skill: String::new(),
                version: metadata.version,
                base: None,
                name: metadata.key.clone(),
                title: String::new(),
                description: sentences.get(&metadata.key).cloned().unwrap_or_default(),
                tree: String::new(),
                files: 0,
                bytes: 0,
                by: metadata.by.clone(),
                at: metadata.at,
                retired: false,
            });
        }
        heads.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Reply::Trees { heads })
    }

    /// The skill called `name` as a tree: kept as one, or as one record.
    fn tree(&mut self, name: &str) -> Result<Reply, String> {
        if let Some(trees) = self.trees()?
            && let Some(head) = trees.named(name)?.filter(|head| head.name == name)
        {
            let files = trees.files(&head.skill)?;
            return Ok(Reply::Tree { head: Some(head), files: entries(&files) });
        }
        match self.record(name)? {
            Some((metadata, skill)) => {
                let entries: Vec<Entry> = record_entries(&skill)?.into_iter().map(|(entry, _)| entry).collect();
                Ok(Reply::Tree { head: Some(record_head(&metadata, &skill, &entries)), files: entries })
            }
            None => Ok(Reply::Tree { head: None, files: Vec::new() }),
        }
    }

    /// The skill called `name` kept as a tree, a skill kept as one record
    /// made one first: what the requests that change a skill's versions act
    /// on.
    fn tree_of(&mut self, trees: &Trees, name: &str) -> Result<Head, String> {
        if let Some(head) = trees.named(name)? {
            return match head.name == name {
                true => Ok(head),
                false => Err(skill_tree::words::missing(name)),
            };
        }
        let Some((metadata, _)) = self.record(name)? else { return Err(words::missing(name)) };
        match self.commit(name, Some(metadata.version), &[], None)? {
            Reply::Committed { head } => Ok(head),
            _ => Err(format!("the skill {name} changed meanwhile; try again")),
        }
    }

    /// The paths of `head`'s skill written after `base`.
    fn changed_since(trees: &Trees, head: &Head, base: Option<u64>) -> Result<Vec<String>, String> {
        let since = base.unwrap_or(0);
        Ok(trees
            .files(&head.skill)?
            .into_values()
            .filter(|(record, _)| record.version > since)
            .map(|(record, _)| record.path)
            .collect())
    }

    /// What `SKILL.md` of `files` says of its skill.
    fn said(trees: &Trees, files: &Files) -> Result<skill_tree::Said, String> {
        let Some((record, object)) = files.get("SKILL.md") else { return Ok(skill_tree::Said::default()) };
        let bytes = match object {
            Some(object) if record.size <= SAID_MOST => trees.read(object)?,
            Some(object) => {
                trees.read(&ObjectRef { hash: object.hash, size: object.size })?[..SAID_MOST as usize].to_vec()
            }
            None => Vec::new(),
        };
        Ok(skill_tree::said(&String::from_utf8_lossy(&bytes)))
    }

    /// A version of `name` made from `base` with `changes`, or the skill made
    /// anew where `base` is none; `skill`, where given, the skill `base` is of.
    /// A commit on a version taken down brings the skill back where it
    /// changes something, or where it names no change at all; one whose
    /// changes leave it as it was leaves it down.
    fn commit(
        &mut self,
        name: &str,
        base: Option<u64>,
        changes: &[Change],
        skill: Option<&str>,
    ) -> Result<Reply, String> {
        let trees = self.described()?;
        let mut leases: Vec<Lease> = Vec::new();
        let mut written: BTreeMap<String, Option<(FileRecord, Option<ObjectRef>)>> = BTreeMap::new();
        let (skill, mut files, previous, converted) = match trees.named(name)? {
            Some(head) if head.name != name => return Err(words::taken(&head.name)),
            Some(head) => {
                // Made anew under the name since: its versions are not those
                // `base` counts.
                if skill.is_some_and(|skill| skill != head.skill) {
                    return Ok(Reply::Behind { head: Some(head), changed: Vec::new() });
                }
                if base != Some(head.version) {
                    let changed = Self::changed_since(&trees, &head, base)?;
                    return Ok(Reply::Behind { head: Some(head), changed });
                }
                let files = trees.files(&head.skill)?;
                (head.skill.clone(), files, Some(head), None)
            }
            None => match self.record(name)? {
                Some((metadata, record)) => {
                    let found = record_entries(&record)?;
                    // A tree's version is not one of a skill kept as one
                    // record: a tree named for it is gone, this one is new.
                    if base != Some(metadata.version) || skill.is_some() {
                        let entries: Vec<Entry> = found.iter().map(|(entry, _)| entry.clone()).collect();
                        let head = record_head(&metadata, &record, &entries);
                        return Ok(Reply::Behind { head: Some(head), changed: Vec::new() });
                    }
                    // Kept as one record: its files become objects, every one
                    // written into the tree.
                    let skill = new_number()?;
                    let version = metadata.version + 1;
                    let mut files = Files::new();
                    for (entry, bytes) in found {
                        let object = match &bytes {
                            Some(bytes) if !bytes.is_empty() => {
                                let lease = trees.put(bytes)?;
                                let object = lease.object;
                                leases.push(lease);
                                Some(object)
                            }
                            _ => None,
                        };
                        let record = FileRecord {
                            skill: skill.clone(),
                            path: entry.path.clone(),
                            size: entry.size,
                            digest: entry.digest.clone(),
                            executable: entry.executable,
                            dir: entry.is_folder(),
                            version,
                        };
                        written.insert(entry.path.clone(), Some((record.clone(), object)));
                        files.insert(entry.path, (record, object));
                    }
                    (skill, files, None, Some(metadata))
                }
                None if base.is_some() => return Err(words::missing(name)),
                None => {
                    if self.record_named_like(name) {
                        return Err(words::taken(name));
                    }
                    (new_number()?, Files::new(), None, None)
                }
            },
        };
        let from = previous.as_ref().map(|head| head.version).or(converted.as_ref().map(|metadata| metadata.version));
        let version = from.map_or(1, |version| version + 1);
        for change in changes {
            let path = change.path().to_string();
            match change {
                Change::Put { digest, size, executable, .. } => {
                    let object = match *size {
                        0 => None,
                        size => {
                            let object = object_of(digest, size)?;
                            let lease = trees
                                .lease(object)?
                                .ok_or_else(|| format!("the hub does not hold the bytes of {path}; give them again"))?;
                            leases.push(lease);
                            Some(object)
                        }
                    };
                    let unchanged = files.get(&path).is_some_and(|(before, at)| {
                        !before.dir
                            && before.size == *size
                            && before.digest.as_deref() == Some(digest.as_str())
                            && before.executable == *executable
                            && *at == object
                    });
                    if unchanged {
                        continue;
                    }
                    let record = FileRecord {
                        skill: skill.clone(),
                        path: path.clone(),
                        size: *size,
                        digest: Some(digest.clone()),
                        executable: *executable,
                        dir: false,
                        version,
                    };
                    files.insert(path.clone(), (record.clone(), object));
                    written.insert(path, Some((record, object)));
                }
                Change::Folder { .. } => {
                    if files.get(&path).is_some_and(|(before, _)| before.dir) {
                        continue;
                    }
                    let record = FileRecord {
                        skill: skill.clone(),
                        path: path.clone(),
                        size: 0,
                        digest: None,
                        executable: false,
                        dir: true,
                        version,
                    };
                    files.insert(path.clone(), (record.clone(), None));
                    written.insert(path, Some((record, None)));
                }
                Change::Delete { .. } => {
                    if files.remove(&path).is_some() {
                        written.insert(path, None);
                    } else if written.remove(&path).is_some() {
                        // One the record had, gone again in the same commit.
                    }
                }
            }
        }
        let tree = entries(&files);
        skill_tree::validate_tree(&tree)?;
        if written.is_empty()
            && let Some(head) = previous.as_ref().filter(|head| !head.retired || !changes.is_empty())
        {
            trees.release(leases);
            return Ok(Reply::Committed { head: head.clone() });
        }
        let said = match (&previous, written.contains_key("SKILL.md")) {
            (Some(head), false) => skill_tree::Said {
                title: head.title.clone(),
                description: head.description.clone(),
                body: String::new(),
            },
            _ => Self::said(&trees, &files)?,
        };
        let head = Head {
            skill: skill.clone(),
            version,
            base: from,
            name: name.to_string(),
            title: if said.title == name { String::new() } else { said.title },
            description: said.description,
            tree: skill_tree::tree_digest(&tree),
            files: tree.len() as u64,
            bytes: tree.iter().map(|entry| entry.size).sum(),
            by: Some(self.asker.0.clone()),
            at: jiff::Timestamp::now(),
            retired: false,
        };
        let changes: Vec<Written> = written.into_iter().collect();
        trees.write(&self.hub.assets, &skill, changes, Some(&head))?;
        trees.release(leases);
        if let Some(metadata) = converted {
            legacy::record_converted(self, name, &metadata, &trees);
        } else {
            legacy::refresh(self, &trees);
        }
        Ok(Reply::Committed { head })
    }

    /// The next version of `head`'s skill, its files as they are.
    fn next(&mut self, trees: &Trees, head: &Head, change: impl FnOnce(&mut Head)) -> Result<Head, String> {
        let mut next = Head {
            version: head.version + 1,
            base: Some(head.version),
            by: Some(self.asker.0.clone()),
            at: jiff::Timestamp::now(),
            ..head.clone()
        };
        change(&mut next);
        trees.write(&self.hub.assets, &head.skill, Vec::new(), Some(&next))?;
        legacy::refresh(self, trees);
        Ok(next)
    }

    fn retire(&mut self, name: &str, version: u64) -> Result<Reply, String> {
        let trees = self.described()?;
        let head = self.tree_of(&trees, name)?;
        if head.retired {
            return Ok(Reply::Committed { head });
        }
        // Taken down as it was seen: a version written since is not.
        if head.version != version && version != 0 {
            let changed = Self::changed_since(&trees, &head, Some(version))?;
            return Ok(Reply::Behind { head: Some(head), changed });
        }
        let next = self.next(&trees, &head, |next| next.retired = true)?;
        Ok(Reply::Committed { head: next })
    }

    fn restore(&mut self, name: &str, version: Option<u64>) -> Result<Reply, String> {
        let trees = self.described()?;
        let head = self.tree_of(&trees, name)?;
        let Some(version) = version else {
            if !head.retired {
                return Ok(Reply::Committed { head });
            }
            return Ok(Reply::Committed { head: self.next(&trees, &head, |next| next.retired = false)? });
        };
        let past = trees
            .files_at(&head.skill, version)?
            .ok_or_else(|| format!("the skill {name} has no version {version}"))?;
        let now = trees.files(&head.skill)?;
        let mut changes = Vec::new();
        for (path, (record, object)) in &past {
            let same = now.get(path).is_some_and(|(current, at)| {
                current.dir == record.dir
                    && current.digest == record.digest
                    && current.size == record.size
                    && current.executable == record.executable
                    && at == object
            });
            if same {
                continue;
            }
            changes.push(match record.dir {
                true => Change::Folder { path: path.clone() },
                false => Change::Put {
                    path: path.clone(),
                    digest: record.digest.clone().unwrap_or_else(skill_tree::empty_digest),
                    size: record.size,
                    executable: record.executable,
                },
            });
        }
        for path in now.keys().filter(|path| !past.contains_key(*path)) {
            changes.push(Change::Delete { path: path.clone() });
        }
        if head.retired {
            self.next(&trees, &head, |next| next.retired = false)?;
        }
        let current = trees.named(name)?.ok_or_else(|| words::missing(name))?;
        self.commit(name, Some(current.version), &changes, Some(&current.skill))
    }

    fn forget(&mut self, name: &str, version: Option<u64>) -> Result<Reply, String> {
        let trees = self.described()?;
        if let Some(head) = trees.named(name)?.filter(|head| head.name == name) {
            // Looked at as another version: it was brought back or made anew
            // since, and is not the one meant.
            if version.is_some_and(|version| version != head.version) {
                return Ok(Reply::Behind { head: Some(head), changed: Vec::new() });
            }
            let gone: Vec<Written> = trees.files(&head.skill)?.into_keys().map(|path| (path, None)).collect();
            trees.write(&self.hub.assets, &head.skill, gone, None)?;
            legacy::refresh(self, &trees);
            return Ok(Reply::Log { versions: Vec::new() });
        }
        if let Some((metadata, _)) = self.record(name)? {
            legacy::record_forgotten(self, name, &metadata, &trees)?;
            return Ok(Reply::Log { versions: Vec::new() });
        }
        Err(words::missing(name))
    }

    fn rename(&mut self, name: &str, to: &str) -> Result<Reply, String> {
        let trees = self.described()?;
        let head = self.tree_of(&trees, name)?;
        if to == name {
            return Ok(Reply::Committed { head });
        }
        let alike =
            |other: &str| fastctx_types::skill_files::path_key(other) == fastctx_types::skill_files::path_key(to);
        if trees.heads()?.iter().any(|other| other.skill != head.skill && alike(&other.name))
            || self.record_named_like(to)
        {
            return Err(words::taken(to));
        }
        let renamed = to.to_string();
        Ok(Reply::Committed { head: self.next(&trees, &head, move |next| next.name = renamed)? })
    }

    fn log(&mut self, name: &str) -> Result<Reply, String> {
        if let Some(trees) = self.trees()?
            && let Some(head) = trees.named(name)?.filter(|head| head.name == name)
        {
            return Ok(Reply::Log { versions: trees.versions(&head.skill)? });
        }
        match self.record(name)? {
            Some((metadata, skill)) => {
                let entries: Vec<Entry> = record_entries(&skill)?.into_iter().map(|(entry, _)| entry).collect();
                Ok(Reply::Log { versions: vec![record_head(&metadata, &skill, &entries)] })
            }
            None => Err(words::missing(name)),
        }
    }
}
