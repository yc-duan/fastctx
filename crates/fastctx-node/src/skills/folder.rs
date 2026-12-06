//! The account's skills as folders any program may change (`design-3`, 3.3,
//! 3.4). On each computer its owner account owns — registered to it, and the
//! account logged in there — every skill the account keeps is a folder under
//! `~/.fastctx/skills/` (another network's under `skills.<network>/`), written
//! from this computer's replica of the account's records once a version is
//! whole here, a file at a time. What another program changes in a folder is
//! taken in as the skill's next version, merged by file and by line with a
//! version written meanwhile; a new folder with a `SKILL.md` is a new skill,
//! and a folder gone and staying gone is taken down. The whole folder of
//! skills gone is written again, not taken down. A machine shared whole is
//! given its owner's skills and takes nothing in: what changes there is kept
//! aside and written back.

mod disk;
mod merge;
mod replica;
mod state;
mod take_in;
mod write_out;

use crate::Node;
use fastctx_net::link::Link;
use fastctx_platform::sync::Mutex;
use fastctx_types::AccountName;
use fastctx_types::access::HubAccount;
use fastctx_types::skill_files::{Reply, Request};
use fastctx_types::skill_tree::{self, Head};
pub(crate) use replica::object_of;
use replica::{Replica, Version};
use state::{Root, Written};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use take_in::{Outcome, Place, blocking};

/// How long a skill's folder stays gone before the skill is taken down: a
/// pass that finds one gone looks again this long after, with a moment more.
const GONE_FOR: Duration = Duration::from_secs(2);
const LOOK_AGAIN: Duration = Duration::from_millis(2500);
/// How long writes in the folders rest before the pass they wake: a save is
/// often several writes.
const SETTLE: Duration = Duration::from_millis(1500);

/// What the node keeps of the folders between passes.
#[derive(Default)]
pub(crate) struct Folders {
    wake: tokio::sync::Notify,
    /// When each skill's folder was first found gone.
    gone: Mutex<HashMap<PathBuf, Instant>>,
    /// What was said of a folder not taken in as it stands, said once until
    /// it changes.
    said: Mutex<HashMap<PathBuf, String>>,
    /// One pass at a time.
    running: tokio::sync::Mutex<()>,
}

/// Something of the account's skills may have moved here: a pass soon.
pub(crate) fn poke(node: &Node) {
    node.skill_folders.wake.notify_one();
}

/// A pass now, as a command is about to read a skill.
pub(crate) async fn settle(node: &Arc<Node>) {
    pass(node).await;
}

/// Passes over the folders as the node starts, whenever something of the
/// skills moved here, a moment after a program writes in them, a moment
/// after one found a skill's folder gone, and every minute while commands
/// run here, ten otherwise. A drill may have it pass as often as
/// `FASTCTX_LAB_TAKE_IN_SECONDS` says.
pub(crate) fn start(node: &Arc<Node>) {
    let node = Arc::downgrade(node);
    let lab = std::env::var("FASTCTX_LAB_TAKE_IN_SECONDS").ok().and_then(|seconds| seconds.parse::<u64>().ok());
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut watch = Watch::start(node.clone());
            loop {
                let Some(alive) = node.upgrade() else { return };
                pass(&alive).await;
                watch.follow(&alive).await;
                let busy = crate::jobs::lately(&alive, Duration::from_secs(10 * 60));
                let gone = !alive.skill_folders.gone.lock().is_empty();
                let every =
                    if gone { LOOK_AGAIN } else { Duration::from_secs(lab.unwrap_or(if busy { 60 } else { 600 })) };
                let woken = alive.clone();
                drop(alive);
                let _ = tokio::time::timeout(every, woken.skill_folders.wake.notified()).await;
            }
        }
    });
}

