//! The account's skill sources (`fastctx_types::skill_sources`). On each
//! computer the account owns (`crate::user_files`) the node reads what the
//! sources there hold (`scan`) and keeps the account's records of them as
//! they are: a source in as many records as its list takes, written only
//! where it changed, taken away when the source is gone. What a conversation
//! is told of its skills gains the skills of the sources in use (`listed`):
//! one on another computer is said to be there, and a Claude conversation is
//! not told again of what its host lists itself (`left_out`). A skill of a
//! source is read where it is (`read`).

mod scan;

use crate::Node;
use fastctx_net::link::Link;
use fastctx_platform::sync::Mutex;
use fastctx_types::AccountName;
use fastctx_types::MachineName;
use fastctx_types::ResidentId;
use fastctx_types::account_records::{Request, Response};
use fastctx_types::skill_files::{Reply, Request as Asked};
use fastctx_types::skill_sources::{
    self as sources, Folder, Item, Listed, SETTINGS_KEY, SETTINGS_KIND, SOURCE_KIND, Settings, Source,
};
use fastctx_types::skills;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How often the sources here are looked at when nothing asks sooner.
const EVERY: Duration = Duration::from_secs(10 * 60);
/// How many times a change of the account's settings is made over the
/// version standing now before it is given up.
const TRIES: usize = 3;

/// A skill of a source in use, by the name a conversation calls it by.
#[derive(Clone, Debug)]
pub(crate) struct Usable {
    pub source: String,
    pub machine: MachineName,
    pub location: String,
    pub item: Item,
}

/// The records of sources read for one account, by key: the version read and
/// what it holds.
type Read = HashMap<String, (u64, Source)>;

/// A hub and an account of it, as the sources are kept by.
type Whose = (String, String);

/// What the node keeps of the account's sources.
#[derive(Default)]
pub(crate) struct Sources {
    wake: tokio::sync::Notify,
    running: tokio::sync::Mutex<()>,
    /// The records of sources read, by hub and account, then by key: the
    /// version read and what it holds.
    read: Mutex<HashMap<(String, String), Read>>,
    /// The skills of the sources in use, by hub and account, as the index
    /// was last made.
    usable: Mutex<HashMap<(String, String), BTreeMap<String, Usable>>>,
    /// The sources this computer found itself, by hub and account, each
    /// whole by its id: what is read from this computer's disk is what it
    /// found there, never what a record says, whoever wrote it.
    mine: Mutex<HashMap<Whose, BTreeMap<String, Source>>>,
}

fn whose(link: &Link, account: &AccountName) -> Whose {
    (link.membership().id.to_string(), account.to_string())
}

/// Something of the sources may have moved: a look soon.
pub(crate) fn poke(node: &Node) {
    node.skill_sources.wake.notify_one();
}

/// Looks at the sources here as the node starts, whenever poked, and every
/// ten minutes.
pub(crate) fn start(node: &Arc<Node>) {
    let node = Arc::downgrade(node);
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            loop {
                let Some(alive) = node.upgrade() else { return };
                pass(&alive).await;
                let woken = alive.clone();
                drop(alive);
                let _ = tokio::time::timeout(EVERY, woken.skill_sources.wake.notified()).await;
            }
        }
    });
}

async fn pass(node: &Arc<Node>) {
    let _one = node.skill_sources.running.lock().await;
    for (link, account, opened) in crate::user_files::owned(node) {
        if let Err(error) = publish(node, &link, &account, opened).await {
            node.log.line(format_args!("finding the skill sources of {account} here: {error}"));
        }
    }
}

