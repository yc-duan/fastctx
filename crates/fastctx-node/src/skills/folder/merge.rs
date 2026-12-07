//! A version written elsewhere while this computer's folder changed, merged
//! with it a file at a time (`design-3`, 3.3): a file one side alone changed
//! is that side's, one both changed alike is that, text both changed is
//! merged by line, and otherwise the newest version's stands and what was
//! written here is kept aside and said; a file one side removed and the
//! other changed stays, changed. What came of it is committed on the newest
//! version and written into the folder.

use super::disk;
use super::replica::{Replica, Version};
use super::state::{Noted, Writing, Written};
use super::take_in::{Outcome, Place, blocking, give, later, sign};
use fastctx_types::skill_files::{Reply, Request};
use fastctx_types::skill_tree::{Change, Entry, Head, digest_of};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The largest text both sides changed that is merged line by line.
const MERGED_MOST: u64 = 4 * 1024 * 1024;

/// What merging decided.
#[derive(Default)]
struct Merged {
    /// The changes made on the newest version.
    changes: Vec<Change>,
    /// Texts merged here, by path.
    texts: BTreeMap<String, Vec<u8>>,
    /// What was written here that the newest version stands over.
    kept: Vec<(String, Vec<u8>)>,
    /// What to say of the files that both sides changed.
    said: Vec<String>,
}

/// Merges what changed in the folder `name` (`scan`, from `written`) with
/// the newest version, `head`, and commits what came of it on that.
pub(super) async fn merge(
    place: &Place<'_>,
    name: &str,
    written: Option<&Written>,
    scan: disk::Scan,
    head: Head,
) -> Outcome {
    let replica = place.replica.clone();
    let wanted = head.clone();
    let version = match blocking(move || replica.version(&wanted)).await {
        Ok(Some(version)) => version,
        Ok(None) => return Outcome::Later(format!("version {} of {name} is not whole here yet", head.version)),
        Err(error) => return Outcome::Later(error),
    };
    let folder = place.root.folder(name);
    let base = written.map(|written| written.files.clone()).unwrap_or_default();
    let decided = {
        let (replica, version, folder, base, here) =
            (place.replica.clone(), version.clone(), folder.clone(), base.clone(), scan.found.clone());
        blocking(move || Ok(decide(&replica, &version, &folder, &base, &here))).await
    };
    let mut merged = match decided {
        Ok(merged) => merged,
        Err(error) => return Outcome::Later(error),
    };
    // What the folder holds that the newest version stands over is kept
    // aside before anything is committed or written, and nothing is where
    // that fails.
    for (path, bytes) in std::mem::take(&mut merged.kept) {
        match super::keep_now(place.node, place.root, name, &path, &bytes) {
            Ok(said) => merged.said.push(said),
            Err(error) => return Outcome::Later(format!("{path} could not be kept aside: {error}")),
        }
    }
    let leases = match give(place, &folder, &merged.changes, &merged.texts).await {
        Ok(Some(leases)) => leases,
        Ok(None) => return Outcome::Later("a file changed as it was read".into()),
        Err(error) => return Outcome::Later(error),
    };
    let committed = if merged.changes.is_empty() {
        head
    } else {
        let request = Request::Commit {
            name: name.into(),
            base: Some(head.version),
            changes: merged.changes.clone(),
            skill: Some(head.skill.clone()).filter(|skill| !skill.is_empty()),
        };
        let answered = place.link.skill_files(place.account, request).await;
        super::take_in::let_go(place.replica, leases).await;
        match answered {
            Ok(Reply::Committed { head }) => head,
            Ok(Reply::Behind { .. }) => return Outcome::Later(format!("{name} changed again elsewhere meanwhile")),
            Ok(other) => return Outcome::Later(format!("the hub answered {other:?}")),
            Err(error) if later(place.link, &error) => return Outcome::Later(error),
            Err(error) => return Outcome::Refused(error),
        }
    };
    // The folder brought to what was committed: the newest version's files,
    // the texts merged here, and what changed here as it stands.
    let tree = tree_of(&version, &merged.changes);
    let brought = {
        let (replica, version, folder, tree, here, texts) =
            (place.replica.clone(), version, folder, tree.clone(), scan.found, merged.texts.clone());
        let (owner, id) = (place.node.clone(), format!("skill:{name}"));
        blocking(move || {
            let (mut raced, mut moved) = (Vec::new(), Vec::new());
            let mut aside = |at: &str, standing: &Path| {
                let named = at.rsplit('/').next().unwrap_or(at);
                let to = crate::replicas::intake::set_aside(&owner.world, &id, standing, named)?;
                // Said only where it holds more than was written here before.
                if !disk::as_written(&to, at, &base) {
                    moved.push(format!("{at} kept at {}", to.display()));
                }
                Ok(())
            };
            let done = write_tree(&replica, &version, &folder, &tree, &here, &texts, &mut raced, &mut aside);
            Ok((done.map_err(|error| error.to_string()), raced, moved))
        })
        .await
    };
    let (done, raced, moved) = match brought {
        Ok(brought) => brought,
        Err(error) => return Outcome::Later(error),
    };
    merged.kept.extend(raced);
    merged.said.extend(moved);
    let (files, whole) = match done {
        Ok(done) => done,
        Err(error) => {
            // What was read from the folder before it was written over is
            // kept aside however the writing ended.
            for (path, bytes) in &merged.kept {
                let said = super::keep(place.node, place.root, name, path, bytes);
                place.node.log.line(format_args!("{}: {said}", place.root.folder(name).display()));
            }
            return Outcome::Later(error);
        }
    };
    let mut said = format!("written by another program and merged with version {}", committed.version - 1);
    if !merged.said.is_empty() {
        said = format!("{said} ({})", merged.said.join("; "));
    }
    let written = Written {
        skill: committed.skill.clone(),
        name: committed.name.clone(),
        version: committed.version,
        files,
        writing: (!whole).then_some(Writing { version: committed.version, files: tree }),
    };
    Outcome::Taken(written, format!("{said}; taken in as version {}", committed.version), merged.kept)
}