/// What a program writes in the folders wakes a pass once its writes rest,
/// rather than the next pass on the clock; where a folder cannot be watched,
/// it is looked at every two seconds instead (`fastctx_watch`). A machine
/// shared whole takes nothing in, and is not watched.
struct Watch {
    changed: tokio::sync::mpsc::UnboundedSender<()>,
    watcher: Option<fastctx_watch::Watcher>,
    /// Each folder watched, and what it was to its file system then: a
    /// folder deleted and written again is another one, which a watch on
    /// the one before no longer sees (on Windows it holds the deleted one
    /// open, and no new one is made under its name until it lets go).
    folders: BTreeMap<PathBuf, Option<(u64, u64)>>,
}

impl Watch {
    fn start(node: Weak<Node>) -> Self {
        let (changed, mut changes) = tokio::sync::mpsc::unbounded_channel::<()>();
        fastctx_platform::task::spawn(async move {
            while changes.recv().await.is_some() {
                loop {
                    match tokio::time::timeout(SETTLE, changes.recv()).await {
                        Ok(Some(())) => continue,
                        Ok(None) => return,
                        Err(_) => break,
                    }
                }
                let Some(alive) = node.upgrade() else { return };
                poke(&alive);
            }
        });
        Self { changed, watcher: None, folders: BTreeMap::new() }
    }

    /// Watches the folders this computer keeps as a pass left them, anew
    /// where they are other than those watched, or another folder stands
    /// under a name watched; a folder watched anew is passed over at once.
    /// A folder not there is not made here, which would stand for every
    /// skill's folder gone: the pass writes it again, and meanwhile the
    /// folder above it is watched for it.
    async fn follow(&mut self, node: &Arc<Node>) {
        let mut folders = BTreeMap::new();
        for (link, account, opened) in owned(node) {
            if crate::replicas::intake::shared_whole(node, &link.membership().id) {
                continue;
            }
            if let Ok(place) = crate::user_files::place_of(node, &link, &account, opened).await {
                let dir = place.dir("skills");
                let identity = fastctx_platform::disk::identity(&dir).ok();
                folders.insert(dir, identity);
            }
        }
        if folders == self.folders && (self.watcher.is_some() || folders.is_empty()) {
            return;
        }
        let again = self.watcher.is_some();
        // The watch before lets go first: on Windows it holds a deleted
        // folder open, and no new one can be made under its name till then.
        self.watcher = None;
        if folders.is_empty() {
            self.folders = folders;
            return;
        }
        let changed = self.changed.clone();
        // What the folder above tells of its other entries is no news.
        let ours: Vec<PathBuf> = folders.keys().map(|dir| comparable(dir)).collect();
        let mut watcher = fastctx_watch::Watcher::new(move |event: notify::Result<notify::Event>| {
            let within = event.as_ref().map_or(true, |event| {
                event.need_rescan() || event.paths.iter().any(|path| ours.iter().any(|dir| path.starts_with(dir)))
            });
            if within && crate::file_events::may_change(&event) {
                let _ = changed.send(());
            }
        });
        for (dir, identity) in folders.iter_mut() {
            let watched = match (fastctx_platform::disk::is_dir(dir), dir.parent()) {
                (true, _) => watcher.watch(dir, notify::RecursiveMode::Recursive),
                (false, Some(above)) if fastctx_platform::disk::is_dir(above) => {
                    watcher.watch(above, notify::RecursiveMode::NonRecursive)
                }
                (false, _) => Ok(()),
            };
            if let Err(error) = watched {
                node.log.line(format_args!("watching the skills at {}: {error}", dir.display()));
            }
            *identity = fastctx_platform::disk::identity(dir).ok();
        }
        self.watcher = Some(watcher);
        self.folders = folders;
        if again {
            poke(node);
        }
    }
}

/// A watched folder as the watcher's events name it.
fn comparable(dir: &std::path::Path) -> PathBuf {
    match (dir.parent(), dir.file_name()) {
        (Some(above), Some(name)) => {
            crate::file_events::named(above).map_or_else(|_| dir.to_path_buf(), |above| above.join(name))
        }
        _ => dir.to_path_buf(),
    }
}

