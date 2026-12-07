//! The logins of the agents connected through their configuration alone
//! (`fastctx_install::agents`, `world-layers.md`, 支持尽可能多的智能体): a
//! home each, where the agent keeps one, connected or not, and who its
//! files say is logged in. Nothing is asked of the agent's program and
//! nothing goes over the network; their limits and usage are the
//! workbench's, which they have none of.

use std::path::{Path, PathBuf};

use fastctx_install::agents::Agent;
use fastctx_install::apply;
use fastctx_types::AgentName;
use fastctx_types::agents::{Fact, Integration};
use fastctx_types::ipc::Failure;
use fastctx_types::logins::{AgentLogins, Found, Identified, Login, LoginChange};
use jiff::Timestamp;

use super::Context;
use super::kept::{Kept, KeptLogin};

/// The home the agent keeps by default, as the user's environment places it.
pub(super) fn default_home(context: &Context, agent: &Agent) -> PathBuf {
    agent.home.resolve(&context.user_home, |name| {
        context.env.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone())
    })
}

/// Whether `agent` is in `home`: the home is there, or where it says what
/// only it keeps, one of those.
fn present(agent: &Agent, home: &Path) -> bool {
    if agent.marks.is_empty() {
        return fastctx_platform::disk::is_dir(home);
    }
    agent
        .marks
        .iter()
        .any(|mark| fastctx_platform::disk::exists(fastctx_install::agents::located(home, mark)).unwrap_or(false))
}

/// Where `agent` keeps who is logged in: its data directory where it keeps
/// one apart, else `home`.
fn data_dir(context: &Context, agent: &Agent, home: &Path) -> PathBuf {
    match &agent.data {
        Some(data) => data.resolve(&context.user_home, |name| {
            context.env.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone())
        }),
        None => home.to_path_buf(),
    }
}

/// Each home of `agent` the World knows here: its default one where it is
/// there, those the last scan found, and those Fastctx is connected to.
pub(super) fn dirs(context: &Context, kept: &Kept, agent: &Agent) -> Result<Vec<(PathBuf, Found)>, Failure> {
    let mut dirs: Vec<(PathBuf, Found)> = Vec::new();
    let mut add = |dir: PathBuf, found: Found| {
        if !dirs.iter().any(|(known, _)| crate::homes::same_dir(known, &dir)) {
            dirs.push((dir, found));
        }
    };
    let home = default_home(context, agent);
    if present(agent, &home) {
        add(home, Found::Default);
    }
    for login in &kept.of(agent.name).logins {
        add(login.dir.clone(), login.found);
    }
    let integrations = apply::agent_integrations(&context.places)
        .map_err(|error| Failure::new(format!("reading the agents' records: {error}")))?;
    for (_, home) in integrations.into_iter().filter(|(name, _)| name == agent.name) {
        add(fastctx_hosts::inventory::plain(&home), Found::Added);
    }
    Ok(dirs)
}

/// Takes up `dir` as a login of `agent`, one the user chose: kept among the
/// logins the World knows here, with who its files say is logged in.
pub(super) fn take_up(node: &crate::Node, agent: &Agent, dir: PathBuf) -> Result<(), Failure> {
    if !fastctx_platform::disk::is_dir(&dir) {
        return Err(Failure::not_run(format!("{} is not a directory on {}", dir.display(), node.machine())));
    }
    if agent.name == crate::antigravity::HOST && !crate::antigravity::is_login_folder(&dir) {
        return Err(crate::antigravity::not_login_folder(&dir));
    }
    let context = Context::of(node)?;
    let found =
        if crate::homes::same_dir(&dir, &default_home(&context, agent)) { Found::Default } else { Found::Added };
    let login = asked(&context, dir.clone(), found, agent);
    super::kept::change(node, |kept| {
        let logins = &mut kept.of_mut(agent.name).logins;
        logins.retain(|known| !crate::homes::same_dir(&known.dir, &dir));
        logins.push(login);
    })
    .map_err(|error| Failure::new(format!("keeping the login: {error}")))
}

/// What a scan keeps of `agent`: its default home, where it is there, with
/// who its files say is logged in.
pub(super) fn scanned(context: &Context, agent: &Agent) -> Vec<KeptLogin> {
    let home = default_home(context, agent);
    if !present(agent, &home) {
        return Vec::new();
    }
    vec![asked(context, home, Found::Default, agent)]
}

