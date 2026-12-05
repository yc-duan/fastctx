//! The account's prompts and subagents as files any program may change
//! (`design-3`, 2). On each computer the account owns (`crate::user_files`),
//! `~/.fastctx/prompts/` holds what each family is given, `CLAUDE.md` and
//! `AGENTS.md`, and what the main agent is told of its subagents,
//! `subagents.md`; `~/.fastctx/agents/` holds each Claude subagent as
//! `<name>.md` (`fastctx_types::profile::agent_file`). Each is written from
//! the profile the hub keeps, and what another program changes in one is
//! taken in as the profile's next version, merged by line with what was
//! written meanwhile; what cannot be merged or kept is kept aside under
//! `world/unsaved/` and said. A prompt's file removed gives that family none,
//! and is written again empty; a subagent's file removed takes it away, and a
//! new one adds one. A folder gone whole is written again. A machine shared
//! whole is given its owner's files and takes nothing in.

mod agents;
mod disk;

use crate::Node;
use crate::user_files::Place;
use disk::Found;
use fastctx_net::link::Link;
use fastctx_platform::sync::Mutex;
use fastctx_types::AccountName;
use fastctx_types::access::HubAccount;
use fastctx_types::profile::Profile;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// What the node keeps of the files between passes.
#[derive(Default)]
pub(crate) struct Files {
    wake: tokio::sync::Notify,
    /// What was said of a file not taken in as it stands, said once until
    /// it changes.
    said: Mutex<HashMap<PathBuf, String>>,
    /// One pass at a time.
    running: tokio::sync::Mutex<()>,
}

/// Something of the account's profile may have moved, here or at the hub:
/// a pass soon.
pub(crate) fn poke(node: &Node) {
    node.profile_files.wake.notify_one();
}

/// Passes over the files as the node starts, whenever poked, and every
/// minute while commands run here, ten otherwise; a drill may have it pass
/// as often as `FASTCTX_LAB_TAKE_IN_SECONDS` says.
pub(crate) fn start(node: &Arc<Node>) {
    let node = Arc::downgrade(node);
    let lab = std::env::var("FASTCTX_LAB_TAKE_IN_SECONDS").ok().and_then(|seconds| seconds.parse::<u64>().ok());
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            loop {
                let Some(alive) = node.upgrade() else { return };
                pass(&alive).await;
                let busy = crate::jobs::lately(&alive, Duration::from_secs(10 * 60));
                let every = Duration::from_secs(lab.unwrap_or(if busy { 60 } else { 600 }));
                let woken = alive.clone();
                drop(alive);
                let _ = tokio::time::timeout(every, woken.profile_files.wake.notified()).await;
            }
        }
    });
}

async fn pass(node: &Arc<Node>) {
    let _one = node.profile_files.running.lock().await;
    for (link, account, opened) in crate::user_files::owned(node) {
        if let Err(error) = network(node, &link, &account, opened).await {
            node.log.line(format_args!("keeping the prompts and subagents of {account} as files: {error}"));
        }
    }
}

/// What a pass over one network's files works with.
struct Here<'a> {
    node: &'a Arc<Node>,
    link: &'a Arc<Link>,
    account: &'a AccountName,
    whose: HubAccount,
    /// The machine is shared whole: nothing is taken in.
    shared: bool,
}

impl Here<'_> {
    fn profile(&self) -> Result<Profile, String> {
        self.link.profile_read(self.account).map(|view| view.profile)
    }

    /// Says `said` of `file`: in the log, and to the next command of a
    /// conversation working for the account.
    fn tell(&self, file: &Path, said: &str) {
        let line = format!("{}: {said}", file.display());
        self.node.log.line(format_args!("{line}"));
        self.node.replicas.told.push_account(&self.whose, line);
    }

    /// Says `said` of `file` unless it was said of it last.
    fn said_once(&self, file: &Path, said: &str) {
        let fresh =
            self.node.profile_files.said.lock().insert(file.to_path_buf(), said.to_string()).as_deref() != Some(said);
        if fresh {
            self.tell(file, said);
        }
    }

    fn unsay(&self, file: &Path) {
        self.node.profile_files.said.lock().remove(file);
    }

    /// Keeps `bytes`, what stood in `file`, aside; where, or why not.
    fn keep(&self, file: &Path, bytes: &[u8]) -> String {
        match crate::replicas::intake::keep_aside(&self.node.world, "profile", file, bytes) {
            Ok(kept) => format!("what it held is kept at {}", kept.display()),
            Err(error) => format!("what it held could not be kept: {error}"),
        }
    }
}