/// That the account's skills are folders, as a page asking of its sources
/// is told, with the folder on this computer where it keeps them, made
/// where it is not yet so that it can be opened; none where the hub keeps
/// skills otherwise. One with skills written into it before is not made
/// empty, which would stand for every skill's folder gone: the pass writes
/// it again.
pub(crate) async fn kept(
    node: &Node,
    link: &Link,
    account: &AccountName,
) -> Option<fastctx_types::skill_files::Folders> {
    if !link.view().skill_tree {
        return None;
    }
    let hub = link.membership().id.clone();
    let opened = owned(node)
        .into_iter()
        .find(|(kept, whose, _)| kept.membership().id == hub && whose == account)
        .map(|(_, _, opened)| opened);
    let mut here = None;
    if let Some(opened) = opened
        && let Ok(place) = crate::user_files::place_of(node, link, account, opened).await
    {
        let root = Root::of(&place);
        let dir = root.dir.clone();
        let made = fastctx_platform::task::blocking(move || -> std::io::Result<bool> {
            if fastctx_platform::disk::is_dir(&root.dir) {
                return Ok(false);
            }
            if root.load()?.is_empty() {
                fastctx_platform::disk::create_dir_all(&root.dir)?;
                return Ok(false);
            }
            Ok(true)
        })
        .await;
        match made {
            Ok(again) => {
                if again {
                    poke(node);
                }
                here = Some(crate::world::native(&dir));
            }
            Err(error) => node.log.line(format_args!("the folder of skills at {}: {error}", dir.display())),
        }
    }
    Some(fastctx_types::skill_files::Folders { here })
}

/// The networks whose owner account's skills this computer keeps: a hub
/// that keeps skills as trees, this computer registered to the account and
/// the account logged in here.
fn owned(node: &Node) -> Vec<(Arc<Link>, AccountName, i64)> {
    crate::user_files::owned(node).into_iter().filter(|(link, _, _)| link.view().skill_tree).collect()
}

async fn pass(node: &Arc<Node>) {
    let _one = node.skill_folders.running.lock().await;
    for (link, account, opened) in owned(node) {
        if let Err(error) = network(node, &link, &account, opened).await {
            node.log.line(format_args!("keeping the skills of {account} as folders: {error}"));
        }
    }
}

/// Says `said` of the skill `name` of `whose`: in the log, and to the next
/// command of a conversation working for that account.
fn tell(node: &Node, whose: &HubAccount, folder: &std::path::Path, said: &str) {
    let line = format!("{}: {said}", folder.display());
    node.log.line(format_args!("{line}"));
    node.replicas.told.push_account(whose, line);
}

/// Keeps `bytes`, what stood at `path` in the folder of `name`, aside under
/// `world/unsaved/`; where, or why not.
fn keep(node: &Node, root: &Root, name: &str, path: &str, bytes: &[u8]) -> String {
    match keep_now(node, root, name, path, bytes) {
        Ok(said) => said,
        Err(error) => format!("{path} could not be kept: {error}"),
    }
}

/// Keeps `bytes`, what stood at `path` in the folder of `name`, aside now:
/// what to say of where.
fn keep_now(node: &Node, root: &Root, name: &str, path: &str, bytes: &[u8]) -> std::io::Result<String> {
    let file = root.folder(name).join(path);
    let kept = crate::replicas::intake::keep_aside(&node.world, &format!("skill:{name}"), &file, bytes)?;
    Ok(format!("{path} kept at {}", kept.display()))
}

/// The folders of one network's owner account: taken in, then written out.
async fn network(node: &Arc<Node>, link: &Arc<Link>, account: &AccountName, opened: i64) -> Result<(), String> {
    let Some(assets) = node.assets.as_ref() else { return Ok(()) };
    let hub = link.membership().id.clone();
    let scope = fastctx_types::assets::records_key(hub.as_str(), account, opened);
    let replica = Replica::new(assets.library.clone(), scope);
    let held = {
        let replica = replica.clone();
        blocking(move || Ok(replica.held())).await?
    };
    if !held {
        return Ok(());
    }
    let root = Root::of(&crate::user_files::place_of(node, link, account, opened).await?);
    let whose = HubAccount { hub: hub.clone(), account: account.clone() };
    let shared = crate::replicas::intake::shared_whole(node, &hub);
    let place = Place { node, link, account, root: &root, replica: &replica };
    if !fastctx_platform::disk::is_dir(&root.dir) {
        // The whole folder of skills gone: each skill is written again,
        // none taken down.
        node.skill_folders.gone.lock().retain(|folder, _| !folder.starts_with(&root.dir));
        let forgetting = Root { dir: root.dir.clone(), state: root.state.clone() };
        blocking(move || forgetting.forget_all().map_err(|error| error.to_string())).await?;
    } else if !shared {
        take_in_all(&place, &whose).await?;
    }
    write_out_all(&place, &whose, shared).await
}