fn asked(context: &Context, dir: PathBuf, found: Found, agent: &Agent) -> KeptLogin {
    let who = match (agent.identity)(&data_dir(context, agent, &dir)) {
        Some(identity) => Fact::known(identity),
        None => Fact::unavailable("its files name no account"),
    };
    KeptLogin {
        dir,
        found,
        identified: Identified { at: Timestamp::now(), who },
        launcher: None,
        asked_file: None,
        models: Vec::new(),
        signed: None,
        credential: None,
        credential_rule: 0,
        account_signed: None,
    }
}

/// The login `dir` of Antigravity (its default one where none) when Fastctx
/// is connected to it, as a conversation records it: `None` for the default
/// one. Only such a login is the World's to use.
pub(super) fn listed(node: &crate::Node, context: &Context, dir: Option<&Path>) -> Result<Option<PathBuf>, Failure> {
    let agent = fastctx_install::agents::find(crate::antigravity::HOST).expect("Antigravity is listed");
    let default = default_home(context, agent);
    let dir = dir.map(Path::to_path_buf).unwrap_or_else(|| default.clone());
    let connected = apply::agent_connected(&context.places, agent, &dir)
        .map_err(|error| Failure::new(format!("reading how {} stands: {error}", dir.display())))?;
    if !connected {
        return Err(Failure::not_run(format!(
            "the antigravity login {} on {} is not connected: the World uses a login once its tools are put into it on the agents page",
            dir.display(),
            node.machine()
        )));
    }
    if !fastctx_platform::disk::is_dir(&dir) {
        return Err(Failure::not_run(format!("{} is no longer a directory on {}", dir.display(), node.machine())));
    }
    Ok((!crate::homes::same_dir(&dir, &default)).then_some(dir))
}

/// The agent's logins as the interface lists them: connected ones listed,
/// the rest candidates, and what a connected one waits for the user for.
pub(super) fn side(
    node: &crate::Node,
    context: &Context,
    kept: &Kept,
    agent: &Agent,
    changes: &[(AgentName, PathBuf, LoginChange)],
) -> Result<AgentLogins, Failure> {
    let mut side = AgentLogins { title: Some(agent.title.to_owned()), ..AgentLogins::default() };
    let default = default_home(context, agent);
    for (dir, found) in dirs(context, kept, agent)? {
        let connected = apply::agent_connected(&context.places, agent, &dir)
            .map_err(|error| Failure::new(format!("reading how {} stands: {error}", dir.display())))?;
        let known = kept.of(agent.name).logins.iter().find(|login| crate::homes::same_dir(&login.dir, &dir));
        let login = Login {
            default: crate::homes::same_dir(&dir, &default),
            found,
            identity: Some(
                known
                    .map(|login| login.identified.clone())
                    .unwrap_or_else(|| asked(context, dir.clone(), found, agent).identified),
            ),
            limits: if agent.name == crate::antigravity::HOST && connected {
                crate::antigravity::limits::kept(node, &dir)
            } else {
                Fact::unavailable("only the workbench reads limits")
            },
            programs: Vec::new(),
            integration: if connected { Integration::In } else { Integration::Absent },
            unattended: None,
            auto_title: false,
            reset_in_place: false,
            week: None,
            swing: None,
            launcher: (agent.name == crate::antigravity::HOST)
                .then(|| crate::antigravity::program::locate(&node.root, &context.env, &context.user_home))
                .flatten()
                .map(|(path, version)| fastctx_types::logins::Launcher { path, version, desktop_app: false }),
            models: if agent.name == crate::antigravity::HOST && connected {
                crate::antigravity::models::of(node, &dir)
            } else {
                Vec::new()
            },
            model_edits: None,
            idle_compaction: None,
            change: change_of(changes, agent, &dir),
            drift: if connected { super::refresh::of(node, agent.name, &dir) } else { None },
            workbench: connected && super::workbench::known(node, agent.name, &dir) == Some(true),
            ledger: None,
            mine: None,
            pauses: Vec::new(),
            auto_off: false,
            dir,
        };
        if connected {
            side.listed.push(login);
        } else {
            side.candidates.push(login);
        }
    }
    Ok(side)
}

fn change_of(changes: &[(AgentName, PathBuf, LoginChange)], agent: &Agent, dir: &Path) -> Option<LoginChange> {
    changes
        .iter()
        .find(|(owner, path, _)| owner.as_str() == agent.name && crate::homes::same_dir(path, dir))
        .map(|(_, _, change)| change.clone())
}
