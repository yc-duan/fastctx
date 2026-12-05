//! What other programs write into the files of documents is taken in as each
//! document's next version (`design-3`, 收改动). A file found changed since
//! this computer last wrote it is read whole, and its text, LF-ended and
//! without a byte order mark, becomes an edit of what this computer last
//! wrote there: kept, then sent to the hub, and merged line by line with a
//! version written meanwhile. The baseline is that text, never a guess.
//!
//! What cannot be taken in is kept aside (`unsaved`) and said, and the file
//! holds the latest version again. Where a command waits for its answer, a
//! version written meanwhile is not taken over: the command is told to make
//! its change again on the latest. Where no one waits (a person's editor, a
//! job that ended later), what was written becomes the latest version and
//! the one before stays among its versions, as an edit made offline does.
//! What came of each is told the conversations the document is of
//! (`told`), and the log.
//!
//! A note whose file is gone or emptied, and stays so, is retired as the
//! version this computer saw; a new `.md` file in a folder of notes is a new
//! note. Nothing is guessed of renames: one gone and one new are one retired
//! and one new. A machine shared whole takes nothing in: one who may run
//! commands there may not write its owner's records, and its files are put
//! back as before.

use super::{
    bodies::Text,
    files,
    state::{self, Copy, Pending, Projected, Route},
    sync, unsaved, writing,
};
use crate::Node;
use crate::town::caller::Caller;
use fastctx_types::{
    access::HubId,
    history::{self, Author, HistoryCall},
    project::Stamp,
    replicas::Document,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Whether a command waits for what is found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Answering {
    /// A command's answer says what came of each document, and what was
    /// written over a version written meanwhile is not taken over it.
    Command,
    /// No one waits: what was written becomes the latest version.
    Nobody,
}

/// How long a note's file stays gone or empty before it is retired.
const GONE_FOR: std::time::Duration = std::time::Duration::from_secs(2);

/// What a look at a document's file found.
enum Found {
    /// It holds what this computer last wrote there.
    Intact,
    /// It is being written, or is no file: looked at again later.
    Moving,
    /// It is gone.
    Gone,
    /// What it holds, read whole.
    Bytes(Vec<u8>),
}

/// Whether this computer is shared whole on the network of `hub`.
pub(crate) fn shared_whole(node: &Node, hub: &HubId) -> bool {
    node.link_of(hub).is_some_and(|link| {
        let view = link.view();
        view.directory.shares.iter().any(|share| share.machine == view.me)
    })
}

/// Takes in what other programs wrote into the files of every document kept
/// here, and the new notes they wrote. `thorough` reads every file whatever
/// its length and time say: a file rewritten keeping both is seen only so.
pub(crate) async fn take_in(node: &Arc<Node>, answering: Answering, thorough: bool) -> Result<(), String> {
    state::loaded(node).await.map_err(|error| error.to_string())?;
    for slot in node.replicas.state.slots() {
        // A document a writer holds is taken in by that writer itself.
        let Ok(mut copy) = slot.try_lock() else { continue };
        if let Err(error) = one(node, &mut copy, answering, thorough).await {
            node.log.line(format_args!("taking in {}: {error}", copy.path.display()));
        }
    }
    for path in new_notes(node).await {
        let slot = match writing::adopt(node, &path).await {
            Ok(Some(slot)) => slot,
            Ok(None) => continue,
            Err(failure) => {
                node.log.line(format_args!("taking in the new note {}: {}", path.display(), failure.message));
                continue;
            }
        };
        let Ok(mut copy) = slot.try_lock() else { continue };
        if let Err(error) = one(node, &mut copy, answering, false).await {
            node.log.line(format_args!("taking in {}: {error}", copy.path.display()));
        }
    }
    crate::town::description_intake::take_in_all(node, answering).await;
    Ok(())
}

/// Keeps `bytes`, written as the file `file` of the document `id` and not
/// taken in, aside; where it is (`unsaved`).
pub(crate) fn keep_aside(
    world: &fastctx_types::layout::WorldDir,
    id: &str,
    file: &Path,
    bytes: &[u8],
) -> std::io::Result<PathBuf> {
    unsaved::keep(world, id, file, bytes)
}

/// Takes in what other programs wrote into the files at `paths`, those of
/// documents kept here, as a command waits to read them.
pub(crate) async fn take_in_paths(node: &Arc<Node>, paths: &[PathBuf]) -> Result<(), String> {
    state::loaded(node).await.map_err(|error| error.to_string())?;
    for path in paths {
        let native = fastctx_platform::local_path(path).map_err(|error| error.to_string())?;
        let actual = fastctx_hands::files::canonical_path(&native).map_err(|error| error.to_string())?;
        let Some(slot) = node.replicas.state.at(&native).or_else(|| node.replicas.state.at(&actual)) else { continue };
        // A document being written may be waiting on the hub: its reader gets
        // the file as it stands rather than waiting with it.
        let Ok(mut copy) = tokio::time::timeout(std::time::Duration::from_secs(2), slot.lock()).await else { continue };
        if let Err(error) = one(node, &mut copy, Answering::Command, false).await {
            node.log.line(format_args!("taking in {}: {error}", copy.path.display()));
        }
    }
    Ok(())
}

/// Takes in what another program wrote into the copy's file, before this
/// computer writes there itself: a newer version come from elsewhere, or an
/// edit (`design-3`, 3.2.12).
pub(crate) async fn before_writing(node: &Arc<Node>, copy: &mut Copy) {
    if let Err(error) = one(node, copy, Answering::Nobody, false).await {
        node.log.line(format_args!("taking in {} before writing it: {error}", copy.path.display()));
    }
}

/// The `.md` files in the folders of notes kept here that no document is at.
async fn new_notes(node: &Arc<Node>) -> Vec<PathBuf> {
    let folders: Vec<PathBuf> = node
        .replicas
        .state
        .folders
        .lock()
        .values()
        .filter(|folder| !shared_whole(node, &folder.account.hub))
        .map(|folder| folder.path.clone())
        .collect();
    let listed = fastctx_platform::task::blocking(move || {
        let mut found = Vec::new();
        for folder in folders {
            let Ok(entries) = fastctx_platform::disk::read_dir(&folder) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                let note = path.extension().is_some_and(|extension| extension == "md")
                    && entry.file_type().is_ok_and(|kind| kind.is_file());
                if note {
                    found.push(path);
                }
            }
        }
        Ok::<_, std::io::Error>(found)
    })
    .await
    .unwrap_or_default();
    listed.into_iter().filter(|path| node.replicas.state.at(path).is_none()).collect()
}

