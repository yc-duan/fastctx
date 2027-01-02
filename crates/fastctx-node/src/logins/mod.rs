//! This machine's login records and their derived listing.
//!
//! Scans and connection changes are explicit operations. Sign-in file
//! changes are identified by a background pass; another pass derives the
//! listing, including program selection, connection state, models and usage.
//! Readers take the last persisted projection and current in-memory progress.
//! Integration actions still check their current apply records.

pub(crate) mod change;
pub(crate) mod claude_catalog;
pub(crate) mod claude_plugins;
pub(crate) mod folders;
pub(crate) mod heard;
pub(crate) mod identify;
pub(crate) mod idle;
pub(crate) mod ids;
pub(crate) mod kept;
pub(crate) mod limits;
pub(crate) mod models;
pub mod moves;
mod others;
mod program;
mod read_limits;
pub(crate) mod refresh;
pub(crate) mod remote;
pub(crate) mod scan;
mod search_progress;
mod sign_in;
pub(crate) mod sign_in_refresh;
mod snapshot;
#[cfg(target_os = "linux")]
pub(crate) mod transfer;
pub(crate) use snapshot::claude_billing;
pub(crate) mod submitted;
pub(crate) mod watch;
pub(crate) mod workbench;

use fastctx_platform::sync::Mutex;
use fastctx_types::access::Written;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use fastctx_hosts::inventory::walk;
use fastctx_install::apply::{self, Host, Standing};
use fastctx_types::AgentName;
use fastctx_types::agents::{AgentHome, HomeFound, Integration};
use fastctx_types::ipc::Failure;
use fastctx_types::logins::{Found, MachineLogins};

use crate::Node;

/// The node's state of its logins beyond what is kept on disk.
#[derive(Default)]
pub(crate) struct Logins {
    /// Installed but not yet acknowledged as the only writer.
    #[cfg(target_os = "linux")]
    pub(crate) transferring: Mutex<std::collections::BTreeSet<PathBuf>>,
    #[cfg(target_os = "linux")]
    pub(crate) arrivals: Mutex<std::collections::BTreeMap<String, fastctx_types::ResidentId>>,
    #[cfg(target_os = "linux")]
    pub(crate) moved: Mutex<std::collections::BTreeMap<fastctx_types::ResidentId, crate::login_transfer::Arrival>>,
    #[cfg(target_os = "linux")]
    pub(crate) inherited: Mutex<std::collections::BTreeSet<fastctx_types::Address>>,
    #[cfg(target_os = "linux")]
    pub(crate) moving_login: AtomicBool,
    #[cfg(target_os = "linux")]
    pub(crate) restart_for_login: AtomicBool,
    /// Writing the kept records, one at a time.
    keeping: Mutex<()>,
    /// Giving logins their ids, one at a time (`ids`).
    giving_ids: Mutex<()>,
    /// Whether a scan of the usual places is under way.
    scanning: AtomicBool,
    /// The searches of the chosen folders under way.
    searches: folders::Searches,
    /// Changes of the list happen one at a time, as `fastctx apply` does.
    changing: crate::ranked::LoginChanges,
    /// The listed logins whose tools were not brought up to date by
    /// themselves, and why (`refresh`).
    drift: Mutex<Vec<(AgentName, PathBuf, fastctx_types::logins::Drift)>>,
    /// Whether bringing them up to date waits for the World program's
    /// replacement to be done (`refresh::replaced`).
    after_replacement: AtomicBool,
    /// Asking again the logins whose sign-in changed, one round at a time
    /// (`sign_in`).
    asking: crate::ranked::LoginAsking,
    /// The logins the workbench is open in, as last read (`workbench`).
    workbench: Mutex<workbench::Open>,
    /// What the heartbeat tells of it (`workbench::Told`).
    workbench_told: workbench::Told,
    /// Told when a login was connected or taken out, so that the files
    /// watched are those of the logins as they stand (`watch`).
    rewatch: Arc<tokio::sync::Notify>,
    /// Rebuilds the sign-in watch after the persisted login list changes.
    sign_in_watch: Arc<tokio::sync::Notify>,
    listing: snapshot::Listing,
    claude_catalog: claude_catalog::State,
}

