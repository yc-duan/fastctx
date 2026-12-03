//! The archive of a sealed conversation (`agent-pause-risk-control`, 留档):
//! a copy of every Claude Code record of it, taken on its machine once its
//! turn stopped, under the world's `risk-archive`, by its login and its
//! event. Its sources are the sessions the conversation is known to have
//! had, each by where its mod said its record is, which must be its own
//! file in one project of the login, or, where it said nothing, by its name
//! in every project of the login; each record is copied to the last whole
//! line it held as its copy began, exactly that much, a link named and not
//! followed. Each try copies anew into a directory of its own, made whole by
//! one rename made to last, with a manifest that says whether it is whole
//! and, where not, why. It is whole where every record of every session
//! known to be the conversation's was copied and the event's own records are
//! found in them, each by its own id; a session whose record is confirmed
//! gone is said so at once, while a source of it that cannot be read, and
//! the event's records not all found, are tried again for a while before the
//! archive is made of what there is. Session directories whose conversation
//! could not be read are named in the manifest, none of them known to be
//! this one's. Until the archive is made, the conversation's originals are
//! kept. It stays when the conversation is deleted, and goes with the world.

use super::Seal;
use crate::Node;
use fastctx_types::ResidentId;
use fastctx_types::logins::LoginId;
use fastctx_types::risk::ArchiveShort;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};
use std::io::{self, BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the archive waits for the conversation's turn to end.
const SETTLES_WITHIN: Duration = Duration::from_secs(30);
/// The longest an archive that could not be made waits to be tried again.
const AGAIN_AT_MOST: Duration = Duration::from_secs(60);
/// How long sources that cannot be read, and the event's own records not
/// all found in what was copied, are waited for before the archive is made
/// of what there is.
const WAITED_AT_MOST: Duration = Duration::from_secs(60 * 60);
/// How much of a file is read at once.
const BLOCK: usize = 1 << 20;
/// How many archives are made at once on a machine.
const AT_ONCE: usize = 2;

static MAKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(AT_ONCE);

/// What an archive holds, written last.
#[derive(Serialize, Deserialize)]
struct Manifest {
    event: String,
    resident: ResidentId,
    login: LoginId,
    sealed_at: jiff::Timestamp,
    made_at: jiff::Timestamp,
    /// Whether its turn had ended as it was copied.
    settled: bool,
    sessions: Vec<String>,
    files: Vec<Entry>,
    /// Whether every source was copied whole and holds the event's own
    /// records.
    whole: bool,
    /// Why it is not whole, each.
    #[serde(default)]
    short: Vec<ArchiveShort>,
    /// The event's own records, by their ids, and whether each was found in
    /// what was copied.
    #[serde(default)]
    trigger: Vec<Found>,
    /// Session directories whose conversation could not be read: none of
    /// them is known to be this one's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unattributed: Vec<String>,
}

/// One file of an archive, by its path under the login's `projects`.
#[derive(Serialize, Deserialize)]
struct Entry {
    path: String,
    /// `record`, copied to its last whole line; `file`, copied whole; or
    /// `link`, named and not followed.
    kind: String,
    bytes: u64,
    lines: u64,
    sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<String>,
}

/// One of the event's own records, and whether the archive holds it.
#[derive(Serialize, Deserialize)]
struct Found {
    record: String,
    found: bool,
}

/// What a try at an archive came to.
enum Made {
    Done,
    /// Not yet, for the reason said: tried again.
    Waiting(String),
}

/// Where the archives of `login`'s conversations are.
pub(crate) fn of_login(world: &fastctx_types::layout::WorldDir, login: &LoginId) -> PathBuf {
    world.path().join("risk-archive").join(login.as_str())
}

/// Whether the copy at `part` holds any file it copied of its sources; where
/// that cannot be told, as it does.
fn copied_any(part: &Path) -> bool {
    let mut found = Vec::new();
    let listed = files_under(&part.join("projects"), &mut found);
    listed.is_err() || !found.is_empty()
}

/// Puts the copy at `part` in place as `done`, every directory of it and the
/// two above `root` lasting on disk before the rename, which lasts too.
fn put_in_place(root: &Path, part: &Path, done: &Path) -> io::Result<()> {
    sync_tree(part)?;
    for ancestor in root.ancestors().skip(1).take(2) {
        fastctx_platform::durable_file::sync_directory(ancestor)?;
    }
    fastctx_platform::durable_file::rename_durably(part, done)
}

/// The name of the archive of `seal`.
pub(super) fn name(seal: &Seal) -> String {
    if seal.event.is_empty() { format!("sealed-{}", seal.resident) } else { seal.event.clone() }
}

/// Makes the archive of `seal` once its conversation's turn ended, or a
/// while passed, trying again until it is made, and made again should it
/// stop on a fault; then keeps that it was made, trying again until that is
/// kept: its originals may go only then.
pub(super) fn begin(node: &Arc<Node>, seal: Seal) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let (node, seal) = (node.clone(), seal.clone());
        async move { archive(&node, &seal).await }
    });
}

