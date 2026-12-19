//! What other programs write into the files of documents is taken in as each
//! document's next version (`design-3`, 收改动). A file found changed since
//! this computer last wrote or read it is read whole, and its text, LF-ended
//! and without a byte order mark, becomes an edit of what the file held
//! before: kept as an edit waiting for the hub, then sent and merged line by
//! line with a version written meanwhile. The baseline is that text, never a
//! guess.
//!
//! Finding and keeping are local and quick; sending waits on the hub. So a
//! command's beginning finds and keeps, and sends after it began; a command's
//! end, or its answer, waits a while for what it found to be sent, so the
//! answer can say what came of each.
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

mod sending;
use sending::send;

use super::{
    bodies::{Text, normalized},
    files,
    state::{self, Copy, Pending, Projected, Route, Slot},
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
use std::time::Duration;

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
const GONE_FOR: Duration = Duration::from_secs(2);

/// How long a command's end waits for what was found to reach the hub.
pub(crate) const SENT_WITHIN: Duration = Duration::from_millis(850);

/// The longest file of a document read to be taken in: a longer one is not
/// a document, and stays as it is.
const READ_MOST: u64 = 64 * 1024 * 1024;

/// The most edits found in a document's file that wait for its hub at once:
/// one found past them is kept aside.
const WAITING_MOST: usize = 64;

/// What a look at a document's file found.
enum Found {
    /// It holds what this computer last wrote or read there.
    Intact,
    /// It is being written, or is no file: looked at again later.
    Moving,
    /// It is gone.
    Gone,
    /// What it holds, read whole, noted as it was read.
    Read(files::Read),
}

/// What a look at a document left to do with its hub.
enum Work {
    None,
    /// Edits wait to be sent.
    Send(Option<String>),
    /// Its file is gone or emptied: retired once that stands.
    Gone,
}

/// Whether this computer is shared whole on the network of `hub`.
pub(crate) fn shared_whole(node: &Node, hub: &HubId) -> bool {
    node.link_of(hub).is_some_and(|link| {
        let view = link.view();
        view.directory.shares.iter().any(|share| share.machine == view.me)
    })
}

/// Takes in what other programs wrote into the files of every document kept
/// here, and the new notes they wrote, waiting for the hub. `thorough` reads
/// every file whatever its length and time say: a file rewritten keeping
/// both is seen only so.
pub(crate) async fn take_in(node: &Arc<Node>, answering: Answering, thorough: bool) -> Result<(), String> {
    crate::memories::files::check(node, thorough);
    let found = scan(node, answering, thorough).await?;
    send(node, found, answering, None).await;
    crate::town::description_intake::take_in_all(node, answering).await;
    Ok(())
}

/// As a command begins: what other programs wrote is found and kept, and
/// sent after the command began.
pub(super) async fn at_start(node: &Arc<Node>) -> Result<(), String> {
    let found = scan(node, Answering::Command, false).await?;
    if !found.is_empty() {
        let node = node.clone();
        fastctx_platform::task::spawn(async move { send(&node, found, Answering::Command, None).await });
    }
    Ok(())
}

/// As a command ends or is answered: what other programs wrote is found,
/// kept and sent, waited for a while so the answer can say what came of it.
/// The account's skill folders and its prompt and subagent files are passed
/// over soon after, what came of them said to the next command.
pub(crate) async fn at_end(node: &Arc<Node>) {
    crate::memories::files::check(node, false);
    crate::skills::folder::poke(node);
    crate::profile::files::poke(node);
    let changes = async {
        match scan(node, Answering::Command, false).await {
            Ok(found) if !found.is_empty() => send(node, found, Answering::Command, Some(SENT_WITHIN)).await,
            Ok(_) => {}
            Err(error) => node.log.line(format_args!("taking in what other programs wrote: {error}")),
        }
    };
    tokio::join!(changes, crate::town::description_intake::take_in_all(node, Answering::Command));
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

/// Moves the file or folder at `standing` aside, as it is, into what is kept
/// for the copy `id` as `name` (`unsaved::set_aside`).
pub(crate) fn set_aside(
    world: &fastctx_types::layout::WorldDir,
    id: &str,
    standing: &Path,
    name: &str,
) -> std::io::Result<PathBuf> {
    unsaved::set_aside(world, id, standing, name)
}

/// Takes in what other programs wrote into the files at `paths`, those of
/// documents kept here, as a command is about to read them: found and kept
/// now, sent after.
pub(crate) async fn take_in_paths(node: &Arc<Node>, paths: &[PathBuf]) -> Result<(), String> {
    state::loaded(node).await.map_err(|error| error.to_string())?;
    let mut found = Vec::new();
    for path in paths {
        let native = fastctx_platform::local_path(path).map_err(|error| error.to_string())?;
        let actual = fastctx_hands::files::canonical_path(&native).map_err(|error| error.to_string())?;
        let Some(slot) = node.replicas.state.at(&native).or_else(|| node.replicas.state.at(&actual)) else { continue };
        // A document being written may be waiting on the hub: its reader gets
        // the file as it stands rather than waiting with it.
        let Ok(mut copy) = tokio::time::timeout(Duration::from_secs(2), slot.lock()).await else { continue };
        match look_one(node, &mut copy, Answering::Command, false).await {
            Ok(Work::None) => {}
            Ok(work) => found.push((slot.clone(), work)),
            Err(error) => node.log.line(format_args!("taking in {}: {error}", copy.path.display())),
        }
    }
    if !found.is_empty() {
        let node = node.clone();
        fastctx_platform::task::spawn(async move { send(&node, found, Answering::Command, None).await });
    }
    Ok(())
}

/// Takes in what another program wrote into the copy's file, before this
/// computer writes there itself: a newer version come from elsewhere, or an
/// edit (`design-3`, 3.2.12). What cannot be taken in now is kept aside as
/// the file is written over by the publisher.
pub(crate) async fn before_writing(node: &Arc<Node>, copy: &mut Copy) {
    let done = match look_one(node, copy, Answering::Nobody, false).await {
        Ok(work) => send_one(node, copy, work, Answering::Nobody).await,
        Err(error) => Err(error),
    };
    if let Err(error) = done {
        node.log.line(format_args!("taking in {} before writing it: {error}", copy.path.display()));
    }
}

/// Looks at every document kept here and the new notes written into their
/// folders: what changed is kept as an edit waiting for its hub. The
/// documents left with something to do, and what.
async fn scan(node: &Arc<Node>, answering: Answering, thorough: bool) -> Result<Vec<(Slot, Work)>, String> {
    state::loaded(node).await.map_err(|error| error.to_string())?;
    let mut found = Vec::new();
    for slot in candidates(node, thorough).await {
        // A document a writer holds is taken in by that writer itself.
        let Ok(mut copy) = slot.try_lock() else { continue };
        if thorough && !copy.pending.is_empty() {
            super::updates::defer(node, &copy);
        }
        match look_one(node, &mut copy, answering, thorough).await {
            Ok(Work::None) => {}
            Ok(work) => found.push((slot.clone(), work)),
            Err(error) => node.log.line(format_args!("taking in {}: {error}", copy.path.display())),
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
        match look_one(node, &mut copy, answering, false).await {
            Ok(Work::None) => {}
            Ok(work) => found.push((slot.clone(), work)),
            Err(error) => node.log.line(format_args!("taking in {}: {error}", copy.path.display())),
        }
    }
    Ok(found)
}

/// Check unchanged files together on a blocking worker. This pass only
/// compares file identities. Reading a changed document still goes through
/// `look_one` and its current ownership and publication checks.
async fn candidates(node: &Arc<Node>, thorough: bool) -> Vec<Slot> {
    let slots = node.replicas.state.slots();
    if thorough || slots.is_empty() {
        return slots;
    }
    let node = node.clone();
    fastctx_platform::task::blocking(move || {
        slots
            .into_iter()
            .filter(|slot| {
                let Ok(copy) = slot.try_lock() else { return false };
                if copy.head.retired && copy.pending.is_empty() {
                    return !matches!(fastctx_platform::disk::exists(&copy.path), Ok(false));
                }
                let Some(stamp) = copy.projected.as_ref() else { return true };
                if stamp.file.is_none() || stamp.text != *copy.effective() || !files::intact(&copy.path, stamp) {
                    return true;
                }
                let mut gone = node.replicas.gone.lock();
                if !gone.is_empty() {
                    gone.remove(&copy.id());
                }
                false
            })
            .collect()
    })
    .await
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

/// Looks at the copy's file, and keeps what another program wrote there as
/// an edit waiting for the hub. Local alone: nothing waits on the hub.
async fn look_one(node: &Arc<Node>, copy: &mut Copy, answering: Answering, thorough: bool) -> Result<Work, String> {
    // Of a conversation deleted here, or gone from here with its folder: no
    // file of it was removed.
    if !sync::enabled(node, &copy.account, &copy.head.document)
        || super::deleted::document(node, &copy.head.document)
        || super::publication::moved_away(node, &copy.head.document)
    {
        return Ok(Work::None);
    }
    let Some(link) = node.link_of(&copy.account.hub) else { return Ok(Work::None) };
    if !link.view().shared_records || super::publication::permitted(node, &Route::from(&*copy)).is_err() {
        return Ok(Work::None);
    }
    if shared_whole(node, &copy.account.hub) {
        super::publication::repair(node, copy).await?;
        return Ok(Work::None);
    }
    // A note found as a file, never on its hub nor written here.
    let new = copy.head.version.is_none() && copy.pending.is_empty() && copy.projected.is_none();
    let projected = match copy.projected.clone() {
        Some(projected) => projected,
        None if new => Projected { text: Text::default(), modified: None, file: None },
        // Never written here: written now.
        None => {
            super::publication::repair(node, copy).await?;
            return Ok(Work::None);
        }
    };
    // Retired, a document shows nothing, and is brought back in the app.
    if copy.head.retired && !copy.head.deleted && copy.pending.is_empty() {
        super::publication::repair(node, copy).await?;
        return Ok(Work::None);
    }
    // Kept by a release that noted no file: looked at by its text once, and
    // what is not what that release wrote is kept aside and put back, as it
    // would have been, a file gone written again (`design-3`, 3.2.3).
    let earlier = !new && projected.file.is_none();
    let (path, held) = (copy.path.clone(), projected.clone());
    let found = fastctx_platform::task::blocking(move || look(&path, &held, thorough || earlier))
        .await
        .map_err(|error| error.to_string())?;
    let read = match found {
        Found::Intact | Found::Moving => {
            node.replicas.gone.lock().remove(&copy.id());
            return Ok(Work::None);
        }
        Found::Gone if new => return Ok(Work::None),
        Found::Gone if earlier => {
            super::publication::repair(node, copy).await?;
            return Ok(Work::None);
        }
        Found::Gone => {
            node.replicas.gone.lock().entry(copy.id()).or_insert_with(std::time::Instant::now);
            return Ok(Work::Gone);
        }
        Found::Read(read) => read,
    };
    // What the copy shows now, found there: written by this computer just
    // before it stopped, or by a program that wrote what was there already.
    // No change either way, noted as what the file holds.
    let held = Text::of_bytes(&read.bytes);
    let shown = held == *copy.effective();
    if held == projected.text || shown {
        node.replicas.gone.lock().remove(&copy.id());
        let (path, text) = (copy.path.clone(), if shown { copy.effective().clone() } else { projected.text });
        copy.projected = Some(
            fastctx_platform::task::blocking(move || files::noted(&path, text, false))
                .await
                .map_err(|error| error.to_string())?,
        );
        super::publication::save(node, copy, false, None).await?;
        return Ok(Work::None);
    }
    if earlier {
        super::publication::repair(node, copy).await?;
        return Ok(Work::None);
    }
    keep(node, copy, answering, read, projected).await
}

/// What the file at `path` holds against what this computer last wrote or
/// read there.
fn look(path: &Path, projected: &Projected, thorough: bool) -> std::io::Result<Found> {
    if !thorough && projected.file.is_some() && files::intact(path, projected) {
        return Ok(Found::Intact);
    }
    match files::settled_noted(path, READ_MOST)? {
        Some(read) => Ok(Found::Read(read)),
        None if fastctx_platform::disk::symlink_metadata(path).is_ok() => Ok(Found::Moving),
        None => Ok(Found::Gone),
    }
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

/// The edit's identity, by the document, the version it was made on, the
/// edit kept before it and its text: the same text found again after a
/// restart is the same edit, and one written back after another is not.
fn submission(id: &str, base: Option<u64>, after: Option<&str>, text: &str) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(&(id, base, after, text)).expect("plain values serialize")))
}

/// Keeps what was `read` at the copy's file as an edit waiting for the hub,
/// made on what the file held before (`projected`); the file is noted as
/// read, so the next edit is made on this one.
async fn keep(
    node: &Arc<Node>,
    copy: &mut Copy,
    answering: Answering,
    read: files::Read,
    projected: Projected,
) -> Result<Work, String> {
    let Ok(text) = std::str::from_utf8(&read.bytes) else {
        refuse(node, copy, &read.bytes, "it is not UTF-8 text").await?;
        return Ok(Work::None);
    };
    let text = normalized(text);
    if matches!(copy.head.document, Document::History { .. }) && text.trim().is_empty() {
        node.replicas.gone.lock().entry(copy.id()).or_insert_with(std::time::Instant::now);
        return Ok(Work::Gone);
    }
    node.replicas.gone.lock().remove(&copy.id());
    let named = Text::of(&text);
    if named == projected.text {
        // Its line endings or byte order mark alone differ: written again as
        // the document is kept.
        write_back(node, copy, &text).await?;
        return Ok(Work::None);
    }
    let valid = match &copy.head.document {
        Document::Plan { .. } => fastctx_types::plan::validate(&text),
        Document::History { name, .. } => history::markdown::parse(name, &text).map(|_| ()),
    };
    if let Err(why) = valid {
        refuse(node, copy, &read.bytes, &why).await?;
        return Ok(Work::None);
    }
    // The edit kept last, found again (after a restart too): kept once.
    if copy.pending.last().is_some_and(|pending| pending.text == named) {
        return Ok(Work::Send(None));
    }
    if copy.pending.len() >= WAITING_MOST {
        let why = format!("{WAITING_MOST} edits of it already wait for its hub");
        refuse(node, copy, &read.bytes, &why).await?;
        return Ok(Work::None);
    }
    // Made on what the file held before: kept as a text, or, where that text
    // was let go of by a release before, what the copy shows.
    let before = match projected.text.len {
        0 => Text::default(),
        _ if sync::text(node, copy, &projected.text).await.is_ok() => projected.text.clone(),
        _ => copy.effective().clone(),
    };
    let base = copy.head.version;
    let after = copy.pending.last().map(|pending| pending.id.clone());
    let id = submission(&copy.id(), base, after.as_deref(), &text);
    let kept = sync::keep(node, copy, &text).await?;
    copy.pending.push(Pending {
        id: id.clone(),
        base,
        before,
        text: kept.clone(),
        edit: None,
        author: author(node),
        offline: answering == Answering::Nobody,
    });
    copy.projected = Some(Projected { text: kept, modified: read.modified, file: Some(read.file) });
    // Kept before it is sent: found again after a restart, it is the same edit.
    super::publication::save(node, copy, false, None).await?;
    Ok(Work::Send(Some(id)))
}

/// Does what a look left to do: retires a note gone, or sends the waiting
/// edits and says what came of them, the latest version written into the
/// file where it still holds what was taken in.
async fn send_one(node: &Arc<Node>, copy: &mut Copy, work: Work, answering: Answering) -> Result<(), String> {
    let fresh = match work {
        Work::None => return Ok(()),
        Work::Gone => return gone(node, copy, answering).await,
        Work::Send(fresh) => fresh,
    };
    if copy.pending.is_empty() {
        return Ok(());
    }
    let Some(link) = node.link_of(&copy.account.hub) else { return Ok(()) };
    let sending: Vec<String> = copy.pending.iter().map(|pending| pending.id.clone()).collect();
    let sent = super::submissions::flush(node, &link, copy, fresh.as_deref()).await;
    let waiting = copy.pending.iter().any(|pending| sending.contains(&pending.id));
    let said = match sent {
        Ok(()) => {
            let version = copy.head.version.map_or_else(String::new, |version| format!(" as version {version}"));
            Some(format!("written by another program; taken in{version}"))
        }
        // What the hub did not take was kept aside and said as it was let go
        // of (`submissions::keep_dropped`); what waits went nowhere yet.
        Err(error) if waiting => {
            for pending in copy.pending.iter_mut().filter(|pending| sending.contains(&pending.id)) {
                pending.offline = true;
            }
            node.log.line(format_args!("keeping an edit of {} for its hub: {error}", copy.path.display()));
            Some(format!("written by another program; saved locally, synchronization will retry ({error})"))
        }
        Err(_) => None,
    };
    super::publication::save(node, copy, false, None).await?;
    if waiting {
        super::updates::defer(node, copy);
    }
    let shown = sync::text(node, copy, &copy.effective().clone()).await?;
    write_back(node, copy, &shown).await?;
    if let Some(said) = said {
        tell(node, copy, said);
    }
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
        fastctx_platform::task::blocking(move || match files::settled(&path, READ_MOST)? {
            Some(now) if now == written => files::delete(&path),
            _ => Ok(()),
        })
        .await
        .map_err(|error| error.to_string())?;
        tell(node, copy, format!("not taken as a new note: {why}; what was written is kept at {}", kept.display()));
        return Ok(());
    }
    // What was refused is what the file is known to hold now: the latest
    // version goes over it, not over a later save.
    copy.projected = Some(Projected {
        text: Text::of_bytes(bytes),
        modified: None,
        file: copy.projected.as_ref().and_then(|projected| projected.file.clone()),
    });
    let shown = sync::text(node, copy, &copy.effective().clone()).await?;
    write_back(node, copy, &shown).await?;
    let latest =
        copy.head.version.map_or_else(|| "its latest text".to_string(), |version| format!("version {version}"));
    tell(
        node,
        copy,
        format!("not taken: {why}; what was written is kept at {}, and the file holds {latest} again", kept.display()),
    );
    Ok(())
}

/// Writes `text` into the copy's file where it still holds what the copy
/// last noted there: written since by another program, it is taken in at
/// the next look rather than written over, and what it was made on stays
/// noted. What a program saved just as the file was written is kept aside.
pub(super) async fn write_back(node: &Arc<Node>, copy: &mut Copy, text: &str) -> Result<(), String> {
    let Some(noted) = copy.projected.clone() else { return Ok(()) };
    let (path, text) = (copy.path.clone(), text.to_string());
    let (world, id) = (node.world.clone(), copy.id());
    let written = fastctx_platform::task::blocking(move || {
        let mut kept = None;
        let updated = (|| -> std::io::Result<Option<Projected>> {
            let Some(now) = files::settled(&path, READ_MOST)? else { return Ok(None) };
            // What was taken in, as a program saved it with a byte order mark or
            // CRLF line ends, is what was noted: written again as it is kept.
            if !noted.text.held_in(&now) {
                return Ok(None);
            }
            let held = Text::of_bytes(&now);
            if now == text.as_bytes() {
                return files::noted(&path, held, false).map(Some);
            }
            files::replace(&path, &text, &held, &mut |bytes| {
                kept = Some(unsaved::keep(&world, &id, &path, bytes)?);
                Ok(())
            })
            .map(Some)
        })();
        updated.map(|updated| (updated, kept))
    })
    .await
    .map_err(|error| error.to_string())?;
    if let (Some(projected), kept) = written {
        copy.projected = Some(projected);
        if let Some(kept) = kept {
            tell(
                node,
                copy,
                format!("saved by another program just as this computer wrote it; kept at {}", kept.display()),
            );
        }
    }
    super::publication::save(node, copy, false, None).await
}

/// The copy's file is gone, or emptied: a note that stays so is retired as
/// the version this computer saw; a plan, which is not retired, is written
/// again, as is a note whose whole folder is gone or which has edits waiting.
async fn gone(node: &Arc<Node>, copy: &mut Copy, answering: Answering) -> Result<(), String> {
    let id = copy.id();
    let Document::History { scope, name } = copy.head.document.clone() else {
        node.replicas.gone.lock().remove(&id);
        super::publication::repair(node, copy).await?;
        tell(node, copy, "removed; a plan is not removed, and its file holds it again".to_string());
        return Ok(());
    };
    let folder_kept = copy.path.parent().is_some_and(|folder| fastctx_platform::disk::is_dir(folder));
    let Some(version) = copy.head.version.filter(|_| folder_kept && copy.pending.is_empty()) else {
        node.replicas.gone.lock().remove(&id);
        return super::publication::repair(node, copy).await;
    };
    let first = *node.replicas.gone.lock().entry(id.clone()).or_insert_with(std::time::Instant::now);
    if first.elapsed() < GONE_FOR {
        if answering == Answering::Nobody {
            return Ok(());
        }
        tokio::time::sleep(GONE_FOR.saturating_sub(first.elapsed())).await;
    }
    // Looked at again however long it was seen gone: back meanwhile, it is
    // not retired, and its time gone starts again the next time.
    let (path, held) = (
        copy.path.clone(),
        copy.projected.clone().unwrap_or_else(|| Projected { text: Text::default(), modified: None, file: None }),
    );
    let again =
        fastctx_platform::task::blocking(move || look(&path, &held, true)).await.map_err(|error| error.to_string())?;
    let still = match again {
        Found::Gone => true,
        Found::Read(read) => std::str::from_utf8(&read.bytes).is_ok_and(|text| text.trim().is_empty()),
        Found::Intact | Found::Moving => false,
    };
    if !still {
        node.replicas.gone.lock().remove(&id);
        return Ok(());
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
pub(super) fn tell(node: &Node, copy: &Copy, said: String) {
    let line = format!("{}: {said}", copy.path.display());
    node.log.line(format_args!("{line}"));
    node.replicas.told.push(copy, line);
}

/// Looks for what other programs wrote, every minute while commands run or
/// ran in the last ten minutes and every ten minutes otherwise
/// (`crate::jobs::until_look`), and reads every file whole as the node starts
/// and once a day. A drill may have it look as often as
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
                let thorough = thorough_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(24 * 60 * 60));
                if thorough {
                    let world = alive.world.clone();
                    if let Err(error) = fastctx_platform::task::blocking(move || unsaved::prune(&world)).await {
                        alive.log.line(format_args!("letting go of what was kept aside a week ago: {error}"));
                    }
                }
                // Its own pass, not one a command's look stands in for: a
                // whole reading is counted done only once it was made.
                match take_in(&alive, Answering::Nobody, thorough).await {
                    Ok(()) if thorough => thorough_at = Some(std::time::Instant::now()),
                    Ok(()) => {}
                    Err(error) => alive.log.line(format_args!("taking in what other programs wrote: {error}")),
                }
                drop(alive);
                crate::jobs::until_look(&node, lab, None).await;
            }
        }
    });
}