/// The agents that keep logins.
pub(crate) const AGENTS: [&str; 2] = ["codex", "claude"];

/// The agents the workbench opens in: those that keep logins, and
/// Antigravity, connected through its configuration and driven over ACP.
pub(crate) const WORKBENCH: [&str; 3] = ["codex", "claude", crate::antigravity::HOST];

fn host(agent: &str) -> Result<Host, Failure> {
    match agent {
        "codex" => Ok(Host::Codex),
        "claude" => Ok(Host::Claude),
        _ => Err(Failure::not_run(format!("{agent} keeps no logins the World knows of"))),
    }
}

/// What finding the logins needs: the user's environment and home, the
/// default login of each agent, and the places an apply touches.
pub(crate) struct Context {
    pub env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    pub user_home: PathBuf,
    pub codex_default: PathBuf,
    pub claude_default: PathBuf,
    pub antigravity_default: PathBuf,
    pub places: apply::Places,
}

impl Context {
    pub(crate) fn of(node: &Node) -> Result<Self, Failure> {
        let env = crate::claude::environment()?;
        let user_home = fastctx_platform::user_home()
            .map_err(|error| Failure::new(format!("finding the home directory: {error}")))?;
        let claude_default = crate::homes::claude_default(&env, &user_home);
        let places = crate::agents::places(node, &env, &user_home, crate::claude::program());
        let antigravity_default = fastctx_install::agents::find(crate::antigravity::HOST)
            .expect("Antigravity is connected through its configuration")
            .home
            .resolve(&user_home, |name| {
                env.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone())
            });
        Ok(Self {
            codex_default: node.codex.default().config_home().to_path_buf(),
            claude_default,
            antigravity_default,
            env,
            user_home,
            places,
        })
    }

    /// The default login of `agent`; Claude Code's for a name the World does
    /// not drive, whose callers refuse it first.
    pub(crate) fn default_of(&self, agent: &str) -> &Path {
        match agent {
            "codex" => &self.codex_default,
            crate::antigravity::HOST => &self.antigravity_default,
            _ => &self.claude_default,
        }
    }
}

/// Known identities without credential probes or a system-directory scan.
pub(crate) fn identities(node: &Node, agent: &AgentName) -> Result<Vec<(PathBuf, bool)>, Failure> {
    host(agent.as_str())?;
    let context = Context::of(node)?;
    let kept = kept::read(node).map_err(|error| Failure::new(error.to_string()))?;
    let default = context.default_of(agent.as_str());
    Ok(dirs(node, &context, &kept, agent.as_str())?
        .into_iter()
        .map(|(dir, _)| {
            let is_default = crate::homes::same_dir(&dir, default);
            (dir, is_default)
        })
        .collect())
}

/// The record of this machine's logins, without waiting for identification:
/// as last projected, which a read waits for only where none was ever made
/// (`snapshot::before_reading`).
pub(crate) async fn here(node: &Arc<Node>) -> Result<MachineLogins, Failure> {
    snapshot::before_reading(node).await;
    own(node, snapshot::read(node)?)
}

/// The record as this computer's own accounts see it: with what they set.
fn own(node: &Node, mut logins: MachineLogins) -> Result<MachineLogins, Failure> {
    idle::fill(node, &idle::own(node), &mut logins);
    Ok(logins)
}

/// The record once what the call just changed is in it: the answer to a
/// call that changes a login shows the change.
pub(crate) async fn changed_here(node: &Arc<Node>) -> Result<MachineLogins, Failure> {
    snapshot::renew(node).await;
    own(node, snapshot::read(node)?)
}