async fn one(node: &Arc<Node>, copy: &mut Copy, answering: Answering, thorough: bool) -> Result<(), String> {
    if !sync::enabled(node, &copy.account, &copy.head.document) || super::deleted::document(node, &copy.head.document) {
        return Ok(());
    }
    let Some(link) = node.link_of(&copy.account.hub) else { return Ok(()) };
    if !link.view().shared_records || super::publication::permitted(node, &Route::from(&*copy)).is_err() {
        return Ok(());
    }
    if shared_whole(node, &copy.account.hub) {
        return super::publication::repair(node, copy).await;
    }
    // A note found as a file, never on its hub nor written here.
    let new = copy.head.version.is_none() && copy.pending.is_empty() && copy.projected.is_none();
    let projected = match copy.projected.clone() {
        Some(projected) => projected,
        None if new => Projected { text: Text::default(), modified: None, file: None },
        // Never written here: written now.
        None => return super::publication::repair(node, copy).await,
    };
    // Retired, a document shows nothing, and is brought back in the app.
    if copy.head.retired && !copy.head.deleted && copy.pending.is_empty() {
        return super::publication::repair(node, copy).await;
    }
    let (path, held) = (copy.path.clone(), projected.clone());
    let found = fastctx_platform::task::blocking(move || look(&path, &held, thorough))
        .await
        .map_err(|error| error.to_string())?;
    let bytes = match found {
        Found::Intact | Found::Moving => return Ok(()),
        Found::Gone if new => return Ok(()),
        Found::Gone => return gone(node, copy, answering).await,
        Found::Bytes(bytes) => bytes,
    };
    if Text::of_bytes(&bytes) == projected.text {
        node.replicas.gone.lock().remove(&copy.id());
        // The same text, written again or touched: noted as it is now.
        let (path, text) = (copy.path.clone(), projected.text);
        copy.projected = Some(
            fastctx_platform::task::blocking(move || files::noted(&path, text))
                .await
                .map_err(|error| error.to_string())?,
        );
        return super::publication::save(node, copy, false, None).await;
    }
    // Kept by a release that noted no file: looked at by its text once, and
    // what is not what that release wrote is kept aside and put back, as it
    // would have been (`design-3`, 3.2.3).
    if !new && projected.file.is_none() {
        return super::publication::repair(node, copy).await;
    }
    take(node, copy, answering, &link, bytes, projected).await
}

