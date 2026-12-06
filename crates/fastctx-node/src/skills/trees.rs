//! What the app and a release's commands ask of skills one record at a time,
//! asked of a hub that keeps skills as trees (`fastctx_types::skill_tree`):
//! a whole folder written or a few files changed become one commit of the
//! files that changed, their bytes put to the hub first; a skill read whole
//! is put together from this computer's replica where it holds it, else from
//! the hub a file at a time; a skill deleted is taken down. Answered as a
//! hub keeping skills as records answers, so what asks need not know.
//!
//! Asked of a hub of an earlier release, which keeps skills as records: a
//! rename is the change of the name its SKILL.md gives, as such a hub
//! renames; taking one down is deleting its record; what only trees have is
//! refused in words that say so.

use crate::Node;
use fastctx_net::link::Link;
use fastctx_types::AccountName;
use fastctx_types::account_records::Metadata;
use fastctx_types::skill_files::{Change as Edit, File, Reply, Request, Snapshot};
use fastctx_types::skill_tree::{self, Change, Head};
use fastctx_types::skills::{self, Listed, Skill};
use std::collections::BTreeMap;
use std::sync::Arc;

/// `request` asked of the hub of `link` for `account`, as one record at a
/// time where the hub keeps skills as trees.
pub(crate) async fn asked(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    request: Request,
) -> Result<Reply, String> {
    // The account's skill sources are the node's to answer, whatever its hub.
    if matches!(
        request,
        Request::Sources | Request::UseSource { .. } | Request::SourceFolder { .. } | Request::SourceSkill { .. }
    ) {
        return super::sources::asked(node, link, account, request).await;
    }
    if !link.view().skill_tree {
        return match request {
            Request::Rename { name, to } => rename_earlier(link, account, &name, &to).await,
            Request::Retire { name, version } => retire_earlier(link, account, &name, version).await,
            request if request.tree_name().is_some() || matches!(request, Request::Trees) => {
                Err(skill_tree::words::OLDER_HUB.into())
            }
            request => link.skill_files(account, request).await,
        };
    }
    match request {
        Request::List => list(link, account).await,
        Request::Read { name } => read(node, link, account, &name).await,
        Request::Write { name, expected, files } => write(node, link, account, &name, expected, files).await,
        Request::Edit { name, expected, changes } => edit(node, link, account, &name, expected, changes).await,
        Request::Delete { name, expected } => {
            Ok(answered(link.skill_files(account, Request::Retire { name, version: expected }).await?))
        }
        request => link.skill_files(account, request).await,
    }
}

/// The skill `name` called `to` by a hub keeping skills as records, which
/// renames a skill whose SKILL.md is written with another name.
async fn rename_earlier(link: &Arc<Link>, account: &AccountName, name: &str, to: &str) -> Result<Reply, String> {
    let Reply::Read { snapshot } = link.skill_files(account, Request::Read { name: name.into() }).await? else {
        return Err("the hub did not give the skill".into());
    };
    let (Some(metadata), Some(skill)) = (snapshot.metadata, snapshot.skill) else {
        return Err(skill_tree::words::missing(name));
    };
    if metadata.deleted {
        return Err(skill_tree::words::missing(name));
    }
    let folder = skill.folder()?;
    let file = folder.iter().find(|file| file.path == "SKILL.md").ok_or(skill_tree::words::NEEDS_SKILL_MD)?;
    let text = String::from_utf8(file.bytes()?.unwrap_or_default()).map_err(|_| "SKILL.md is not UTF-8 text")?;
    let renamed = named(&text, to).ok_or("this skill's SKILL.md gives no name to change")?;
    let changes = vec![Edit::Put { file: File::of("SKILL.md".to_string(), renamed.as_bytes(), file.executable) }];
    link.skill_files(account, Request::Edit { name: name.into(), expected: metadata.version, changes }).await
}

/// The skill `name` taken down by a hub keeping skills as records: its
/// record deleted, as it stands at `version`, none being as it stands now.
async fn retire_earlier(link: &Arc<Link>, account: &AccountName, name: &str, version: u64) -> Result<Reply, String> {
    let Reply::Read { snapshot } = link.skill_files(account, Request::Read { name: name.into() }).await? else {
        return Err("the hub did not give the skill".into());
    };
    let Some(metadata) = snapshot.metadata.filter(|metadata| !metadata.deleted) else {
        return Err(skill_tree::words::missing(name));
    };
    let expected = if version == 0 { metadata.version } else { version };
    link.skill_files(account, Request::Delete { name: name.into(), expected }).await
}