/// Decides each file that both the folder (`here`, from `base`) and the
/// newest version changed.
fn decide(
    replica: &Replica,
    version: &Version,
    folder: &Path,
    base: &BTreeMap<String, Noted>,
    here: &BTreeMap<String, Noted>,
) -> Merged {
    let mut merged = Merged::default();
    let remote = version.entries();
    let paths: BTreeSet<&String> = base.keys().chain(here.keys()).chain(remote.keys()).collect();
    for path in paths {
        let (b, l, r) =
            (base.get(path).map(|n| n.entry(path)), here.get(path).map(|n| n.entry(path)), remote.get(path));
        let (sb, sl, sr) = (sign(b.as_ref()), sign(l.as_ref()), sign(r));
        // Unchanged here, or changed as it was there: the newest version's.
        if sl == sb || sl == sr {
            continue;
        }
        // Unchanged there: what changed here.
        if sr == sb {
            local(&mut merged, path, l.as_ref());
            continue;
        }
        match (&l, r) {
            (Some(l), Some(r)) if !l.is_folder() && !r.is_folder() => {
                match text_merge(replica, version, folder, path, b.as_ref(), l, r) {
                    Some(text) => {
                        merged.changes.push(Change::Put {
                            path: path.clone(),
                            digest: digest_of(&text),
                            size: text.len() as u64,
                            executable: l.executable,
                        });
                        merged.texts.insert(path.clone(), text);
                        merged.said.push(format!("{path} changed on both, merged by line"));
                    }
                    None => {
                        if let Ok(bytes) = disk::read(&folder.join(path), u64::MAX) {
                            merged.kept.push((path.clone(), bytes));
                        }
                        merged.said.push(format!("{path} changed on both apart, the newest version's stands"));
                    }
                }
            }
            (None, Some(_)) => merged.said.push(format!("{path} removed here and changed elsewhere, it stays changed")),
            (Some(l), None) => {
                local(&mut merged, path, Some(l));
                merged.said.push(format!("{path} changed here and removed elsewhere, it stays changed"));
            }
            _ => {
                if let Some(l) = &l
                    && !l.is_folder()
                    && let Ok(bytes) = disk::read(&folder.join(path), u64::MAX)
                {
                    merged.kept.push((path.clone(), bytes));
                }
                merged.said.push(format!("{path} changed on both apart, the newest version's stands"));
            }
        }
    }
    merged
}

/// What changed here at `path`, as a change made on the newest version.
fn local(merged: &mut Merged, path: &str, here: Option<&Entry>) {
    merged.changes.push(match here {
        Some(entry) if entry.is_folder() => Change::Folder { path: path.into() },
        Some(entry) => Change::Put {
            path: path.into(),
            digest: entry.digest.clone().unwrap_or_default(),
            size: entry.size,
            executable: entry.executable,
        },
        None => Change::Delete { path: path.into() },
    });
}