/// What the file at `path` holds against what this computer last wrote
/// there.
fn look(path: &Path, projected: &Projected, thorough: bool) -> std::io::Result<Found> {
    if !thorough && projected.file.is_some() && files::intact(path, projected) {
        return Ok(Found::Intact);
    }
    match files::settled(path)? {
        Some(bytes) => Ok(Found::Bytes(bytes)),
        None if fastctx_platform::disk::symlink_metadata(path).is_ok() => Ok(Found::Moving),
        None => Ok(Found::Gone),
    }
}

/// `text` as a document is compared and kept: lines ended by LF alone, and
/// no byte order mark.
fn normalized(text: &str) -> String {
    text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n")
}

/// Who an edit taken in from a file is by: the user, on this machine; which
/// program wrote it is not known.
fn author(node: &Node) -> Author {
    Author {
        stamp: Stamp { by: Caller::User.writer(), on: Some(node.machine()), at: jiff::Timestamp::now() },
        host: None,
        model: None,
    }
}

/// The edit's identity, by the document, the version it was made on and its
/// text: the same text found again after a restart is the same edit.
fn submission(id: &str, base: Option<u64>, text: &str) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(&(id, base, text)).expect("plain values serialize")))
}

/// Takes `bytes`, found at the copy's file, in as its next version.
async fn take(
    node: &Arc<Node>,
    copy: &mut Copy,
    answering: Answering,
    link: &fastctx_net::link::Link,
    bytes: Vec<u8>,
    projected: Projected,
) -> Result<(), String> {
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return refuse(node, copy, &bytes, "it is not UTF-8 text").await;
    };
    let text = normalized(text);
    if matches!(copy.head.document, Document::History { .. }) && text.trim().is_empty() {
        return gone(node, copy, answering).await;
    }
    node.replicas.gone.lock().remove(&copy.id());
    if Text::of(&text) == projected.text {
        // Its line endings or byte order mark alone differ: written again as
        // the document is kept.
        return write_back(node, copy, &bytes, &text).await;
    }
    let valid = match &copy.head.document {
        Document::Plan { .. } => fastctx_types::plan::validate(&text),
        Document::History { name, .. } => history::markdown::parse(name, &text).map(|_| ()),
    };
    if let Err(why) = valid {
        return refuse(node, copy, &bytes, &why).await;
    }
    let base = copy.head.version;
    let id = submission(&copy.id(), base, &text);
    if !copy.pending.iter().any(|pending| pending.id == id) {
        let before = if projected.text.len == 0 { Text::default() } else { projected.text.clone() };
        let kept = sync::keep(node, copy, &text).await?;
        copy.pending.push(Pending {
            id: id.clone(),
            base,
            before,
            text: kept,
            edit: None,
            author: author(node),
            offline: answering == Answering::Nobody,
        });
    }
    // Kept before it is sent: found again after a restart, it is the same edit.
    super::publication::save(node, copy, false, None).await?;
    let sent = writing::flush(node, link, copy).await;
    let waiting = copy.pending.iter().any(|pending| pending.id == id);
    let said = match sent {
        Ok(()) => {
            let hub = sync::text(node, copy, &copy.body.clone()).await?;
            let version = copy.head.version.map_or_else(String::new, |version| format!(" as version {version}"));
            if hub == text {
                format!("written by another program; taken in{version}")
            } else {
                format!("written by another program and merged with what was written meanwhile; taken in{version}")
            }
        }
        Err(error) if waiting => {
            for pending in &mut copy.pending {
                pending.offline = true;
            }
            node.log.line(format_args!("keeping an edit of {} for its hub: {error}", copy.path.display()));
            "written by another program; kept here, and its hub takes it when this computer is connected".to_string()
        }
        Err(why) => {
            let kept = fastctx_platform::task::blocking({
                let (world, id, path, bytes) = (node.world.clone(), copy.id(), copy.path.clone(), bytes.clone());
                move || unsaved::keep(&world, &id, &path, &bytes)
            })
            .await
            .map_err(|error| error.to_string())?;
            let latest = copy
                .head
                .version
                .map_or_else(|| "the latest version".to_string(), |version| format!("version {version}"));
            format!(
                "not taken: {why}; what was written is kept at {}, and the file holds {latest} again: make the change again on it",
                kept.display()
            )
        }
    };
    let shown = sync::text(node, copy, &copy.effective().clone()).await?;
    write_back(node, copy, &bytes, &shown).await?;
    tell(node, copy, said);
    Ok(())
}