/// `text`, a SKILL.md, its front matter's name made `to`; none where it
/// gives no name.
fn named(text: &str, to: &str) -> Option<String> {
    let quoted = serde_json::to_string(to).ok()?;
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_start_matches('\u{feff}').trim_end() != "---" {
        return None;
    }
    let mut out = String::with_capacity(text.len() + to.len());
    out.push_str(first);
    let mut done = false;
    for line in lines.by_ref() {
        if matches!(line.trim_end(), "---" | "...") {
            out.push_str(line);
            break;
        }
        if !done && line.starts_with("name:") {
            out.push_str("name: ");
            out.push_str(&quoted);
            out.push_str(&line[line.trim_end_matches(['\r', '\n']).len()..]);
            done = true;
        } else {
            out.push_str(line);
        }
    }
    out.extend(lines);
    done.then_some(out)
}

/// A head as a record's metadata says a version.
fn metadata(head: &Head) -> Metadata {
    Metadata {
        kind: skills::KIND.into(),
        key: head.name.clone(),
        version: head.version,
        by: head.by.clone(),
        at: head.at,
        deleted: head.retired,
    }
}

/// A commit's answer as a record's write is answered.
fn answered(reply: Reply) -> Reply {
    match reply {
        Reply::Committed { head } => Reply::Written { metadata: metadata(&head) },
        Reply::Behind { head, .. } => Reply::Conflict { current: head.as_ref().map(metadata) },
        other => other,
    }
}

async fn list(link: &Arc<Link>, account: &AccountName) -> Result<Reply, String> {
    let Reply::Trees { heads } = link.skill_files(account, Request::Trees).await? else {
        return Err("the hub did not list the skills".into());
    };
    let skills = heads
        .into_iter()
        .filter(|head| !head.retired)
        .map(|head| Listed { name: head.name, description: head.description })
        .collect();
    Ok(Reply::Listed { skills })
}

/// The skill `name` whole, its files inline.
async fn read(node: &Arc<Node>, link: &Arc<Link>, account: &AccountName, name: &str) -> Result<Reply, String> {
    let Reply::Tree { head, files: entries } = link.skill_files(account, Request::Tree { name: name.into() }).await?
    else {
        return Err("the hub did not give the skill".into());
    };
    let Some(head) = head.filter(|head| !head.retired) else {
        return Ok(Reply::Read { snapshot: Box::new(Snapshot { metadata: None, skill: None }) });
    };
    let mut files = Vec::with_capacity(entries.len());
    for entry in &entries {
        if entry.is_folder() {
            files.push(File::folder(entry.path.clone()));
            continue;
        }
        let bytes = match held(node, entry) {
            Some(bytes) => bytes,
            None => match link
                .skill_files(account, Request::ReadFile { name: name.into(), path: entry.path.clone() })
                .await?
            {
                Reply::File { file: Some(file), .. } => file.bytes()?.unwrap_or_default(),
                _ => return Err(format!("the hub did not give {} of the skill {name}", entry.path)),
            },
        };
        files.push(File::of(entry.path.clone(), &bytes, entry.executable));
    }
    let text = files
        .iter()
        .find(|file| file.path == "SKILL.md")
        .and_then(|file| file.bytes().ok().flatten())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let said = skill_tree::said(&text);
    let skill = Skill {
        name: head.name.clone(),
        description: head.description.clone(),
        instructions: if said.body.is_empty() { text } else { said.body },
        files: Some(files),
    };
    Ok(Reply::Read { snapshot: Box::new(Snapshot { metadata: Some(metadata(&head)), skill: Some(skill) }) })
}

/// The bytes of `entry` where this computer's library holds them.
fn held(node: &Node, entry: &skill_tree::Entry) -> Option<Vec<u8>> {
    let assets = node.assets.as_ref()?;
    let object = super::folder::object_of(entry.digest.as_deref()?, entry.size)?;
    if assets.library.size(&object.hash).ok()? != Some(entry.size) {
        return None;
    }
    assets.library.read_whole(&object).ok()
}