/// Makes the archive of `seal`, as `begin` says.
async fn archive(node: &Arc<Node>, seal: &Seal) {
    let settled = settle(node, &seal.resident).await;
    let began = Instant::now();
    let mut wait = Duration::from_secs(5);
    loop {
        let made = {
            let Ok(_turn) = MAKING.acquire().await else { return };
            // What is not there yet is waited for only while its conversation
            // is: of one gone, nothing more comes.
            let patient = began.elapsed() < WAITED_AT_MOST && node.residents.about(&seal.resident).is_some();
            let (working, kept) = (node.clone(), seal.clone());
            fastctx_platform::task::blocking(move || make(&working, &kept, settled, patient)).await
        };
        match made {
            Ok(Made::Done) => break,
            // As it is meant to: what is not there yet is waited for.
            Ok(Made::Waiting(why)) => node.log.line(format_args!(
                "the archive of sealed {} waits: {why}; looked at again in {} s",
                seal.resident,
                wait.as_secs()
            )),
            Err(error) => node.log.line(format_args!(
                "archiving sealed {}: {error}; tried again in {} s",
                seal.resident,
                wait.as_secs()
            )),
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(AGAIN_AT_MOST);
    }
    let mut wait = Duration::from_secs(2);
    while let Err(failure) = node.risk.archived(node, seal).await {
        node.log.line(format_args!(
            "keeping that {}'s archive is made: {}; kept again in {} s",
            seal.resident,
            failure.message,
            wait.as_secs()
        ));
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(AGAIN_AT_MOST);
    }
}

/// Waits for the turn of `resident` to end, a while at most: whether it did.
async fn settle(node: &Node, resident: &ResidentId) -> bool {
    let until = tokio::time::Instant::now() + SETTLES_WITHIN;
    loop {
        if node.residents.now(resident).is_none_or(|now| now.turn.is_none()) {
            return true;
        }
        if tokio::time::Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Whether the archive of `seal` holds what its manifest says it does,
/// where it was made: for what lets its conversation's originals go.
pub(super) fn verified(world: &fastctx_types::layout::WorldDir, seal: &Seal) -> io::Result<bool> {
    holds(&of_login(world, &seal.login).join(name(seal)), seal)
}

/// One record an archive lists, as a reading opens it: its path under the
/// archive's `projects`, and what it held as it was copied.
pub(super) struct Listed {
    pub(super) path: String,
    pub(super) bytes: u64,
    pub(super) sha256: String,
}

/// What a reading takes of an archive's manifest.
pub(super) struct Listing {
    pub(super) made_at: jiff::Timestamp,
    pub(super) whole: bool,
    pub(super) short: Vec<ArchiveShort>,
    pub(super) records: Vec<Listed>,
}

/// The manifest of the archive of `seal` at `done`, where it is the archive
/// of `seal` itself, its conversation, event and login, and lists no path
/// outside it: none while the archive is being made; an error of the kind
/// `InvalidData` where its manifest does not read, is of something else, or
/// names a path outside.
pub(super) fn listing(done: &Path, seal: &Seal) -> io::Result<Option<Listing>> {
    let invalid = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_string());
    let manifest: Manifest = match fastctx_platform::disk::read(done.join("manifest.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| invalid(&error.to_string()))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if manifest.resident != seal.resident || manifest.event != seal.event || manifest.login != seal.login {
        return Err(invalid("the archive's manifest is of another conversation, event or login"));
    }
    if manifest
        .files
        .iter()
        .any(|entry| Path::new(&entry.path).components().any(|part| !matches!(part, Component::Normal(_))))
    {
        return Err(invalid("the archive's manifest names a path outside it"));
    }
    let records = manifest
        .files
        .into_iter()
        .filter(|entry| entry.kind == "record")
        .map(|entry| Listed { path: entry.path, bytes: entry.bytes, sha256: entry.sha256 })
        .collect();
    Ok(Some(Listing { made_at: manifest.made_at, whole: manifest.whole, short: manifest.short, records }))
}

/// What the archive of a conversation is made from.
#[derive(Default)]
struct Sources {
    sessions: Vec<String>,
    /// Each file or directory to copy.
    paths: Vec<PathBuf>,
    /// The login's `projects`, which every source is under.
    projects: Option<PathBuf>,
    /// What is confirmed gone.
    gone: Vec<ArchiveShort>,
    /// Records reached through a link out of the login's `projects`: named,
    /// not followed.
    outside: Vec<ArchiveShort>,
    /// What of it could not be read, waited for.
    unread: Vec<ArchiveShort>,
    /// Session directories whose conversation could not be read.
    unattributed: Vec<String>,
}

/// The sessions the conversation of `seal` is known to have had, and their
/// records.
fn sources(node: &Node, seal: &Seal) -> Sources {
    let mut sources = Sources::default();
    let Some((about, _)) = node.residents.about(&seal.resident) else { return sources };
    let Some(home) = crate::usage::login_dir(node, &about) else {
        sources.unread.push(ArchiveShort::NoLogin);
        return sources;
    };
    let projects = home.join("projects");
    sources.projects = Some(projects.clone());
    let exchanges = fastctx_hosts::claude::exchange::sessions(node.world.path());
    let (directories, problems) = crate::claude::exchange_directories(node, &seal.resident);
    sources.unattributed = problems;
    let mut sessions: BTreeSet<String> = directories
        .iter()
        .filter_map(|directory| directory.file_name().and_then(|name| name.to_str()).map(str::to_string))
        .collect();
    if let Some(session) = &about.session
        && !sessions.contains(session)
    {
        // Known by Claude Code's short id alone, as a launch the node
        // stopped in leaves it: its whole ids are those that begin with it.
        let whole = sessions.iter().any(|known| known.starts_with(session.as_str()));
        match (session.len() == 8, whole) {
            (true, true) => {}
            (true, false) => sources.unread.push(ArchiveShort::Unread { path: session.clone() }),
            (false, _) => {
                sessions.insert(session.clone());
            }
        }
    }
    for session in sessions {
        match records_of(&exchanges.join(&session), &projects, &session) {
            Ok(records) if records.is_empty() => {
                sources.gone.push(ArchiveShort::Gone { path: session.clone() });
            }
            Ok(records) => {
                let real_projects = fastctx_platform::disk::canonicalize(&projects);
                for record in records {
                    // A project that is a link out of the login's projects
                    // is named and not followed, with all beside it; one
                    // whose real place could not be read now is waited for.
                    let real = match (&real_projects, fastctx_platform::disk::canonicalize(&record)) {
                        (Ok(real_projects), Ok(real)) => Ok(real.starts_with(real_projects)),
                        (Err(error), _) => Err(error.to_string()),
                        (_, Err(error)) => Err(error.to_string()),
                    };
                    match real {
                        Ok(true) => {}
                        Ok(false) => {
                            sources.outside.push(ArchiveShort::Link { path: shown(&record, &projects) });
                            continue;
                        }
                        Err(error) => {
                            node.log.line(format_args!(
                                "archiving sealed {}: where {} is: {error}",
                                seal.resident,
                                record.display()
                            ));
                            sources.unread.push(ArchiveShort::Unread { path: shown(&record, &projects) });
                            continue;
                        }
                    }
                    let beside = record.with_extension("");
                    sources.paths.push(record);
                    // Its subagents and its large outputs, beside it; one that
                    // is a link is named.
                    match fastctx_platform::disk::symlink_metadata(&beside) {
                        Ok(metadata) if metadata.is_dir() || metadata.file_type().is_symlink() => {
                            sources.paths.push(beside)
                        }
                        Ok(_) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => {
                            node.log.line(format_args!(
                                "archiving sealed {}: {}: {error}",
                                seal.resident,
                                beside.display()
                            ));
                            sources.unread.push(ArchiveShort::Unread { path: shown(&beside, &projects) });
                        }
                    }
                }
            }
            Err(error) => {
                node.log.line(format_args!("archiving sealed {}: session {session}: {error}", seal.resident));
                sources.unread.push(ArchiveShort::Unread { path: session.clone() });
            }
        }
        sources.sessions.push(session);
    }
    sources
}

/// How a path is named in an archive: under `projects`.
fn shown(path: &Path, projects: &Path) -> String {
    path.strip_prefix(projects).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// Where the records of `session` are: where its mod said, which must be
/// the session's own file in one project of `projects`, or every file of its
/// name in the projects of `projects`. None where it is confirmed gone.
fn records_of(exchange: &Path, projects: &Path, session: &str) -> io::Result<Vec<PathBuf>> {
    if session.is_empty() || !session.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') {
        return Ok(Vec::new());
    }
    let file = format!("{session}.jsonl");
    if let Some(said) = fastctx_hosts::claude::exchange::transcript(exchange)? {
        let own = said.file_name().is_some_and(|name| name == file.as_str())
            && said.parent().and_then(Path::parent).is_some_and(|parent| parent == projects)
            && !said.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir));
        if !own {
            return Err(io::Error::other("its mod said its record is not its own file in one of the login's projects"));
        }
        return Ok(if fastctx_platform::disk::exists(&said)? { vec![said] } else { Vec::new() });
    }
    let entries = match fastctx_platform::disk::read_dir(projects) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for project in entries {
        let candidate = project?.path().join(&file);
        if fastctx_platform::disk::exists(&candidate)? {
            found.push(candidate);
        }
    }
    found.sort();
    Ok(found)
}

/// Writes the archive of `seal`, unless it was made whole before and still
/// holds what its manifest says. Sources that cannot be read, and the
/// event's own records not all found, are waited for while `patient`.
fn make(node: &Node, seal: &Seal, settled: bool, patient: bool) -> io::Result<Made> {
    let root = of_login(&node.world, &seal.login);
    let name = name(seal);
    let done = root.join(&name);
    let part = root.join(format!("{name}.part"));
    if fastctx_platform::disk::exists(&done)? {
        match holds(&done, seal) {
            // Its rename into place lasts, as a making that ended as it
            // renamed may not have kept it so.
            Ok(true) => {
                fastctx_platform::durable_file::sync_directory(&root)?;
                return Ok(Made::Done);
            }
            Ok(false) => {}
            // Its manifest gone, it holds nothing it can say.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        // Made before and not holding what it says, as a loss of power
        // before its rename lasted may leave it: kept aside, made again.
        let aside = root.join(format!("{name}.unsure-{}", jiff::Timestamp::now().as_millisecond()));
        fastctx_platform::disk::rename(&done, &aside)?;
    }
    // A copy an earlier try made, all its manifest says held, its rename into
    // place not done: put in place where it lacked nothing, or where its
    // conversation is going or gone, as there may be nothing to copy anew;
    // one that lacked something, of a conversation still here, is copied
    // anew. Whether it is going is looked at each time, as it may go meanwhile.
    let going = || seal.deleting || node.residents.about(&seal.resident).is_none();
    if fastctx_platform::disk::is_dir(&part) {
        match holding(&part, seal) {
            Ok(Some(manifest)) if manifest.whole || going() => {
                put_in_place(&root, &part, &done)?;
                return Ok(Made::Done);
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let sources = sources(node, seal);
    if patient && !sources.unread.is_empty() {
        return Ok(Made::Waiting(format!("not all of it could be read: {} sources", sources.unread.len())));
    }
    // Each try that takes up nothing copies anew: nothing of an earlier try
    // not taken up is taken as copied. Of a conversation going or gone, what
    // such a try copied may be all that is left of it: kept aside, not
    // removed, where it copied anything.
    let removed = if fastctx_platform::disk::is_dir(&part) && going() && copied_any(&part) {
        fastctx_platform::disk::rename(
            &part,
            root.join(format!("{name}.cut-{}", jiff::Timestamp::now().as_millisecond())),
        )
    } else {
        fastctx_platform::disk::remove_dir_all(&part)
    };
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    fastctx_platform::ensure_private_dir(&part)?;
    let mut copied = Copied::default();
    let mut short: Vec<ArchiveShort> = Vec::new();
    if seal.deleting {
        short.push(ArchiveShort::Deleting);
    }
    short.extend(sources.gone.iter().cloned());
    short.extend(sources.outside.iter().cloned());
    short.extend(sources.unread.iter().cloned());
    if let Some(projects) = &sources.projects {
        for path in &sources.paths {
            copied.copy(path, projects, &part.join("projects"))?;
        }
    }
    short.extend(
        copied
            .files
            .iter()
            .filter(|entry| entry.kind == "link")
            .map(|entry| ArchiveShort::Link { path: entry.path.clone() }),
    );
    if !copied.files.iter().any(|entry| entry.kind == "record") {
        short.push(ArchiveShort::NoSessions);
    }
    let trigger = trigger(node, seal, &part, &copied.files)?;
    if let Some(trigger) = &trigger {
        let missing = trigger.iter().filter(|found| !found.found).count();
        if trigger.is_empty() || missing > 0 {
            if patient {
                return Ok(Made::Waiting("the event's own records are not all in its records yet".into()));
            }
            short.push(ArchiveShort::NoEvidence { missing: missing as u32, of: trigger.len() as u32 });
        }
    }
    if let Some((about, _)) = node.residents.about(&seal.resident) {
        let bytes = serde_json::to_vec_pretty(&about).map_err(io::Error::other)?;
        fastctx_platform::publish(&part.join("about.json"), &bytes, fastctx_platform::Permissions::Private)?;
    }
    let manifest = Manifest {
        event: seal.event.clone(),
        resident: seal.resident.clone(),
        login: seal.login.clone(),
        sealed_at: seal.at,
        made_at: jiff::Timestamp::now(),
        settled,
        sessions: sources.sessions,
        whole: short.is_empty(),
        files: copied.files,
        short,
        trigger: trigger.unwrap_or_default(),
        unattributed: sources.unattributed,
    };
    fastctx_platform::publish(
        &part.join("manifest.json"),
        &serde_json::to_vec_pretty(&manifest).map_err(io::Error::other)?,
        fastctx_platform::Permissions::Private,
    )?;
    // Every directory made lasts before the whole is renamed into place, the
    // login's and the archives' own among them.
    put_in_place(&root, &part, &done)?;
    Ok(Made::Done)
}

/// Makes every directory under `directory`, and it, last on disk: the
/// deepest first.
fn sync_tree(directory: &Path) -> io::Result<()> {
    for entry in fastctx_platform::disk::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_tree(&entry.path())?;
        }
    }
    fastctx_platform::durable_file::sync_directory(directory)
}

/// The event's own records, and whether the archive at `part` holds each in
/// the copy of the record the event was read in, the one a reading shows: a
/// record with an id of its own is found where a copied line's own `uuid` is
/// that id, and one without where a copied line is that line of that file;
/// the same id in another record is not the event's. None where the seal is
/// a drill's (`lab::seals_asked`), of no event: there is nothing to look
/// for. Any other seal whose event is not kept, or not read in a record, has
/// none of its records found.
fn trigger(node: &Node, seal: &Seal, part: &Path, files: &[Entry]) -> io::Result<Option<Vec<Found>>> {
    let Some((file, records)) = super::observe::evidence_of(&node.world, &seal.event)? else {
        return Ok(if seal.event.starts_with("lab-") { None } else { Some(Vec::new()) });
    };
    let paths = files
        .iter()
        .filter(|entry| entry.kind == "record" && file.as_deref() == Some(format!("projects/{}", entry.path).as_str()));
    let mut found: Vec<Found> = records.into_iter().map(|record| Found { record, found: false }).collect();
    for entry in paths {
        if found.iter().all(|found| found.found) {
            break;
        }
        let rel = format!("projects/{}", entry.path);
        let reader = io::BufReader::new(fastctx_platform::disk::open(part.join("projects").join(&entry.path))?);
        for line in reader.split(b'\n') {
            let line = line?;
            let Ok(text) = std::str::from_utf8(&line) else { continue };
            for record in found.iter_mut().filter(|found| !found.found) {
                record.found = if record.record.starts_with("line-") {
                    super::observe::line_id(&rel, text) == record.record
                } else {
                    text.contains(record.record.as_str()) && own_id(text).as_deref() == Some(record.record.as_str())
                };
            }
        }
    }
    Ok(Some(found))
}

/// The id a record line has of its own: its `uuid`.
fn own_id(line: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    value.get("uuid")?.as_str().map(str::to_string)
}

/// Whether the archive at `done` holds what its manifest says, as the
/// archive of `seal`: made of that conversation, login and event, each file
/// it lists there under a path of its own, of its size and digest, and no
/// file it does not list.
fn holds(done: &Path, seal: &Seal) -> io::Result<bool> {
    Ok(holding(done, seal)?.is_some())
}

/// The manifest of the archive at `done`, where it holds what it says, as
/// `holds` tells.
fn holding(done: &Path, seal: &Seal) -> io::Result<Option<Manifest>> {
    let manifest: Manifest = match fastctx_platform::disk::read(done.join("manifest.json")) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(manifest) => manifest,
            Err(_) => return Ok(None),
        },
        Err(error) => return Err(error),
    };
    if manifest.resident != seal.resident || manifest.event != seal.event || manifest.login != seal.login {
        return Ok(None);
    }
    // Every path it lists, a link's named too, is one of its own under it, as
    // a reading holds it to.
    if manifest
        .files
        .iter()
        .any(|entry| Path::new(&entry.path).components().any(|part| !matches!(part, Component::Normal(_))))
    {
        return Ok(None);
    }
    let mut listed = HashSet::new();
    for entry in manifest.files.iter().filter(|entry| entry.kind != "link") {
        let rel = Path::new(&entry.path);
        let path = done.join("projects").join(rel);
        // A file it lists is a file of its own, as a reading takes it, not a
        // link to one.
        match fastctx_platform::disk::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_file() => {}
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
        let mut file = match fastctx_platform::disk::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if file.metadata()?.len() != entry.bytes || digest_of(&mut file)?.0 != entry.sha256 {
            return Ok(None);
        }
        listed.insert(path);
    }
    let mut present = Vec::new();
    files_under(&done.join("projects"), &mut present)?;
    Ok(present.iter().all(|path| listed.contains(path)).then_some(manifest))
}

/// Every file under `directory`, where it is.
fn files_under(directory: &Path, into: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fastctx_platform::disk::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            files_under(&entry.path(), into)?;
        } else {
            into.push(entry.path());
        }
    }
    Ok(())
}