/// The folders under the skills' folder that may be skills: no hidden one,
/// none left alone; those whose names cannot be a skill's are said once.
/// None where the folder cannot be read, as while it is being deleted:
/// nothing of it is then taken for gone.
fn folders(node: &Node, root: &Root, whose: &HubAccount) -> Option<Vec<String>> {
    let entries = match fastctx_platform::disk::read_dir(&root.dir) {
        Ok(entries) => entries,
        Err(error) => {
            node.log.line(format_args!("reading the skills at {}: {error}", root.dir.display()));
            return None;
        }
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let real = fastctx_platform::disk::symlink_metadata(entry.path())
            .is_ok_and(|kind| kind.is_dir() && !fastctx_platform::owned_directory::is_link(&kind));
        if !real || name.starts_with('.') || disk::ignored(&name, true) {
            continue;
        }
        if !skill_tree::valid_name(&name) {
            said_once(node, whose, &entry.path(), skill_tree::words::NAME);
            continue;
        }
        names.push(name);
    }
    Some(names)
}

/// Says `said` of `folder` unless it was said of it last.
fn said_once(node: &Node, whose: &HubAccount, folder: &std::path::Path, said: &str) {
    let fresh = node.skill_folders.said.lock().insert(folder.to_path_buf(), said.to_string()).as_deref() != Some(said);
    if fresh {
        tell(node, whose, folder, &format!("not taken in: {said}"));
    }
}

/// Takes in what changed in every folder, and takes down the skills whose
/// folders stayed gone.
async fn take_in_all(place: &Place<'_>, whose: &HubAccount) -> Result<(), String> {
    let (node, root) = (place.node, place.root);
    let written = {
        let root = Root { dir: root.dir.clone(), state: root.state.clone() };
        blocking(move || root.load().map_err(|error| error.to_string())).await?
    };
    let Some(on_disk) = folders(node, root, whose) else { return Ok(()) };
    for name in &on_disk {
        let folder = root.folder(name);
        node.skill_folders.gone.lock().remove(&folder);
        let before = written.get(name);
        // Being brought to a version: finished first (`write_out`).
        if before.is_some_and(|before| before.writing.is_some()) {
            continue;
        }
        match take_in::one(place, name, before).await {
            Outcome::Same(now) => {
                if Some(&now) != before {
                    save(root, now).await?;
                }
            }
            Outcome::Taken(now, said, kept) => {
                let kept: Vec<String> = kept.iter().map(|(path, bytes)| keep(node, root, name, path, bytes)).collect();
                save(root, now).await?;
                node.skill_folders.said.lock().remove(&folder);
                let said = if kept.is_empty() { said } else { format!("{said}; {}", kept.join("; ")) };
                tell(node, whose, &folder, &said);
            }
            Outcome::Later(why) => {
                if before.is_none() && why == skill_tree::words::NEEDS_SKILL_MD {
                    continue;
                }
                node.log.line(format_args!("{}: taken in later: {why}", folder.display()));
            }
            Outcome::Refused(why) => {
                let Some(before) = before else {
                    said_once(node, whose, &folder, &why);
                    continue;
                };
                // Written back with the latest version, what was refused kept
                // aside as it is written over (`write_out::bring`).
                tell(node, whose, &folder, &format!("not taken: {why}; the folder holds the latest version again"));
                let mut stale = before.clone();
                stale.version = 0;
                save(root, stale).await?;
            }
        }
    }
    // Gone and staying gone: taken down as the version this computer wrote.
    for (name, before) in &written {
        if on_disk.contains(name) {
            continue;
        }
        // To be written again with a version that came since (`stale`): it
        // comes back with that, and is not taken down before, whatever
        // stands then.
        if before.version == 0 {
            continue;
        }
        let folder = root.folder(name);
        let first = *node.skill_folders.gone.lock().entry(folder.clone()).or_insert_with(Instant::now);
        if first.elapsed() < GONE_FOR {
            continue;
        }
        node.skill_folders.gone.lock().remove(&folder);
        let request = Request::Retire { name: name.clone(), version: before.version };
        match place.link.skill_files(place.account, request).await {
            Ok(Reply::Committed { head }) if head.retired => {
                let root = Root { dir: root.dir.clone(), state: root.state.clone() };
                let name = name.clone();
                blocking(move || root.forget(&name).map_err(|error| error.to_string())).await?;
                tell(
                    node,
                    whose,
                    &folder,
                    &format!("removed; version {} is taken down, and can be brought back", before.version),
                );
            }
            Ok(Reply::Behind { head: Some(head), .. }) => {
                let mut stale = before.clone();
                stale.version = 0;
                save(root, stale).await?;
                tell(
                    node,
                    whose,
                    &folder,
                    &format!("removed here, and changed elsewhere since: version {} is written again", head.version),
                );
            }
            Ok(_) => {}
            Err(error) => node.log.line(format_args!("{}: taking down: {error}", folder.display())),
        }
    }
    Ok(())
}