/// What this machine answers of its agents and logins changed: its readers
/// here read again (`topics::LOGINS`), and the other machines are told by
/// their hubs, which ask again then and not before (`crate::elsewhere`).
pub(crate) fn changed(node: &Node) {
    node.topics.changed(fastctx_types::topics::LOGINS);
    crate::elsewhere::changed_here(node);
}

/// The same projection in the shape older clients read.
pub(crate) async fn agents(node: &Arc<Node>) -> Result<fastctx_types::agents::AgentsReply, Failure> {
    snapshot::before_reading(node).await;
    snapshot::agents(node)
}

/// The usage of `agent`'s login `dir` was read anew: its row is projected
/// again.
pub(crate) fn usage_read(node: &Node, agent: &str, dir: &Path) {
    if AGENTS.contains(&agent) {
        snapshot::quota(node, agent, dir);
    }
}

/// Each login of `agent` the World knows here, with how it knows of it:
/// the default one, those the last scan found or the user took up, those
/// the user took up since, and those the World's tools are put into.
fn dirs(node: &Node, context: &Context, kept: &kept::Kept, agent: &str) -> Result<Vec<(PathBuf, Found)>, Failure> {
    let mut dirs: Vec<(PathBuf, Found)> = vec![(context.default_of(agent).to_path_buf(), Found::Default)];
    let mut add = |dir: PathBuf, found: Found| {
        if !dirs.iter().any(|(known, _)| crate::homes::same_dir(known, &dir)) {
            dirs.push((dir, found));
        }
    };
    for login in &kept.of(agent).logins {
        add(login.dir.clone(), login.found);
    }
    let chosen = kept::chosen(node).map_err(|error| Failure::new(format!("reading the chosen logins: {error}")))?;
    for one in chosen.added.into_iter().filter(|one| one.agent.as_str() == agent) {
        let found = if in_folder(&chosen.folders, &one.dir) { Found::Elsewhere } else { Found::Added };
        add(one.dir, found);
    }
    let integrations = apply::integrations(&context.places)
        .map_err(|error| Failure::new(format!("reading the apply record: {error}")))?;
    let wanted = host(agent)?;
    for integration in integrations.into_iter().filter(|integration| integration.host == wanted) {
        add(fastctx_hosts::inventory::plain(&integration.home), Found::Added);
    }
    Ok(dirs)
}

/// Whether `dir` lies below one of the chosen `folders`: a login taken up
/// from what a folder's search found. Paths are matched by their text, as
/// the search wrote them: it follows no link, so none needs resolving.
fn in_folder(folders: &[PathBuf], dir: &Path) -> bool {
    let dir = walk::key(dir);
    folders.iter().any(|folder| folders::below(&dir, &walk::key(folder)))
}

/// Whether the World's tools are in the login `dir` of `host`.
fn standing(context: &Context, host: Host, dir: &Path) -> Result<Integration, String> {
    apply::status_at(&context.places, host, dir).map_err(|error| error.to_string()).map(|standing| match standing {
        Standing::Absent => Integration::Absent,
        Standing::Out => Integration::Out,
        Standing::In => Integration::In,
        Standing::Old => Integration::Old,
    })
}

/// The most specific login whose sessions a Claude transcript is among.
/// The Claude Code login a session's transcript is kept in, among those the
/// World knows here; the default one when it is in none of them.
pub(crate) fn claude_login_of(node: &Node, transcript: &Path) -> Result<PathBuf, Failure> {
    let context = Context::of(node)?;
    let kept = kept::read(node).map_err(|error| Failure::new(format!("reading the agents' logins: {error}")))?;
    let homes: Vec<AgentHome> = dirs(node, &context, &kept, "claude")?
        .into_iter()
        .map(|(dir, _)| AgentHome { dir, found: HomeFound::Added })
        .collect();
    Ok(owner(&homes, transcript).map(Path::to_path_buf).unwrap_or(context.claude_default))
}