/// Keeps `bytes` aside, not taken in for `why`, and puts the latest version
/// back in the file; a new note never taken in is taken away.
async fn refuse(node: &Arc<Node>, copy: &mut Copy, bytes: &[u8], why: &str) -> Result<(), String> {
    let kept = fastctx_platform::task::blocking({
        let (world, id, path, bytes) = (node.world.clone(), copy.id(), copy.path.clone(), bytes.to_vec());
        move || unsaved::keep(&world, &id, &path, &bytes)
    })
    .await
    .map_err(|error| error.to_string())?;
    let never = copy.head.version.is_none() && copy.pending.is_empty();
    if never {
        let (path, written) = (copy.path.clone(), bytes.to_vec());
        fastctx_platform::task::blocking(move || match files::settled(&path)? {
            Some(now) if now == written => files::delete(&path),
            _ => Ok(()),
        })
        .await
        .map_err(|error| error.to_string())?;
        tell(node, copy, format!("not taken as a new note: {why}; what was written is kept at {}", kept.display()));
        return Ok(());
    }
    let shown = sync::text(node, copy, &copy.effective().clone()).await?;
    write_back(node, copy, bytes, &shown).await?;
    let latest =
        copy.head.version.map_or_else(|| "its latest text".to_string(), |version| format!("version {version}"));
    tell(
        node,
        copy,
        format!("not taken: {why}; what was written is kept at {}, and the file holds {latest} again", kept.display()),
    );
    Ok(())
}

/// Writes `text` into the copy's file where it still holds `written`, what
/// was read of it: written since by another program, it is taken in at the
/// next look rather than written over. What it holds is noted either way it
/// is written.
async fn write_back(node: &Arc<Node>, copy: &mut Copy, written: &[u8], text: &str) -> Result<(), String> {
    let (path, written, text) = (copy.path.clone(), written.to_vec(), text.to_string());
    let projected = fastctx_platform::task::blocking(move || -> std::io::Result<Option<Projected>> {
        match files::settled(&path)? {
            Some(now) if now == written => {}
            _ => return Ok(None),
        }
        if written == text.as_bytes() {
            return files::noted(&path, Text::of(&text)).map(Some);
        }
        files::replace(&path, &text).map(Some)
    })
    .await
    .map_err(|error| error.to_string())?;
    if let Some(projected) = projected {
        copy.projected = Some(projected);
    }
    super::publication::save(node, copy, false, None).await
}