async fn save(root: &Root, written: Written) -> Result<(), String> {
    let root = Root { dir: root.dir.clone(), state: root.state.clone() };
    blocking(move || root.save(&written).map_err(|error| error.to_string())).await
}

/// The skills the replica holds that are written out: every tree not taken
/// down, and every skill still kept as one record that no tree is named as.
async fn live(replica: &Replica) -> Result<(Vec<Head>, Vec<Version>), String> {
    let replica = replica.clone();
    blocking(move || {
        let heads = replica.heads()?;
        let trees: std::collections::BTreeSet<String> =
            heads.iter().map(|head| fastctx_types::skill_files::path_key(&head.name)).collect();
        let records = replica
            .records()?
            .into_iter()
            .filter(|version| !trees.contains(&fastctx_types::skill_files::path_key(&version.head.name)))
            .collect();
        Ok((heads, records))
    })
    .await
}

/// Writes every skill out at its newest version whole here, and takes away
/// the folders of skills taken down or gone. On a machine shared whole each
/// folder is brought back to its version whatever changed there.
async fn write_out_all(place: &Place<'_>, whose: &HubAccount, shared: bool) -> Result<(), String> {
    let (node, root, replica) = (place.node, place.root, place.replica);
    let (heads, records) = live(replica).await?;
    let mut written = {
        let root = Root { dir: root.dir.clone(), state: root.state.clone() };
        blocking(move || root.load().map_err(|error| error.to_string())).await?
    };
    let mut wanted: Vec<Version> = records;
    let mut retired: Vec<Head> = Vec::new();
    let standing: std::collections::BTreeSet<String> =
        heads.iter().filter(|head| !head.retired).map(|head| head.skill.clone()).collect();
    for head in heads {
        if head.retired {
            retired.push(head);
            continue;
        }
        // Renamed since written: the folder moves with it.
        if !written.contains_key(&head.name)
            && let Some((old, _)) =
                written.iter().find(|(_, before)| before.skill == head.skill && !head.skill.is_empty())
        {
            let old = old.clone();
            renamed(root, &old, &head.name, &mut written).await?;
        }
        // Another skill under the name since is due whatever its version.
        let current = written.get(&head.name);
        let due = current.is_none_or(|before| {
            before.writing.is_some() || before.version < head.version || before.skill != head.skill || shared
        });
        if !due {
            continue;
        }
        let replica = replica.clone();
        match blocking(move || replica.version(&head)).await? {
            Some(version) => wanted.push(version),
            None => continue,
        }
    }
    for version in wanted {
        let name = version.head.name.clone();
        let before = written.get(&name).cloned();
        if before.as_ref().is_some_and(|before| {
            before.version >= version.head.version
                && before.skill == version.head.skill
                && before.writing.is_none()
                && !shared
        }) {
            continue;
        }
        // What the folder held that is written over is kept aside before it
        // is, whether or not all of the version goes in.
        let brought = {
            let (root, replica, version) =
                (Root { dir: root.dir.clone(), state: root.state.clone() }, replica.clone(), version.clone());
            let (before, owner, name) = (before.clone(), node.clone(), name.clone());
            blocking(move || {
                let mut moved = Vec::new();
                let mut kept = Vec::new();
                let known = before.as_ref().map(|before| before.files.clone()).unwrap_or_default();
                let done = write_out::bring(
                    &root,
                    &replica,
                    &version,
                    before.as_ref(),
                    &mut |path, bytes| {
                        kept.push(keep_now(&owner, &root, &name, path, &bytes)?);
                        Ok(())
                    },
                    &mut |at, standing| {
                        let named = at.rsplit('/').next().unwrap_or(at);
                        let id = format!("skill:{name}");
                        let to = crate::replicas::intake::set_aside(&owner.world, &id, standing, named)?;
                        // Said only where it holds more than was written here before.
                        if !disk::as_written(&to, at, &known) {
                            moved.push(format!("{at} kept at {}", to.display()));
                        }
                        Ok(())
                    },
                );
                Ok((done.map_err(|error| error.to_string()), kept, moved))
            })
            .await
        };
        let (done, kept, mut said) = match brought {
            Ok(brought) => brought,
            Err(error) => {
                node.log.line(format_args!("{}: writing version: {error}", root.folder(&name).display()));
                continue;
            }
        };
        said.extend(kept);
        match done {
            Ok((now, _whole)) => {
                written.insert(name.clone(), now);
            }
            Err(error) => node.log.line(format_args!(
                "{}: writing version {}: {error}",
                root.folder(&name).display(),
                version.head.version
            )),
        }
        if !said.is_empty() {
            tell(
                node,
                whose,
                &root.folder(&name),
                &format!("written over by version {}: {}", version.head.version, said.join("; ")),
            );
        }
    }
    // Taken down, deleted, or no longer the account's: the folder goes.
    let live: std::collections::BTreeSet<String> = written.keys().cloned().collect();
    for name in live {
        let Some(before) = written.get(&name).cloned() else { continue };
        // The same skill taken down at a version this computer wrote or
        // after (one brought back here since the replica last heard stays),
        // or another made under its name since and taken down while this
        // one stands nowhere in the replica (one renamed onto the name is not
        // taken away by the other's late word).
        let down = retired.iter().any(|head| {
            if !before.skill.is_empty() && head.skill == before.skill {
                head.version >= before.version
            } else {
                head.name == name && !standing.contains(&before.skill)
            }
        });
        if !down && !gone_at_hub(place, &before).await {
            continue;
        }
        let taken = {
            let root = Root { dir: root.dir.clone(), state: root.state.clone() };
            let (before, owner, name) = (before.clone(), node.clone(), name.clone());
            blocking(move || {
                // Kept aside before it is taken away, and nothing is where
                // that fails.
                let mut said = Vec::new();
                write_out::take_away(&root, &before, &mut |path, bytes| {
                    said.push(keep_now(&owner, &root, &name, path, &bytes)?);
                    Ok(())
                })
                .map(|()| said)
                .map_err(|error| error.to_string())
            })
            .await
        };
        let said = match taken {
            Ok(said) => said,
            Err(error) => {
                node.log.line(format_args!("{}: taking away: {error}", root.folder(&name).display()));
                continue;
            }
        };
        written.remove(&name);
        if !said.is_empty() {
            tell(node, whose, &root.folder(&name), &format!("taken down elsewhere: {}", said.join("; ")));
        }
    }
    Ok(())
}