/// The digest and the lines of what `file` holds from its beginning.
fn digest_of(file: &mut std::fs::File) -> io::Result<(String, u64)> {
    file.seek(SeekFrom::Start(0))?;
    let (mut digest, mut lines, mut block) = (Sha256::new(), 0u64, vec![0u8; BLOCK]);
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        lines += block[..read].iter().filter(|&&byte| byte == b'\n').count() as u64;
        digest.update(&block[..read]);
    }
    Ok((format!("{:x}", digest.finalize()), lines))
}

/// What an archive copied so far.
#[derive(Default)]
struct Copied {
    files: Vec<Entry>,
}

impl Copied {
    /// Copies `path`, under `from`, to the same place under `to`: a directory
    /// whole, a record exactly to the last whole line it held as its copy
    /// began, any other file whole, a link named.
    fn copy(&mut self, path: &Path, from: &Path, to: &Path) -> io::Result<()> {
        let metadata = fastctx_platform::disk::symlink_metadata(path)?;
        let rel = path.strip_prefix(from).map_err(io::Error::other)?;
        let shown = rel.to_string_lossy().replace('\\', "/");
        if metadata.file_type().is_symlink() {
            let target = fastctx_platform::disk::read_link(path).ok().map(|target| target.display().to_string());
            self.files.push(Entry {
                path: shown,
                kind: "link".into(),
                bytes: 0,
                lines: 0,
                sha256: String::new(),
                target,
            });
            return Ok(());
        }
        if metadata.is_dir() {
            fastctx_platform::ensure_private_dir(&to.join(rel))?;
            for entry in fastctx_platform::disk::read_dir(path)? {
                self.copy(&entry?.path(), from, to)?;
            }
            return Ok(());
        }
        if !metadata.is_file() {
            return Ok(());
        }
        // A project whose directory is a link is named, not followed.
        if let Some(parent) = path.parent()
            && parent != from
            && fastctx_platform::disk::symlink_metadata(parent)?.file_type().is_symlink()
        {
            let target = fastctx_platform::disk::read_link(parent).ok().map(|target| target.display().to_string());
            self.files.push(Entry {
                path: shown,
                kind: "link".into(),
                bytes: 0,
                lines: 0,
                sha256: String::new(),
                target,
            });
            return Ok(());
        }
        let target = to.join(rel);
        if let Some(parent) = target.parent() {
            fastctx_platform::ensure_private_dir(parent)?;
        }
        let record = path.extension().is_some_and(|extension| extension == "jsonl");
        let mut source = fastctx_platform::disk::open(path)?;
        let length = source.metadata()?.len();
        let cut = if record { last_line_end(&mut source, length)? } else { length };
        let kind = if record { "record" } else { "file" }.to_string();
        source.seek(SeekFrom::Start(0))?;
        let mut written = fastctx_platform::disk::create(&target)?;
        let (mut left, mut lines, mut digest, mut block) = (cut, 0u64, Sha256::new(), vec![0u8; BLOCK]);
        while left > 0 {
            let want = left.min(BLOCK as u64) as usize;
            let read = source.read(&mut block[..want])?;
            if read == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("{} is shorter than it was as its copy began", path.display()),
                ));
            }
            let chunk = &block[..read];
            lines += chunk.iter().filter(|&&byte| byte == b'\n').count() as u64;
            digest.update(chunk);
            written.write_all(chunk)?;
            left -= read as u64;
        }
        written.sync_all()?;
        self.files.push(Entry {
            path: shown,
            kind,
            bytes: cut,
            lines,
            sha256: format!("{:x}", digest.finalize()),
            target: None,
        });
        Ok(())
    }
}

/// Where the last whole line of the file of `length` bytes ends: past its
/// last newline, or its beginning where it has none.
fn last_line_end(file: &mut std::fs::File, length: u64) -> io::Result<u64> {
    let mut end = length;
    let mut block = vec![0u8; 64 * 1024];
    while end > 0 {
        let start = end.saturating_sub(block.len() as u64);
        let size = (end - start) as usize;
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut block[..size])?;
        if let Some(at) = block[..size].iter().rposition(|&byte| byte == b'\n') {
            return Ok(start + at as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}