async fn network(node: &Arc<Node>, link: &Arc<Link>, account: &AccountName, opened: i64) -> Result<(), String> {
    let (profiles, families, subagents) = {
        let view = link.view();
        (view.profiles, view.family_prompts, view.subagents)
    };
    if !profiles || !families {
        return Ok(());
    }
    let place = crate::user_files::place_of(node, link, account, opened).await?;
    let hub = link.membership().id.clone();
    let here = Here {
        node,
        link,
        account,
        whose: HubAccount { hub: hub.clone(), account: account.clone() },
        shared: crate::replicas::intake::shared_whole(node, &hub),
    };
    prompts(&here, &place, subagents).await?;
    if subagents {
        agents::pass(&here, &place).await?;
    }
    Ok(())
}

/// What a change found in a file comes to, against what the profile has now
/// (`record`) and what was written (`base`); none of each is no file, no
/// subagent.
#[derive(Debug, PartialEq, Eq)]
enum Comes {
    /// The profile has it already.
    Already,
    /// Taken as the next version: this text, or none where it is taken away.
    Take(Option<String>),
    /// Changed elsewhere too, and not to be merged: kept aside, and the
    /// profile's written over it.
    Apart,
}

fn comes(base: Option<&str>, record: Option<&str>, local: Option<&str>) -> Comes {
    if local == record {
        return Comes::Already;
    }
    if base == record {
        return Comes::Take(local.map(str::to_string));
    }
    match (base, record, local) {
        (Some(base), Some(record), Some(local)) => match fastctx_types::write::merge::try_merge(base, record, local) {
            Some(merged) => Comes::Take(Some(merged)),
            None => Comes::Apart,
        },
        _ => Comes::Apart,
    }
}

/// Why a change was not taken: never to be, or not yet.
enum Failed {
    Refused(String),
    Later(String),
}

/// A prompt's file, and what of the profile it holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prompt {
    Claude,
    Codex,
    Subagents,
}

impl Prompt {
    fn file(self) -> &'static str {
        match self {
            Prompt::Claude => "CLAUDE.md",
            Prompt::Codex => "AGENTS.md",
            Prompt::Subagents => "subagents.md",
        }
    }

    /// What the profile gives as it.
    fn of(self, profile: &Profile) -> String {
        match self {
            Prompt::Claude => profile.prompt_for("claude").to_string(),
            Prompt::Codex => profile.prompt_for("codex").to_string(),
            Prompt::Subagents => profile.subagents.clone().unwrap_or_default().instructions,
        }
    }

    /// Writes `text` as it into the profile, over the version read.
    async fn commit(self, here: &Here<'_>, text: String) -> Result<(), Failed> {
        let mut profile = here.profile().map_err(Failed::Later)?;
        match self {
            Prompt::Claude | Prompt::Codex => {
                let mut prompts = profile.prompts.clone().unwrap_or_default();
                if self == Prompt::Claude {
                    prompts.claude = Some(text);
                } else {
                    prompts.codex = Some(text);
                }
                profile.prompts = Some(prompts);
                profile.validate().map_err(Failed::Refused)?;
                here.link.profile_write(here.account, profile).await.map(|_| ()).map_err(Failed::Later)
            }
            Prompt::Subagents => {
                let mut subagents = profile.subagents.clone().unwrap_or_default();
                subagents.instructions = text;
                subagents.validate().map_err(Failed::Refused)?;
                here.link
                    .profile_subagents_set(here.account, profile.version, subagents)
                    .await
                    .map(|_| ())
                    .map_err(Failed::Later)
            }
        }
    }
}