/// Whether the skill `before` wrote out is gone at the hub: its tree not in
/// the replica, and the hub saying no skill of its number is named as it
/// was. A tree committed here and not yet come back is not gone.
async fn gone_at_hub(place: &Place<'_>, before: &Written) -> bool {
    let replica = place.replica.clone();
    let (skill, name) = (before.skill.clone(), before.name.clone());
    let listed = blocking(move || {
        let heads = replica.heads()?;
        let trees = heads.iter().any(|head| (!skill.is_empty() && head.skill == skill) || head.name == name);
        let records = replica.records()?.iter().any(|version| version.head.name == name);
        Ok(trees || records)
    })
    .await;
    if !matches!(listed, Ok(false)) {
        return false;
    }
    match place.link.skill_files(place.account, Request::Tree { name: before.name.clone() }).await {
        Ok(Reply::Tree { head: None, .. }) => true,
        Ok(Reply::Tree { head: Some(head), .. }) => {
            !before.skill.is_empty() && head.skill != before.skill && !head.skill.is_empty()
        }
        _ => false,
    }
}

/// The folder of the skill written as `old` moved to `new`, and what was
/// written of it with it.
async fn renamed(root: &Root, old: &str, new: &str, written: &mut BTreeMap<String, Written>) -> Result<(), String> {
    let Some(mut before) = written.remove(old) else { return Ok(()) };
    let (from, to) = (root.folder(old), root.folder(new));
    let state = Root { dir: root.dir.clone(), state: root.state.clone() };
    let (old, new) = (old.to_string(), new.to_string());
    before.name = new.clone();
    let moved = before.clone();
    blocking(move || {
        if fastctx_platform::disk::symlink_metadata(&from).is_ok()
            && fastctx_platform::disk::symlink_metadata(&to).is_err()
        {
            fastctx_platform::disk::rename(&from, &to).map_err(|error| error.to_string())?;
        }
        state.forget(&old).map_err(|error| error.to_string())?;
        state.save(&moved).map_err(|error| error.to_string())
    })
    .await?;
    written.insert(new, before);
    Ok(())
}