/// The copy's file is gone, or emptied: a note that stays so is retired as
/// the version this computer saw; a plan, which is not retired, is written
/// again, as is a note whose whole folder is gone or which has edits waiting.
async fn gone(node: &Arc<Node>, copy: &mut Copy, answering: Answering) -> Result<(), String> {
    let Document::History { scope, name } = copy.head.document.clone() else {
        super::publication::repair(node, copy).await?;
        tell(node, copy, "removed; a plan is not removed, and its file holds it again".to_string());
        return Ok(());
    };
    let folder_kept = copy.path.parent().is_some_and(|folder| fastctx_platform::disk::is_dir(folder));
    let Some(version) = copy.head.version.filter(|_| folder_kept && copy.pending.is_empty()) else {
        return super::publication::repair(node, copy).await;
    };
    let id = copy.id();
    let first = *node.replicas.gone.lock().entry(id.clone()).or_insert_with(std::time::Instant::now);
    if first.elapsed() < GONE_FOR {
        if answering == Answering::Nobody {
            return Ok(());
        }
        tokio::time::sleep(GONE_FOR.saturating_sub(first.elapsed())).await;
        let (path, held) = (
            copy.path.clone(),
            copy.projected.clone().unwrap_or_else(|| Projected { text: Text::default(), modified: None, file: None }),
        );
        let again = fastctx_platform::task::blocking(move || look(&path, &held, true))
            .await
            .map_err(|error| error.to_string())?;
        let still = match again {
            Found::Gone => true,
            Found::Bytes(bytes) => std::str::from_utf8(&bytes).is_ok_and(|text| text.trim().is_empty()),
            Found::Intact | Found::Moving => false,
        };
        if !still {
            return Ok(());
        }
    }
    node.replicas.gone.lock().remove(&id);
    let request = HistoryCall::Retire { scope: writing::history_scope(scope), name, expected: version };
    match crate::history::api::call(node, &Caller::User, request).await {
        Ok(_) => {
            tell(node, copy, format!("removed; version {version} is retired, and can be brought back in the app"));
            Ok(())
        }
        Err(failure) => {
            super::publication::repair(node, copy).await?;
            tell(node, copy, format!("not removed: {}; the file holds the latest version again", failure.message));
            Ok(())
        }
    }
}

/// Tells the conversations the copy's document is of, and the log, what
/// came of its file.
fn tell(node: &Node, copy: &Copy, said: String) {
    let line = format!("{}: {said}", copy.path.display());
    node.log.line(format_args!("{line}"));
    node.replicas.told.push(&copy.head.document, line);
}

/// Looks for what other programs wrote, every minute while commands run
/// here and every ten minutes otherwise, and reads every file whole as the
/// node starts and once a day. A drill may have it look as often as
/// `FASTCTX_LAB_TAKE_IN_SECONDS` says.
pub(crate) fn start(node: &Arc<Node>) {
    let node = Arc::downgrade(node);
    let lab = std::env::var("FASTCTX_LAB_TAKE_IN_SECONDS").ok().and_then(|seconds| seconds.parse::<u64>().ok());
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut thorough_at: Option<std::time::Instant> = None;
            loop {
                let Some(alive) = node.upgrade() else { return };
                let thorough =
                    thorough_at.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(24 * 60 * 60));
                if thorough {
                    thorough_at = Some(std::time::Instant::now());
                    let world = alive.world.clone();
                    if let Err(error) = fastctx_platform::task::blocking(move || unsaved::prune(&world)).await {
                        alive.log.line(format_args!("letting go of what was kept aside a week ago: {error}"));
                    }
                }
                if let Err(error) = alive.replicas.repairs.run(|| take_in(&alive, Answering::Nobody, thorough)).await {
                    alive.log.line(format_args!("taking in what other programs wrote: {error}"));
                }
                let busy = crate::jobs::lately(&alive, std::time::Duration::from_secs(10 * 60));
                drop(alive);
                let every = lab.unwrap_or(if busy { 60 } else { 600 });
                tokio::time::sleep(std::time::Duration::from_secs(every)).await;
            }
        }
    });
}