/// The text at `path` both sides changed, merged by line from what was
/// written here before; none where it cannot be.
fn text_merge(
    replica: &Replica,
    version: &Version,
    folder: &Path,
    path: &str,
    base: Option<&Entry>,
    here: &Entry,
    there: &Entry,
) -> Option<Vec<u8>> {
    if here.size > MERGED_MOST || there.size > MERGED_MOST {
        return None;
    }
    let base = match base {
        Some(base) if !base.is_folder() => replica.object(base.digest.as_deref()?, base.size)?,
        Some(_) => return None,
        None => Vec::new(),
    };
    let local = disk::read(&folder.join(path), MERGED_MOST).ok()?;
    let remote = replica.bytes(&version.files.get(path)?.1).ok()?;
    let (base, local, remote) =
        (String::from_utf8(base).ok()?, String::from_utf8(local).ok()?, String::from_utf8(remote).ok()?);
    fastctx_net::plan_merge::try_merge(&base, &remote, &local).map(String::into_bytes)
}

/// The tree `version` makes with `changes`.
fn tree_of(version: &Version, changes: &[Change]) -> BTreeMap<String, Entry> {
    let mut tree = version.entries();
    for change in changes {
        match change {
            Change::Put { path, digest, size, executable } => {
                tree.insert(
                    path.clone(),
                    Entry { path: path.clone(), digest: Some(digest.clone()), size: *size, executable: *executable },
                );
            }
            Change::Folder { path } => {
                tree.insert(path.clone(), Entry { path: path.clone(), digest: None, size: 0, executable: false });
            }
            Change::Delete { path } => {
                tree.remove(path);
            }
        }
    }
    tree
}

/// What a folder brought to a tree holds now, by path, and whether all of it
/// was written.
type Brought = (BTreeMap<String, Noted>, bool);

/// Brings `folder`, holding `here`, to `tree`: a file as the tree has it is
/// noted, a text merged here or a file of `version` is written, and what is
/// not in the tree is taken away. What programs saved there just as it was
/// written over goes to `raced`; a file or folder standing where the other
/// goes is moved aside whole by `aside`, as it is.
#[allow(clippy::too_many_arguments)]
fn write_tree(
    replica: &Replica,
    version: &Version,
    folder: &Path,
    tree: &BTreeMap<String, Entry>,
    here: &BTreeMap<String, Noted>,
    texts: &BTreeMap<String, Vec<u8>>,
    raced: &mut Vec<(String, Vec<u8>)>,
    aside: &mut dyn FnMut(&str, &Path) -> std::io::Result<()>,
) -> std::io::Result<Brought> {
    let mut files = BTreeMap::new();
    let mut whole = true;
    let mut order: Vec<&String> = tree.keys().filter(|path| path.as_str() != "SKILL.md").collect();
    order.extend(tree.keys().filter(|path| path.as_str() == "SKILL.md"));
    for path in order {
        let entry = &tree[path];
        let standing = here.get(path.as_str());
        if sign(standing.map(|standing| standing.entry(path)).as_ref()) == sign(Some(entry)) {
            files.insert(path.clone(), standing.cloned().unwrap_or_default());
            continue;
        }
        // A file where a folder goes, or the other way round: moved aside
        // first, as it is.
        disk::make_way(folder, path, entry.is_folder(), aside)?;
        if entry.is_folder() {
            fastctx_platform::disk::create_dir_all(folder.join(path))?;
            files.insert(path.clone(), Noted::default());
            continue;
        }
        let bytes = match texts.get(path) {
            Some(text) => text.clone(),
            None => match version.files.get(path) {
                Some((_, held)) => replica.bytes(held).map_err(std::io::Error::other)?,
                None => continue,
            },
        };
        let expected = standing.and_then(|standing| standing.digest.clone());
        match disk::write(&folder.join(path), &bytes, entry.executable, expected.as_deref()) {
            Ok((noted, displaced)) => {
                if let Some(displaced) = displaced {
                    raced.push((path.clone(), displaced));
                }
                files.insert(path.clone(), noted);
            }
            Err(error) if matches!(error.raw_os_error(), Some(32 | 33)) && cfg!(windows) => whole = false,
            Err(error) => return Err(error),
        }
    }
    for (path, standing) in here {
        if tree.contains_key(path) || standing.digest.is_none() {
            continue;
        }
        // Only recased by the tree, on a file system that does not tell
        // cases apart: it is the file just written, given the tree's case in
        // one move where it does not have it yet.
        if let Some(recased) = super::write_out::recased(tree, path)
            && disk::same_file(&folder.join(path), &folder.join(recased))
        {
            let _ = fastctx_platform::disk::rename(folder.join(path), folder.join(recased));
            continue;
        }
        disk::remove_left(&folder.join(path))?;
    }
    let folders: BTreeSet<String> =
        tree.iter().filter(|(_, entry)| entry.is_folder()).map(|(path, _)| path.clone()).collect();
    disk::prune(folder, &folders)?;
    Ok((files, whole))
}