/// The folder the skills of `whose` are kept in on this computer, as a
/// conversation is told it; none where this computer keeps none of them.
/// Reads what the folders are bound to, so it runs off the async threads.
pub(crate) fn kept_at(node: &Node, whose: &HubAccount) -> Option<String> {
    let (link, account, opened) = owned(node)
        .into_iter()
        .find(|(link, account, _)| *account == whose.account && link.membership().id == whose.hub)?;
    let world = node.world.path();
    let home = world.parent()?;
    let binding = crate::user_files::Binding { hub: whose.hub.to_string(), account: account.to_string(), opened };
    let place = crate::user_files::place(world, home, &binding, link.hub_name().as_str()).ok()?;
    Some(crate::world::native(&Root::of(&place).dir))
}

/// The skill `name` of `account` as its folder on this computer holds it, a
/// pass made first: its `SKILL.md` as it is written, and where the folder
/// is. None where this computer keeps no folders of the account's skills.
pub(crate) async fn located(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    name: &str,
) -> Result<Option<(fastctx_types::skills::Skill, fastctx_types::placement::Location)>, String> {
    let Some((_, _, opened)) = owned(node)
        .into_iter()
        .find(|(owner_link, owner, _)| owner == account && owner_link.membership().id == link.membership().id)
    else {
        return Ok(None);
    };
    settle(node).await;
    let root = Root::of(&crate::user_files::place_of(node, link, account, opened).await?);
    let folder = root.folder(name);
    let file = folder.join("SKILL.md");
    let text = blocking(move || match disk::read(&file, 16 * 1024 * 1024) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    })
    .await?;
    let Some(text) = text else {
        return Err(format!(
            "the skill {name} has no folder on this computer yet: it is on its way, or there is no such skill"
        ));
    };
    let said = skill_tree::said(&text);
    let skill = fastctx_types::skills::Skill {
        name: name.to_string(),
        description: said.description,
        instructions: text,
        files: None,
    };
    let location = fastctx_types::placement::Location { machine: node.machine(), path: crate::world::native(&folder) };
    Ok(Some((skill, location)))
}