/// The number of the source of `kind` at `location` on the computer of
/// `key`, for `account` as opened at `opened`.
fn number(key: &str, account: &AccountName, opened: i64, kind: &str, location: &str) -> String {
    let digest = Sha256::digest(format!("{key}\n{account}\n{opened}\n{kind}\n{location}").as_bytes());
    digest.iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// Keeps the account's records of the sources on this computer as they are.
async fn publish(node: &Arc<Node>, link: &Arc<Link>, account: &AccountName, opened: i64) -> Result<(), String> {
    let machine = node.machine();
    let key = link
        .view()
        .member(&machine)
        .map(|me| me.key.to_string())
        .ok_or("this computer is not in its network's view")?;
    let (settings, _) = settings(link, account).await?;
    let folders: Vec<PathBuf> = settings
        .folders
        .iter()
        .filter(|folder| folder.machine == machine)
        .map(|folder| PathBuf::from(&folder.path))
        .collect();
    let homes = |agent: &str| -> Vec<PathBuf> {
        agent
            .parse()
            .ok()
            .and_then(|agent| crate::logins::identities(node, &agent).ok())
            .map(|found| found.into_iter().map(|(dir, _)| dir).collect())
            .unwrap_or_default()
    };
    let (claude, codex) = (homes("claude"), homes("codex"));
    let home = fastctx_platform::user_home().map_err(|error| format!("finding the home directory: {error}"))?;
    let found = fastctx_platform::task::blocking(move || scan::sources(&claude, &codex, &home, &folders)).await;
    let mut now: BTreeMap<String, Source> = BTreeMap::new();
    for source in found {
        let location = crate::world::native(&source.location);
        let id = number(&key, account, opened, source.kind, &location);
        let outer = Source {
            id: id.clone(),
            from: key.clone(),
            machine: machine.clone(),
            kind: source.kind.to_string(),
            location: location.clone(),
            label: source.label.clone(),
            part: u32::MAX,
            parts: u32::MAX,
            items: Vec::new(),
        };
        let outer = serde_json::to_vec(&outer).map_or(0, |encoded| encoded.len());
        let parts = sources::parted(source.items, outer);
        let count = u32::try_from(parts.len()).unwrap_or(u32::MAX);
        for (part, items) in parts.into_iter().enumerate() {
            let part = u32::try_from(part).unwrap_or(u32::MAX);
            let record = Source {
                id: id.clone(),
                from: key.clone(),
                machine: machine.clone(),
                kind: source.kind.to_string(),
                location: location.clone(),
                label: source.label.clone(),
                part,
                parts: count,
                items,
            };
            now.insert(sources::key_of(&id, part), record);
        }
    }
    // What it found, whole: an index made before it knew is made again.
    let mut whole: BTreeMap<String, Source> = BTreeMap::new();
    for record in now.values() {
        let kept = whole.entry(record.id.clone()).or_insert_with(|| Source {
            part: 0,
            parts: 1,
            items: Vec::new(),
            ..record.clone()
        });
        kept.items.extend(record.items.iter().cloned());
    }
    let changed = node.skill_sources.mine.lock().insert(whose(link, account), whole.clone()) != Some(whole);
    if changed {
        node.skill_index.invalidate(&link.membership().id, Some(account));
    }
    // What stands at the hub, so a record is written over the version it is
    // at, and one of this computer no longer here is taken away.
    let standing = list(link, account).await?;
    let held = read_all(node, link, account, &standing).await?;
    for (record_key, record) in &now {
        let current = standing.get(record_key).copied();
        if held
            .get(record_key)
            .is_some_and(|(version, kept)| Some(*version) == current.map(|(version, _)| version) && kept == record)
        {
            continue;
        }
        let body = serde_json::to_value(record).map_err(|error| error.to_string())?;
        let expected = current.map(|(version, _)| version);
        if let Err(error) = write_over(link, account, record_key, body, expected).await {
            node.log.line(format_args!("keeping the skill source record {record_key}: {error}"));
        }
    }
    for (record_key, (_, kept)) in &held {
        if kept.from != key || now.contains_key(record_key) {
            continue;
        }
        let expected = standing.get(record_key).map(|(version, _)| *version);
        let request = Request::Delete { kind: SOURCE_KIND.into(), key: record_key.clone(), expected };
        if let Err(error) = written(link.account_records(account, request).await) {
            node.log.line(format_args!("taking away the skill source record {record_key}: {error}"));
        }
    }
    Ok(())
}

/// Writes the record `key` over `expected`; where it conflicts, over the
/// version it stands at, taken away or not: a source found again after its
/// record was taken away is written over that record.
async fn write_over(
    link: &Link,
    account: &AccountName,
    key: &str,
    body: serde_json::Value,
    expected: Option<u64>,
) -> Result<(), String> {
    let request = Request::Write { kind: SOURCE_KIND.into(), key: key.to_string(), expected, body: body.clone() };
    match link.account_records(account, request).await? {
        Response::Written { .. } => return Ok(()),
        Response::Conflict { .. } => {}
        other => return Err(format!("the hub answered with {other:?}")),
    }
    let read = Request::Read { kind: SOURCE_KIND.into(), key: key.to_string() };
    let standing = match link.account_records(account, read).await? {
        Response::Read { record } => record.map(|record| record.metadata.version),
        other => return Err(format!("the hub answered with {other:?}")),
    };
    if standing == expected {
        return Err("written meanwhile; the next look writes it again".into());
    }
    let request = Request::Write { kind: SOURCE_KIND.into(), key: key.to_string(), expected: standing, body };
    written(link.account_records(account, request).await)
}

fn written(answer: Result<Response, String>) -> Result<(), String> {
    match answer? {
        Response::Written { .. } => Ok(()),
        Response::Conflict { .. } => Err("written meanwhile; the next look writes it again".into()),
        other => Err(format!("the hub answered with {other:?}")),
    }
}

/// The account's settings of its sources, and the version they are at.
async fn settings(link: &Link, account: &AccountName) -> Result<(Settings, Option<u64>), String> {
    let request = Request::Read { kind: SETTINGS_KIND.into(), key: SETTINGS_KEY.into() };
    match link.account_records(account, request).await? {
        Response::Read { record: Some(record) } if !record.metadata.deleted => {
            Ok((serde_json::from_value(record.body).unwrap_or_default(), Some(record.metadata.version)))
        }
        Response::Read { record } => Ok((Settings::default(), record.map(|record| record.metadata.version))),
        other => Err(format!("the hub answered reading the skill sources with {other:?}")),
    }
}

/// The records of sources standing at the hub, by key: their versions, and
/// whether each was taken away.
async fn list(link: &Link, account: &AccountName) -> Result<BTreeMap<String, (u64, bool)>, String> {
    match link.account_records(account, Request::List { kind: SOURCE_KIND.into() }).await? {
        Response::Listed { entries } => {
            Ok(entries.into_iter().map(|entry| (entry.key, (entry.version, entry.deleted))).collect())
        }
        other => Err(format!("the hub answered listing the skill sources with {other:?}")),
    }
}

/// Every record of a source not taken away, read where its version moved
/// since it was last read.
async fn read_all(
    node: &Node,
    link: &Link,
    account: &AccountName,
    standing: &BTreeMap<String, (u64, bool)>,
) -> Result<Read, String> {
    let scope = whose(link, account);
    let mut held = node.skill_sources.read.lock().get(&scope).cloned().unwrap_or_default();
    held.retain(|key, _| standing.get(key).is_some_and(|(_, deleted)| !deleted));
    for (key, (version, deleted)) in standing {
        if *deleted || held.get(key).is_some_and(|(read, _)| read == version) {
            continue;
        }
        let request = Request::Read { kind: SOURCE_KIND.into(), key: key.clone() };
        if let Response::Read { record: Some(record) } = link.account_records(account, request).await? {
            if record.metadata.deleted {
                continue;
            }
            // A source is its computer's word alone: one another wrote of it,
            // as the hub tells who wrote it, is not taken.
            if let Ok(source) = serde_json::from_value::<Source>(record.body)
                && record.metadata.by.as_ref() == Some(&source.machine)
            {
                held.insert(key.clone(), (record.metadata.version, source));
            }
        }
    }
    node.skill_sources.read.lock().insert(scope, held.clone());
    Ok(held)
}

/// Every source found on the account's computers, each with every part of
/// its list together; a list not all here yet is taken as far as it is.
async fn found(node: &Node, link: &Link, account: &AccountName) -> Result<Vec<Source>, String> {
    let standing = list(link, account).await?;
    let held = read_all(node, link, account, &standing).await?;
    // Written with the key its computer has now: one reinstalled since
    // tells its sources anew.
    let view = link.view();
    let current =
        |source: &Source| view.member(&source.machine).is_some_and(|member| member.key.to_string() == source.from);
    let mut by_id: BTreeMap<String, Vec<Source>> = BTreeMap::new();
    for (_, source) in held.into_values().filter(|(_, source)| current(source)) {
        by_id.entry(source.id.clone()).or_default().push(source);
    }
    Ok(by_id
        .into_values()
        .map(|mut parts| {
            parts.sort_by_key(|part| part.part);
            let mut whole = parts.remove(0);
            for part in parts {
                whole.items.extend(part.items);
            }
            whole.part = 0;
            whole.parts = 1;
            whole
        })
        .collect())
}

fn in_use(settings: &Settings, source: &Source) -> bool {
    settings.enabled.contains(&source.id)
        || (source.kind == "folder"
            && settings.folders.iter().any(|folder| folder.machine == source.machine && folder.path == source.location))
}

/// The skills of the sources the account uses that a conversation may be
/// told of, each by the name it is called by — not one of `taken`, the
/// account's own skills', where another source's skill is not called so
/// already — and a word that changes when they do.
pub(crate) async fn listed(
    node: &Node,
    link: &Link,
    account: &AccountName,
    taken: &BTreeSet<String>,
) -> Result<(Vec<skills::Listed>, String), String> {
    let scope = whose(link, account);
    let (settings, version) = settings(link, account).await?;
    if settings.enabled.is_empty() && settings.folders.is_empty() {
        node.skill_sources.usable.lock().remove(&scope);
        return Ok((Vec::new(), String::new()));
    }
    let here = node.machine();
    let mine = node.skill_sources.mine.lock().get(&scope).cloned().unwrap_or_default();
    // This computer's own sources as it found them on its disk; another's as
    // its records say (`found`).
    let theirs = found(node, link, account).await?.into_iter().filter(|source| source.machine != here);
    let sources: Vec<Source> = mine.into_values().chain(theirs).collect();
    let mut usable: BTreeMap<String, Usable> = BTreeMap::new();
    let mut listed = Vec::new();
    for source in sources.iter().filter(|source| in_use(&settings, source)) {
        for item in source.items.iter().filter(|item| inside(&item.path)) {
            if settings.off.contains(&format!("{}/{}", source.id, item.name)) {
                continue;
            }
            let free = |name: &str| !taken.contains(name) && !usable.contains_key(name);
            let name = if free(&item.name) {
                item.name.clone()
            } else {
                let tagged = format!("{}:{}", source.machine, item.name);
                if !free(&tagged) {
                    continue;
                }
                tagged
            };
            if !item.by_name {
                let description = if source.machine == here {
                    item.description.clone()
                } else {
                    format!("{} (on {})", item.description, source.machine)
                };
                listed.push(skills::Listed { name: name.clone(), description });
            }
            usable.insert(
                name,
                Usable {
                    source: source.id.clone(),
                    machine: source.machine.clone(),
                    location: source.location.clone(),
                    item: item.clone(),
                },
            );
        }
    }
    node.skill_sources.usable.lock().insert(scope, usable);
    let said = serde_json::to_vec(&listed.iter().map(|one| (&one.name, &one.description)).collect::<Vec<_>>())
        .map_err(|error| error.to_string())?;
    Ok((listed, format!("{}:{}", version.unwrap_or_default(), fastctx_types::skill_tree::digest_of(&said))))
}

/// Whether `path` stays within its source's place: relative, and never
/// going up out of it.
fn inside(path: &str) -> bool {
    let path = std::path::Path::new(path);
    !path.is_absolute()
        && path.components().all(|part| matches!(part, std::path::Component::Normal(_) | std::path::Component::CurDir))
}

/// The skill of a source in use called `name`, as the index last made has
/// it.
pub(crate) fn usable(node: &Node, link: &Link, account: &AccountName, name: &str) -> Option<Usable> {
    node.skill_sources.usable.lock().get(&whose(link, account)).and_then(|usable| usable.get(name).cloned())
}

/// The skill `name` of a source, read where it is: here, its file as it is
/// written and where its folder is; on another computer, words saying how to
/// read it there.
pub(crate) fn read(
    node: &Node,
    usable: &Usable,
    name: &str,
) -> Result<(skills::Skill, fastctx_types::placement::Location), String> {
    let file = format!("{}/{}", usable.location.trim_end_matches(['/', '\\']), usable.item.path);
    if usable.machine != node.machine() {
        return Err(sources::words::elsewhere(name, usable.machine.as_str(), &file));
    }
    let bytes = fastctx_platform::disk::read(&file).map_err(|error| format!("reading {file}: {error}"))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let folder = std::path::Path::new(&file).parent().map(crate::world::native).unwrap_or_default();
    let skill = skills::Skill {
        name: name.to_string(),
        description: usable.item.description.clone(),
        instructions: text,
        files: None,
    };
    Ok((skill, fastctx_types::placement::Location { machine: node.machine(), path: folder }))
}

/// The names a Claude conversation's host lists itself, as it last said
/// (`claude-catalog.json`): a skill of a source on this computer by one of
/// them is not told it again. None for any other conversation, or before its
/// host said, every skill then told.
pub(crate) fn left_out(node: &Node, id: &ResidentId) -> BTreeSet<String> {
    #[derive(serde::Deserialize)]
    struct Catalog {
        offers: fastctx_types::session::control::Offers,
    }
    let path = node.world.conversation(id).path().join("claude-catalog.json");
    let Ok(bytes) = fastctx_platform::disk::read(path) else { return BTreeSet::new() };
    let Ok(catalog) = serde_json::from_slice::<Catalog>(&bytes) else { return BTreeSet::new() };
    catalog
        .offers
        .commands
        .into_iter()
        .filter(|command| command.source.as_deref().is_some_and(|source| source != "builtin"))
        .map(|command| command.name)
        .collect()
}

/// Whether the skill a conversation is told of as `name` is one of a source
/// on this computer that its host lists itself, as `native` says.
pub(crate) fn host_lists(
    node: &Node,
    link: &Link,
    account: &AccountName,
    name: &str,
    native: &BTreeSet<String>,
) -> bool {
    usable(node, link, account, name)
        .is_some_and(|usable| usable.machine == node.machine() && native.contains(&usable.item.name))
}

/// Answers what is asked of the account's sources: the sources and which are
/// in use, after the change asked for where one is.
pub(crate) async fn asked(
    node: &Arc<Node>,
    link: &Arc<Link>,
    account: &AccountName,
    asked: Asked,
) -> Result<Reply, String> {
    match asked {
        // Asked as the skills page opens: what was written in the folders
        // meanwhile is taken in now.
        Asked::Sources => super::folder::poke(node),
        Asked::UseSource { source, enabled } => {
            let found = found(node, link, account).await?;
            let id = resolve(&found, &source)?;
            change(link, account, |settings| {
                settings.enabled.retain(|one| *one != id);
                if enabled {
                    settings.enabled.push(id.clone());
                }
            })
            .await?;
        }
        Asked::SourceFolder { path, named } => {
            let machine = node.machine();
            let folder = PathBuf::from(&path);
            if named && (!folder.is_absolute() || !fastctx_platform::disk::is_dir(&folder)) {
                return Err(format!("{path} is not a folder on {machine}; name one by its whole path"));
            }
            let path = crate::world::native(&folder);
            change(link, account, |settings| {
                settings.folders.retain(|one| !(one.machine == machine && one.path == path));
                if named {
                    settings.folders.push(Folder { machine: machine.clone(), path: path.clone() });
                }
            })
            .await?;
            poke(node);
        }
        Asked::SourceSkill { name, on } => {
            let found = found(node, link, account).await?;
            let key = usable(node, link, account, &name)
                .map(|usable| format!("{}/{}", usable.source, usable.item.name))
                .or_else(|| {
                    found.iter().find_map(|source| {
                        source
                            .items
                            .iter()
                            .find(|item| item.name == name || format!("{}:{}", source.machine, item.name) == name)
                            .map(|item| format!("{}/{}", source.id, item.name))
                    })
                })
                .ok_or_else(|| format!("no skill of a source is called {name}"))?;
            change(link, account, |settings| {
                settings.off.retain(|one| *one != key);
                if !on {
                    settings.off.push(key.clone());
                }
            })
            .await?;
        }
        _ => return Err("this is not asked of the account's skill sources".into()),
    }
    let (settings, _) = settings(link, account).await?;
    let sources = found(node, link, account)
        .await?
        .into_iter()
        .map(|source| Listed { enabled: in_use(&settings, &source), source })
        .collect();
    let folders = super::folder::kept(node, link, account).await;
    Ok(Reply::Sources { sources, settings, folders })
}

/// The source `word` names: its number, the start of it, or a word of its
/// label or place found in one alone.
fn resolve(found: &[Source], word: &str) -> Result<String, String> {
    if let Some(source) = found.iter().find(|source| source.id == word) {
        return Ok(source.id.clone());
    }
    let lower = word.to_lowercase();
    let matching: Vec<&Source> = found
        .iter()
        .filter(|source| {
            (word.len() >= 4 && source.id.starts_with(word))
                || source.label.to_lowercase().contains(&lower)
                || source.location.to_lowercase().contains(&lower)
        })
        .collect();
    match matching.as_slice() {
        [one] => Ok(one.id.clone()),
        [] => Err(sources::words::unknown(word)),
        _ => Err(format!(
            "{word} names more than one source: {}",
            matching.iter().map(|source| source.id.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// Makes `edit` to the account's settings of its sources, over the version
/// standing now.
async fn change(link: &Link, account: &AccountName, edit: impl Fn(&mut Settings)) -> Result<(), String> {
    for _ in 0..TRIES {
        let (mut settings, expected) = settings(link, account).await?;
        edit(&mut settings);
        let body = serde_json::to_value(&settings).map_err(|error| error.to_string())?;
        let request = Request::Write { kind: SETTINGS_KIND.into(), key: SETTINGS_KEY.into(), expected, body };
        match link.account_records(account, request).await? {
            Response::Written { .. } => return Ok(()),
            Response::Conflict { .. } => continue,
            other => return Err(format!("the hub answered writing the skill sources with {other:?}")),
        }
    }
    Err("the account's skill sources changed meanwhile; try again".into())
}