/// The prompts' folder: what changed there taken in, then each file brought
/// to what the profile gives.
async fn prompts(here: &Here<'_>, place: &Place, subagents: bool) -> Result<(), String> {
    let dir = place.dir("prompts");
    let state = disk::State::at(place.state("prompts"));
    let mut written = state.load().await?;
    let whole = fastctx_platform::disk::is_dir(&dir);
    let which: Vec<Prompt> = [Prompt::Claude, Prompt::Codex, Prompt::Subagents]
        .into_iter()
        .filter(|which| *which != Prompt::Subagents || subagents)
        .collect();
    for which in which {
        let file = dir.join(which.file());
        let found = disk::read(&file).await?;
        let base = written.get(which.file()).cloned();
        // A prompt's file removed gives that family none; the folder gone
        // whole is written again.
        let local = match &found {
            Found::Unread(why) => {
                here.said_once(&file, &format!("not taken in: {why}"));
                continue;
            }
            Found::Absent if !whole || base.is_none() => None,
            Found::Absent => Some(String::new()),
            Found::Text(text) => (Some(text) != base.as_ref()).then(|| text.clone()),
        };
        if let Some(local) = local {
            let record = which.of(&here.profile()?);
            if here.shared {
                let kept = found.text().map(|text| here.keep(&file, text.as_bytes())).unwrap_or_default();
                here.tell(&file, &format!("a machine shared whole takes no change in; {kept}"));
                written.insert(which.file().into(), local);
            } else {
                match comes(base.as_deref(), Some(&record), Some(&local)) {
                    Comes::Already => {
                        written.insert(which.file().into(), local);
                    }
                    Comes::Take(Some(text)) => match which.commit(here, text.clone()).await {
                        Ok(()) => {
                            here.unsay(&file);
                            here.tell(&file, "taken in as the profile's next version");
                            // Merged with what came meanwhile: the file is
                            // brought to it below.
                            written.insert(which.file().into(), local);
                        }
                        Err(Failed::Refused(why)) => {
                            let kept = here.keep(&file, local.as_bytes());
                            here.tell(
                                &file,
                                &format!("not taken: {why}; {kept}, and the file holds the profile's again"),
                            );
                            written.insert(which.file().into(), local);
                        }
                        Err(Failed::Later(why)) => {
                            here.node.log.line(format_args!("{}: taken in later: {why}", file.display()));
                            continue;
                        }
                    },
                    Comes::Take(None) | Comes::Apart => {
                        let kept = here.keep(&file, local.as_bytes());
                        here.tell(
                            &file,
                            &format!("changed here and elsewhere at once; {kept}, and the file holds the profile's"),
                        );
                        written.insert(which.file().into(), local);
                    }
                }
            }
            state.save(&written).await?;
        }
        // Brought to what the profile gives, over what was written or taken.
        let record = which.of(&here.profile()?);
        let base = written.get(which.file()).cloned();
        let now = disk::read(&file).await?;
        let holds = now.text().map(str::to_string);
        if holds.as_deref() == Some(record.as_str()) {
            if base.as_deref() != Some(record.as_str()) {
                written.insert(which.file().into(), record);
                state.save(&written).await?;
            }
            continue;
        }
        // Changed here since it was read: the next pass takes it in. A file
        // removed and taken so is written again empty.
        if !untouched(holds.as_deref(), base.as_deref(), whole) {
            continue;
        }
        let displaced = disk::bring(&file, Some(&record), holds.as_deref()).await?;
        written.insert(which.file().into(), record);
        state.save(&written).await?;
        if let Some(bytes) = displaced {
            let kept = here.keep(&file, &bytes);
            here.tell(&file, &format!("written over just as another program saved it; {kept}"));
        }
    }
    Ok(())
}

/// Whether a file holding `holds` (none: no file) is as it was last written
/// or taken (`base`), and so may be written over; a file gone from a folder
/// gone whole is.
fn untouched(holds: Option<&str>, base: Option<&str>, whole: bool) -> bool {
    match (holds, base) {
        (Some(holds), Some(base)) => holds == base,
        (None, None) => true,
        (None, Some(base)) => !whole || base.is_empty(),
        (Some(_), None) => false,
    }
}

/// Takes `found`, the files of a folder by name, against what was written;
/// the change of each.
fn changed<'a>(
    found: &'a BTreeMap<String, Found>,
    written: &'a BTreeMap<String, String>,
) -> impl Iterator<Item = (&'a str, Option<&'a str>)> + 'a {
    let names: std::collections::BTreeSet<&str> = found.keys().chain(written.keys()).map(String::as_str).collect();
    names.into_iter().filter_map(move |name| {
        let base = written.get(name).map(String::as_str);
        match found.get(name) {
            Some(Found::Text(text)) if Some(text.as_str()) != base => Some((name, Some(text.as_str()))),
            Some(_) => None,
            None if base.is_some() => Some((name, None)),
            None => None,
        }
    })
}