fn owner<'a>(homes: &'a [AgentHome], transcript: &Path) -> Option<&'a Path> {
    crate::homes::limits_home(homes, transcript).map(|home| home.dir.as_path())
}

/// Turns the automatic naming of new conversations in a Codex login here on
/// or off. Known only for Codex; a login the scan does not yet list is added
/// to the record so the setting is kept.
pub(crate) fn set_title(node: &Node, agent: &AgentName, dir: &Path, on: bool) -> Result<(), Failure> {
    if agent.as_str() != "codex" {
        return Err(Failure::not_run("only Codex names its own conversations; Claude Code does its own"));
    }
    known(node, agent, dir)?;
    let dir = dir.to_path_buf();
    kept::change(node, move |kept| {
        kept.codex.untitled.retain(|known| !crate::homes::same_dir(known, &dir));
        if !on {
            kept.codex.untitled.push(dir);
        }
    })
    .map_err(|error| Failure::new(format!("keeping the login's naming: {error}")))
}

/// Sets what a week of the Codex or Claude Code login `dir` here is expected
/// to hold, in quota dollars, as its owner chooses, none being the World's
/// default; and, where given, how far a week's figure may stand from it, in
/// percent either way.
pub(crate) fn set_week(
    node: &Node,
    agent: &AgentName,
    dir: &Path,
    week: Option<fastctx_types::usage::Usd>,
    swing: Option<u8>,
) -> Result<(), Failure> {
    if !AGENTS.contains(&agent.as_str()) {
        return Err(Failure::not_run("only Codex and Claude Code logins keep their usage"));
    }
    if week.is_some_and(|week| week.0 == 0 || week > crate::usage::MOST_WEEK) {
        return Err(Failure::not_run(format!(
            "a login's week is an amount above zero and up to ${}",
            crate::usage::MOST_WEEK.0 / 1_000_000
        )));
    }
    if swing.is_some_and(|swing| swing > crate::usage::WIDEST_SWING) {
        return Err(Failure::not_run(format!(
            "a week's figure stands within 0 to {} percent of what the week is expected to hold",
            crate::usage::WIDEST_SWING
        )));
    }
    known(node, agent, dir)?;
    crate::usage::set_expected(node, agent.as_str(), dir, week, swing)
        .map_err(|error| Failure::new(format!("keeping the login's week: {error}")))?;
    snapshot::ask(node);
    Ok(())
}

/// Notify readers of the pause overlay without rescanning host installations.
pub(crate) fn pauses_changed(node: &Node) {
    changed(node);
}

/// Resets what everyone has used of this week of the Claude Code login `dir`
/// here, or takes such a reset back (`crate::usage::ResetAsked`).
pub(crate) fn reset_usage(
    node: &Node,
    agent: &AgentName,
    dir: &Path,
    asked: crate::usage::ResetAsked<'_>,
) -> Result<(), Failure> {
    if !AGENTS.contains(&agent.as_str()) {
        return Err(Failure::not_run("only Codex and Claude Code logins keep their usage"));
    }
    known(node, agent, dir)?;
    crate::usage::reset_usage(node, agent.as_str(), dir, asked)
        .map_err(|error| Failure::new(format!("resetting the week's usage: {error}")))?
        .map_err(Failure::not_run)?;
    snapshot::ask(node);
    Ok(())
}

/// What an interface of before asks to turn on or off: whether a week the
/// vendor cleared before its reset counts anew from then. No reset is looked
/// for in the readings any more (用户 2026-11-19: 任何情况，就是不要设置重置检
/// 测): its owner resets a week's usage by hand (`reset_usage`). Turning it
/// off is so already; turning it on is refused and says why.
pub(crate) fn set_resets_in_place(node: &Node, agent: &AgentName, dir: &Path, on: bool) -> Result<(), Failure> {
    if !AGENTS.contains(&agent.as_str()) {
        return Err(Failure::not_run("only Codex and Claude Code logins keep their usage"));
    }
    known(node, agent, dir)?;
    if on {
        return Err(Failure::not_run(
            "this machine no longer looks for a week's reset in the login's readings; its owner resets the week's usage by hand, from a newer Fastctx",
        ));
    }
    Ok(())
}