/// The files of the skill `name` as the hub has them now, by path.
async fn current(
    link: &Arc<Link>,
    account: &AccountName,
    name: &str,
) -> Result<BTreeMap<String, skill_tree::Entry>, String> {
    match link.skill_files(account, Request::Tree { name: name.into() }).await? {
        Reply::Tree { head: Some(_), files } => {
            Ok(files.into_iter().map(|entry| (entry.path.clone(), entry)).collect())
        }
        Reply::Tree { head: None, .. } => Ok(BTreeMap::new()),
        _ => Err("the hub did not give the skill".into()),
    }
}

/// `files`, the whole folder of `name`, written as its next version.
async fn write(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    name: &str,
    expected: Option<u64>,
    files: Vec<File>,
) -> Result<Reply, String> {
    let before = current(link, account, name).await?;
    let mut changes = Vec::new();
    let mut bytes = Vec::new();
    for file in &files {
        match file.bytes()? {
            Some(content) => {
                let digest = skill_tree::digest_of(&content);
                let same = before.get(&file.path).is_some_and(|entry| {
                    entry.digest.as_deref() == Some(digest.as_str()) && entry.executable == file.executable
                });
                if !same {
                    changes.push(Change::Put {
                        path: file.path.clone(),
                        digest,
                        size: content.len() as u64,
                        executable: file.executable,
                    });
                    bytes.push(content);
                }
            }
            None if before.get(&file.path).is_none_or(|entry| !entry.is_folder()) => {
                changes.push(Change::Folder { path: file.path.clone() })
            }
            None => {}
        }
    }
    for path in before.keys().filter(|path| !files.iter().any(|file| file.path == **path)) {
        changes.push(Change::Delete { path: path.clone() });
    }
    commit(node, link, account, name, expected, changes, bytes).await
}

/// `changes`, a few files of `name`, made its next version.
async fn edit(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    name: &str,
    expected: u64,
    changes: Vec<Edit>,
) -> Result<Reply, String> {
    let mut made = Vec::new();
    let mut bytes = Vec::new();
    for change in changes {
        match change {
            Edit::Put { file } => match file.bytes()? {
                Some(content) => {
                    made.push(Change::Put {
                        path: file.path.clone(),
                        digest: skill_tree::digest_of(&content),
                        size: content.len() as u64,
                        executable: file.executable,
                    });
                    bytes.push(content);
                }
                None => made.push(Change::Folder { path: file.path }),
            },
            Edit::Delete { path } => made.push(Change::Delete { path }),
        }
    }
    commit(node, link, account, name, Some(expected), made, bytes).await
}

/// Puts `bytes`, the files `changes` writes, to the hub, and commits them.
async fn commit(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    name: &str,
    base: Option<u64>,
    changes: Vec<Change>,
    bytes: Vec<Vec<u8>>,
) -> Result<Reply, String> {
    let assets = node.assets.as_ref().ok_or("this computer keeps no asset library")?;
    let opened = link
        .view()
        .directory
        .account(account)
        .map(|found| found.opened.as_millisecond())
        .ok_or("the account is not on its hub")?;
    let scope = fastctx_types::assets::records_key(link.membership().id.as_str(), account, opened);
    let library = assets.library.clone();
    let leases = fastctx_platform::task::blocking(move || {
        bytes
            .iter()
            .filter(|content| !content.is_empty())
            .map(|content| {
                library
                    .put(&mut content.as_slice(), "skill-edit", fastctx_content::v2::LEASE)
                    .map_err(|error| error.to_string())
            })
            .collect::<Result<Vec<_>, String>>()
    })
    .await?;
    let objects: Vec<_> = leases.iter().map(|lease| lease.object).collect();
    let given = if objects.is_empty() { Ok(()) } else { crate::assets::give(node, link, &scope, &objects).await };
    let committed = match given {
        Ok(()) => link.skill_files(account, Request::Commit { name: name.into(), base, changes, skill: None }).await,
        Err(error) => Err(error),
    };
    // Kept no longer once the commit is answered: what no record refers to
    // would stay a day, and a machine shared whole is not cleared for its new
    // holder till then (`skills::folder::replica::Replica::let_go`).
    let library = assets.library.clone();
    let _ = fastctx_platform::task::blocking(move || {
        for lease in leases {
            let _ = library.release(lease);
        }
        Ok::<(), String>(())
    })
    .await;
    Ok(answered(committed?))
}
