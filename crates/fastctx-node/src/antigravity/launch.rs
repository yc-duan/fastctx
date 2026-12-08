//! How an Antigravity conversation's process is started: the program found
//! here, running Fastctx's custom agent with every permission let through,
//! in the user's environment with the conversation's identity, and with its
//! login's folder as the `.gemini` of the home Antigravity reads.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fastctx_hosts::acp::{Conversation, Event, Launch};
use fastctx_types::access::Acting;
use fastctx_types::ipc::Failure;
use fastctx_types::{Address, ResidentId};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::Node;

/// The folder Antigravity keeps its login in, under the home it reads.
const LOGIN_FOLDER: &str = ".gemini";

/// Whether `dir` is a folder Antigravity reads a login from: one named
/// `.gemini`, without regard to case on Windows, which names folders so.
pub(crate) fn is_login_folder(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| if cfg!(windows) { name.eq_ignore_ascii_case(LOGIN_FOLDER) } else { name == LOGIN_FOLDER })
}

/// Why `dir` is not a login Antigravity reads.
pub(crate) fn not_login_folder(dir: &Path) -> Failure {
    Failure::not_run(format!(
        "Antigravity reads its login from a folder named {LOGIN_FOLDER} in its home; {} is not one",
        dir.display()
    ))
}

/// Starts the process of conversation `id`, working for `acting` without the
/// account's MCP servers `mcp_off`, whose login is `home` (the default one
/// where none), working from `cwd`, and greets it. The account's profile is
/// read as this node knows it now; waiting for it from its hubs is the
/// caller's (`profile::session::ready`), before it holds anything of the
/// conversation.
pub(super) async fn start(
    node: &Arc<Node>,
    id: &ResidentId,
    acting: &Acting,
    mcp_off: &BTreeSet<String>,
    home: Option<&Path>,
    cwd: &Path,
) -> Result<(Arc<Conversation>, UnboundedReceiver<Event>), Failure> {
    let launch = {
        let (node, id, acting, mcp_off) = (node.clone(), id.clone(), acting.clone(), mcp_off.clone());
        let (home, cwd) = (home.map(Path::to_path_buf), cwd.to_path_buf());
        fastctx_platform::task::blocking(move || launch(&node, &id, (&acting, &mcp_off), home.as_deref(), &cwd)).await?
    };
    let log = {
        let node = node.clone();
        Arc::new(move |line: String| node.log.line(line)) as fastctx_hosts::acp::Log
    };
    let (conversation, events) = Conversation::start(launch, log).await.map_err(Failure::new)?;
    Ok((conversation, events))
}

fn launch(
    node: &Node,
    id: &ResidentId,
    servers: (&Acting, &BTreeSet<String>),
    home: Option<&Path>,
    cwd: &Path,
) -> Result<Launch, Failure> {
    let (mut env, login, user_home) = environment(node, home)?;
    let address = Address { machine: node.machine(), resident: id.clone() };
    env.extend([
        ("FASTCTX_HOME".into(), node.root.clone().into_os_string()),
        ("FASTCTX_RESIDENT".into(), address.tag().into()),
        ("FASTCTX_AGENT_HOME".into(), login.clone().into_os_string()),
    ]);
    let program = super::program::find(&node.root, &env, &user_home)?;
    // Only for a program that starts: nothing changes in its login before.
    relayed(node, id, servers, &login)?;
    node.log.line(format_args!("starting Antigravity {} ({}) for {id}", program.version, program.path.display()));
    let mut args = program.before.clone();
    args.extend(fastctx_hosts::acp::antigravity::args(fastctx_install::agents::antigravity::WORKBENCH_AGENT));
    Ok(Launch { program: program.path, args, cwd: PathBuf::from(cwd), env, name: "Antigravity".into() })
}

/// Readies the account's MCP servers conversation `id` relays through the
/// World's server, as its login `login` declares that server's tools
/// (`super::schemas`). Without them it starts all the same, with the World's
/// tools alone; never with servers it was given before, so it does not start
/// where that list can be neither written nor taken away.
fn relayed(
    node: &Node,
    id: &ResidentId,
    (acting, mcp_off): (&Acting, &BTreeSet<String>),
    login: &Path,
) -> Result<(), Failure> {
    if let Err(failure) = crate::profile::session::relayed(node, id, acting, mcp_off) {
        node.log.line(format_args!("{id} starts without the account's MCP servers: {}", failure.message));
        let list = node.world.conversation(id).path().join(fastctx_types::profile::RELAYED_SERVERS);
        if let Err(error) = fastctx_platform::disk::remove_file(&list)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(Failure::new(format!(
                "the conversation's MCP servers could not be written ({}), nor its earlier list removed: {error}",
                failure.message
            )));
        }
    }
    if let Err(error) = super::schemas::hold(login) {
        node.log.line(format_args!(
            "the {} login declares its MCP tools by name only, as Antigravity does by default: {error}",
            login.display()
        ));
    }
    Ok(())
}

/// The login Antigravity reads when it is given none: `.gemini` in the
/// user's home.
pub(super) fn default_login() -> Option<PathBuf> {
    fastctx_platform::user_home().ok().map(|home| home.join(LOGIN_FOLDER))
}

/// The variables a program is started with, each a name and its value.
pub(super) type Environment = Vec<(OsString, OsString)>;

/// The program, environment and home to run Antigravity's own commands in
/// for the login `dir`, as for none of its conversations.
pub(super) fn for_login(node: &Node, dir: &Path) -> Result<(super::program::Program, Environment, PathBuf), Failure> {
    let user_home =
        fastctx_platform::user_home().map_err(|error| Failure::new(format!("finding the home directory: {error}")))?;
    let default = user_home.join(LOGIN_FOLDER);
    let home = (!crate::homes::same_dir(dir, &default)).then_some(dir);
    let (env, _, user_home) = environment(node, home)?;
    let program = super::program::find(&node.root, &env, &user_home)?;
    Ok((program, env, user_home))
}

/// The user's environment as Antigravity is started in for the login
/// `home` (its default one where none): without the World's own variables,
/// with the home it reads its login from. Also the login's folder and the
/// home Antigravity reads.
fn environment(node: &Node, home: Option<&Path>) -> Result<(Environment, PathBuf, PathBuf), Failure> {
    let user_home =
        fastctx_platform::user_home().map_err(|error| Failure::new(format!("finding the home directory: {error}")))?;
    let mut env: Environment = node
        .antigravity
        .environment
        .iter()
        .filter(|(name, _)| !name.to_string_lossy().to_ascii_uppercase().starts_with("FASTCTX_"))
        .cloned()
        .collect();
    let Some(home) = home else { return Ok((env, user_home.join(LOGIN_FOLDER), user_home)) };
    let parent = home.parent().filter(|_| is_login_folder(home)).ok_or_else(|| not_login_folder(home))?;
    let names: &[&str] = if cfg!(windows) { &["USERPROFILE", "HOME"] } else { &["HOME"] };
    env.retain(|(name, _)| !names.iter().any(|known| name.eq_ignore_ascii_case(known)));
    for name in names {
        env.push(((*name).into(), parent.as_os_str().to_owned()));
    }
    Ok((env, home.to_path_buf(), parent.to_path_buf()))
}