/// Whether the Codex login `dir` (the default one when none) names its new
/// conversations: on unless turned off there. Quiet about any trouble
/// reading the record: unread is the default, on.
pub(crate) fn codex_auto_title(node: &Node, dir: Option<&Path>) -> bool {
    let Ok(kept) = kept::read(node) else { return true };
    let default = node.codex.default().config_home().to_path_buf();
    let dir = dir.unwrap_or(&default);
    !kept.codex.untitled.iter().any(|known| crate::homes::same_dir(known, dir))
}

/// The login `dir` of `agent` is one the World knows here, listed or a
/// candidate; it must still be a directory.
pub(crate) fn known(node: &Node, agent: &AgentName, dir: &Path) -> Result<(), Failure> {
    known_dir(node, agent, dir).map(|_| ())
}

/// The login of `agent` that `dir` names here, by the folder the World
/// knows it by, whatever other spelling of that folder `dir` is; listed or
/// a candidate, and still a directory.
pub(crate) fn known_dir(node: &Node, agent: &AgentName, dir: &Path) -> Result<PathBuf, Failure> {
    let other = fastctx_install::agents::find(agent.as_str());
    if other.is_none() {
        host(agent.as_str())?;
    }
    let context = Context::of(node)?;
    let kept = kept::read(node).map_err(|error| Failure::new(format!("reading the agents' logins: {error}")))?;
    let dirs = match other {
        Some(other) => others::dirs(&context, &kept, other)?,
        None => dirs(node, &context, &kept, agent.as_str())?,
    };
    let Some((known, _)) = dirs.into_iter().find(|(known, _)| crate::homes::same_dir(known, dir)) else {
        return Err(Failure::not_run(format!(
            "{} is not a {agent} login known on {}; add it first",
            dir.display(),
            node.machine()
        )));
    };
    if !fastctx_platform::disk::is_dir(&known) {
        return Err(Failure::not_run(format!("{} is not a directory on {}", known.display(), node.machine())));
    }
    Ok(known)
}

/// Whether the World's tools are in `agent`'s login `dir` here, `None`
/// being the agent's default one: only such a login is the World's to use.
/// Answers the login as a session records it: `None` for the default one.
pub(crate) fn listed(node: &Node, agent: &str, dir: Option<&Path>) -> Result<Option<PathBuf>, Failure> {
    let context = Context::of(node)?;
    if agent == crate::antigravity::HOST {
        return others::listed(node, &context, dir);
    }
    let wanted = host(agent)?;
    let default = context.default_of(agent).to_path_buf();
    let dir = dir.map(Path::to_path_buf).unwrap_or_else(|| default.clone());
    let integration = standing(&context, wanted, &dir)
        .map_err(|error| Failure::new(format!("reading how {} stands: {error}", dir.display())))?;
    if integration != Integration::In {
        return Err(Failure::not_run(format!(
            "the {agent} login {} on {} is not in its agent list: the World uses a login once its tools are put into it on the agents page",
            dir.display(),
            node.machine()
        )));
    }
    if !fastctx_platform::disk::is_dir(&dir) {
        return Err(Failure::not_run(format!("{} is no longer a directory on {}", dir.display(), node.machine())));
    }
    Ok((!crate::homes::same_dir(&dir, &default)).then_some(dir))
}

