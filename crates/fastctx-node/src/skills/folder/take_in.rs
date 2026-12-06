//! What another program changed in a skill's folder, taken in as the skill's
//! next version (`design-3`, 3.2, 3.3): the files whose length, time or
//! number moved since they were written are read, and every change against
//! what was written there becomes one commit of the files changed, their
//! bytes put to the hub first. A version written meanwhile elsewhere is
//! merged with it (`merge`). A new folder with a `SKILL.md` is a new skill.

use super::disk;
use super::replica::Replica;
use super::state::{Noted, Root, Written};
use crate::Node;
use fastctx_content::v2::Lease;
use fastctx_net::link::Link;
use fastctx_types::AccountName;
use fastctx_types::skill_files::{Reply, Request};
use fastctx_types::skill_tree::{self, Change, Entry, Head};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What became of a folder looked at.
pub(super) enum Outcome {
    /// Nothing in it changed since it was written: as it stands now.
    Same(Written),
    /// What changed is the skill's next version: what is written there now,
    /// what to say of it, and what was written there that the newest
    /// version stands over, for the caller to keep aside.
    Taken(Written, String, Vec<(String, Vec<u8>)>),
    /// Looked at again later: being written, the hub out of reach, or a
    /// newer version not whole here yet.
    Later(String),
    /// Not taken, for the reason said: the folder is written back, what was
    /// written there kept aside as it is written over.
    Refused(String),
}

/// The account a folder is of, and where it and its records are.
pub(super) struct Place<'a> {
    pub node: &'a Arc<Node>,
    pub link: &'a Arc<Link>,
    pub account: &'a AccountName,
    pub root: &'a Root,
    pub replica: &'a Replica,
}

/// A file's digest and mode, or that it is a folder; none where it is not
/// there: what tells two of them apart.
pub(super) fn sign(entry: Option<&Entry>) -> Option<(Option<&str>, bool)> {
    entry.map(|entry| (entry.digest.as_deref(), entry.executable && !entry.is_folder()))
}

/// Each change from a version's files (`there`) to what stands (`here`): the
/// folder as it is, whatever the version held.
fn replacing(there: &BTreeMap<String, Entry>, here: &BTreeMap<String, Noted>) -> Vec<Change> {
    let mut changes = Vec::new();
    for (path, now) in here {
        if sign(there.get(path)) == sign(Some(&now.entry(path))) {
            continue;
        }
        changes.push(match &now.digest {
            Some(digest) => {
                Change::Put { path: path.clone(), digest: digest.clone(), size: now.size, executable: now.executable }
            }
            None => Change::Folder { path: path.clone() },
        });
    }
    for path in there.keys().filter(|path| !here.contains_key(*path)) {
        changes.push(Change::Delete { path: path.clone() });
    }
    changes
}

/// Each change from what was written (`base`) to what stands (`here`).
pub(super) fn changes(base: &BTreeMap<String, Noted>, here: &BTreeMap<String, Noted>) -> Vec<Change> {
    let mut changes = Vec::new();
    for (path, now) in here {
        let (was, is) = (base.get(path).map(|was| was.entry(path)), now.entry(path));
        if sign(was.as_ref()) == sign(Some(&is)) {
            continue;
        }
        changes.push(match &now.digest {
            Some(digest) => {
                Change::Put { path: path.clone(), digest: digest.clone(), size: now.size, executable: now.executable }
            }
            None => Change::Folder { path: path.clone() },
        });
    }
    for path in base.keys().filter(|path| !here.contains_key(*path)) {
        changes.push(Change::Delete { path: path.clone() });
    }
    changes
}

pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    fastctx_platform::task::blocking(work).await
}

/// Puts the bytes of every file `changes` writes to the hub, read from
/// `folder` as they are kept; `merged`, made here, from memory. What keeps
/// them here meanwhile, to be let go of once the commit is answered
/// (`Replica::let_go`); none where a file changed again as it was read: it
/// is looked at again.
pub(super) async fn give(
    place: &Place<'_>,
    folder: &std::path::Path,
    changes: &[Change],
    merged: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<Vec<Lease>>, String> {
    let (replica, folder, changes, merged) =
        (place.replica.clone(), folder.to_path_buf(), changes.to_vec(), merged.clone());
    let kept = blocking(move || {
        let mut leases = Vec::new();
        for change in &changes {
            let Change::Put { path, digest, size, .. } = change else { continue };
            if *size == 0 {
                continue;
            }
            let lease = match merged.get(path) {
                Some(bytes) => replica.keep(bytes),
                None => replica.keep_file(&folder.join(path)),
            };
            let lease = match lease {
                Ok(lease) => lease,
                Err(error) => {
                    replica.let_go(leases);
                    return Err(error);
                }
            };
            let read: String = lease.object.hash.iter().map(|byte| format!("{byte:02x}")).collect();
            let same = read == *digest && lease.object.size == *size;
            leases.push(lease);
            if !same {
                replica.let_go(leases);
                return Ok(None);
            }
        }
        Ok(Some(leases))
    })
    .await?;
    let Some(leases) = kept else { return Ok(None) };
    if !leases.is_empty() {
        let objects: Vec<_> = leases.iter().map(|lease| lease.object).collect();
        if let Err(error) = crate::assets::give(place.node, place.link, place.replica.scope(), &objects).await {
            let_go(place.replica, leases).await;
            return Err(error);
        }
    }
    Ok(Some(leases))
}

/// Brings back the skill `name`, taken down at `head`, as the folder holds
/// it now: its next version, the folder's files and no other. One commit on
/// the version taken down, nothing changed included: the hub takes it only
/// while that version is the newest, so a version another computer wrote
/// meanwhile is never put over.
async fn revive(place: &Place<'_>, name: &str, folder: &std::path::Path, scan: disk::Scan, head: Head) -> Outcome {
    let version = {
        let (replica, head) = (place.replica.clone(), head.clone());
        blocking(move || replica.version(&head)).await
    };
    let there = match version {
        Ok(Some(version)) => version.entries(),
        Ok(None) => return Outcome::Later(format!("version {} taken down is not all here yet", head.version)),
        Err(error) => return Outcome::Later(error),
    };
    let changes = replacing(&there, &scan.found);
    let leases = match give(place, folder, &changes, &BTreeMap::new()).await {
        Ok(Some(leases)) => leases,
        Ok(None) => return Outcome::Later("a file changed as it was read".into()),
        Err(error) => return Outcome::Later(error),
    };
    let request = Request::Commit {
        name: name.into(),
        base: Some(head.version),
        changes,
        skill: Some(head.skill.clone()).filter(|skill| !skill.is_empty()),
    };
    let answered = place.link.skill_files(place.account, request).await;
    let_go(place.replica, leases).await;
    match answered {
        Ok(Reply::Committed { head }) if !head.retired => Outcome::Taken(
            Written { skill: head.skill, name: head.name, version: head.version, files: scan.found, writing: None },
            format!("a skill taken down; brought back as version {} with what the folder holds", head.version),
            Vec::new(),
        ),
        // Brought back elsewhere meanwhile: the folder is merged with that,
        // as a folder new here is with a skill of its name.
        Ok(Reply::Behind { head: Some(head), .. }) if !head.retired => {
            super::merge::merge(place, name, None, scan, head).await
        }
        Ok(Reply::Behind { .. }) => Outcome::Later(format!("{name} changed elsewhere meanwhile")),
        Ok(other) => Outcome::Later(format!("the hub answered {other:?}")),
        Err(error) if later(place.link, &error) => Outcome::Later(error),
        Err(error) => Outcome::Refused(error),
    }
}

/// `Replica::let_go`, off the async threads.
pub(super) async fn let_go(replica: &Replica, leases: Vec<Lease>) {
    if leases.is_empty() {
        return;
    }
    let replica = replica.clone();
    let _ = blocking(move || {
        replica.let_go(leases);
        Ok(())
    })
    .await;
}

/// Whether the hub's refusal `error` is to be tried again later: the link is
/// down, or the account's records are not where the hub writes trees yet.
pub(super) fn later(link: &Link, error: &str) -> bool {
    !matches!(link.status(), fastctx_net::link::Status::Online { .. })
        || error.contains("not in the hub's asset library yet")
}

/// Takes in what changed in the folder `name`, from what was written there
/// (`written`; none for a folder new here).
pub(super) async fn one(place: &Place<'_>, name: &str, written: Option<&Written>) -> Outcome {
    let folder = place.root.folder(name);
    let base = written.map(|written| written.files.clone()).unwrap_or_default();
    let scanned = {
        let (folder, known) = (folder.clone(), base.clone());
        blocking(move || disk::scan(&folder, &known).map_err(|error| error.to_string())).await
    };
    let scan = match scanned {
        Ok(scan) => scan,
        Err(error) => return Outcome::Later(error),
    };
    if !scan.moving.is_empty() {
        return Outcome::Later(format!("{} is being written", scan.moving.join(", ")));
    }
    let changes = changes(&base, &scan.found);
    let Some(written) = written else {
        // New here: a folder is a skill once it has its `SKILL.md`.
        if scan.found.get("SKILL.md").is_none_or(|noted| noted.digest.is_none()) {
            return Outcome::Later(skill_tree::words::NEEDS_SKILL_MD.into());
        }
        return commit(place, name, None, scan, changes).await;
    };
    if changes.is_empty() {
        return Outcome::Same(Written { files: scan.found, ..written.clone() });
    }
    commit(place, name, Some(written), scan, changes).await
}

/// Commits `changes`, found in the folder `name` as `scan` says, made on
/// `written`'s version.
async fn commit(
    place: &Place<'_>,
    name: &str,
    written: Option<&Written>,
    scan: disk::Scan,
    changes: Vec<Change>,
) -> Outcome {
    let folder = place.root.folder(name);
    let leases = match give(place, &folder, &changes, &BTreeMap::new()).await {
        Ok(Some(leases)) => leases,
        Ok(None) => return Outcome::Later("a file changed as it was read".into()),
        Err(error) => return Outcome::Later(error),
    };
    let request = Request::Commit {
        name: name.into(),
        base: written.map(|written| written.version),
        changes,
        skill: written.map(|written| written.skill.clone()).filter(|skill| !skill.is_empty()),
    };
    let answered = place.link.skill_files(place.account, request).await;
    let_go(place.replica, leases).await;
    match answered {
        Ok(Reply::Committed { head }) => {
            let said = match written {
                Some(_) => format!("written by another program; taken in as version {}", head.version),
                None => format!("a new skill; taken in as version {}", head.version),
            };
            Outcome::Taken(
                Written { skill: head.skill, name: head.name, version: head.version, files: scan.found, writing: None },
                said,
                Vec::new(),
            )
        }
        // A folder made under the name of a skill taken down brings it back
        // as the folder holds it: merged against the version taken down, it
        // stayed down and the folder went with it, or that version's lines
        // came back over the folder's.
        Ok(Reply::Behind { head: Some(head), .. }) if head.retired && written.is_none() => {
            revive(place, name, &folder, scan, head).await
        }
        // A skill kept as one record took the name of the tree written here:
        // the folder is written again with it, what changed here kept aside
        // as it is written over.
        Ok(Reply::Behind { head: Some(head), .. })
            if head.skill.is_empty() && written.is_some_and(|written| !written.skill.is_empty()) =>
        {
            Outcome::Refused(format!("{name} is a skill kept as one record now, made since"))
        }
        Ok(Reply::Behind { head: Some(head), .. }) => super::merge::merge(place, name, written, scan, head).await,
        Ok(other) => Outcome::Later(format!("the hub answered {other:?}")),
        Err(error) if later(place.link, &error) => Outcome::Later(error),
        Err(error) => Outcome::Refused(error),
    }
}