/// The record of `machine`, or of this one and every machine the asker may
/// use, each as it keeps it; `at_once`, as `Call::AgentLogins` says.
pub(crate) async fn query(
    node: &Arc<Node>,
    acting: &fastctx_types::access::Acting,
    machine: Option<Written>,
    at_once: bool,
) -> Result<fastctx_types::logins::WorldLogins, Failure> {
    remote::query(node, acting, machine, at_once).await
}

/// Takes up `dir` as a candidate login of `agent`: a folder the user chose
/// that is a login, or one a folder's search found. Who is logged in there
/// is read (`identify::asked`), never its limits; the directory is kept
/// among those the user took up.
pub(crate) async fn take_up(node: &Arc<Node>, agent: AgentName, dir: PathBuf) -> Result<MachineLogins, Failure> {
    if let Some(other) = fastctx_install::agents::find(agent.as_str()) {
        if !dir.is_absolute() {
            return Err(Failure::not_run(format!("{} is not an absolute path", dir.display())));
        }
        let node_here = node.clone();
        fastctx_platform::task::spawn_blocking(move || others::take_up(&node_here, other, dir))
            .await
            .map_err(|error| Failure::new(error.to_string()))??;
        return changed_here(node).await;
    }
    let agent: &'static str = match host(agent.as_str())? {
        Host::Codex => "codex",
        Host::Claude => "claude",
    };
    if !dir.is_absolute() {
        return Err(Failure::not_run(format!("{} is not an absolute path", dir.display())));
    }
    let (found, default, programs, signed, credential, env) = {
        let (node, dir) = (node.clone(), dir.clone());
        fastctx_platform::task::spawn_blocking(move || {
            if !fastctx_platform::disk::is_dir(&dir) {
                return Err(Failure::not_run(format!("{} is not a directory on {}", dir.display(), node.machine())));
            }
            let context = Context::of(&node)?;
            let kept =
                kept::read(&node).map_err(|error| Failure::new(format!("reading the agents' logins: {error}")))?;
            let chosen =
                kept::folders(&node).map_err(|error| Failure::new(format!("reading the chosen folders: {error}")))?;
            let name = AgentName::try_from(agent).expect("an agent's name");
            kept::add(&node, &name, &dir).map_err(|error| Failure::new(format!("keeping the added login: {error}")))?;
            let default = crate::homes::same_dir(&dir, context.default_of(agent));
            let found = if default {
                Found::Default
            } else if in_folder(&chosen, &dir) {
                Found::Elsewhere
            } else {
                Found::Added
            };
            let signed = sign_in::now(&context, agent, &dir);
            let credential = sign_in::credential(&context, agent, &dir);
            Ok::<_, Failure>((found, default, kept.of(agent).programs.clone(), signed, credential, context.env))
        })
        .await
        .map_err(|error| Failure::new(error.to_string()))??
    };
    let asked = identify::asked(node, agent, &dir, default, programs, env).await;
    {
        let (node, dir) = (node.clone(), dir.clone());
        fastctx_platform::task::spawn_blocking(move || {
            kept::change(&node, |kept| {
                let logins = &mut kept.of_mut(agent).logins;
                let before = logins
                    .iter()
                    .position(|known| crate::homes::same_dir(&known.dir, &dir))
                    .map(|at| logins.remove(at));
                logins.retain(|known| !crate::homes::same_dir(&known.dir, &dir));
                logins.push(kept::KeptLogin::asked(dir, found, asked, signed, credential, before.as_ref()));
            })
            .map_err(|error| Failure::new(format!("keeping the login: {error}")))
        })
        .await
        .map_err(|error| Failure::new(error.to_string()))??;
    }
    changed_here(node).await
}

/// Claude configuration directories already known on this machine.
pub(crate) fn claude_directories(node: &Node) -> Result<Vec<PathBuf>, Failure> {
    let context = Context::of(node)?;
    let kept = kept::read(node).map_err(|e| Failure::new(e.to_string()))?;
    Ok(dirs(node, &context, &kept, "claude")?.into_iter().map(|(dir, _)| dir).collect())
}
