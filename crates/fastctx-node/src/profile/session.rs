//! The account layer of one conversation, generated without touching a login.

use crate::Node;
use fastctx_types::MachineName;
use fastctx_types::{
    ResidentId,
    access::Acting,
    ipc::Failure,
    profile::{Entry, Profile},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

fn write_session_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    match fastctx_platform::disk::read(path) {
        Ok(held) if held == bytes => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fastctx_platform::publish(path, bytes, fastctx_platform::Permissions::Private)
}

pub(crate) const INTRO: &str = "The user's own instructions for all work for them; follow them:";

/// A first use can arrive before the hub's directory notification that
/// grants this machine the account's full profile. Read that acknowledged view,
/// once the hub has given this connection its own: what a conversation is
/// started as (whether it assists another account) is kept for good.
pub(crate) async fn ready(node: &Node, acting: &Acting) -> Result<(), Failure> {
    node.settled_for(acting).await;
    let Acting::Accounts { accounts } = acting else {
        return Ok(());
    };
    let [account] = accounts.as_slice() else {
        return Ok(());
    };
    let link = node
        .link_of(&account.hub)
        .ok_or_else(|| Failure::not_run("the conversation's account is no longer connected"))?;
    if !link.view().may_act_for(&account.account, &link.view().me) {
        link.refresh().await.map_err(Failure::new)?;
    }
    if link.view().profiles {
        link.profile_read(&account.account).map_err(Failure::new)?;
    }
    Ok(())
}

/// Whether `acting` is the one account of a hub this machine is on that its
/// view says it may not act for now.
fn refused(node: &Node, acting: &Acting) -> bool {
    let Acting::Accounts { accounts } = acting else { return false };
    let [account] = accounts.as_slice() else { return false };
    node.link_of(&account.hub).is_some_and(|link| {
        let view = link.view();
        !view.may_act_for(&account.account, &view.me)
    })
}

pub(crate) fn get(node: &Node, acting: &Acting) -> Profile {
    let Acting::Accounts { accounts } = acting else { return Profile::default() };
    let [account] = accounts.as_slice() else { return Profile::default() };
    node.link_of(&account.hub)
        .and_then(|link| link.profile_read(&account.account).ok())
        .filter(|v| v.kept)
        .map(|v| v.profile)
        .unwrap_or_default()
}
/// What the agents of the family `agent` working for `acting` are given.
pub(crate) fn prompt(node: &Node, acting: &Acting, agent: &str) -> String {
    get(node, acting).prompt_for(agent).to_string()
}
pub(crate) fn hash(prompt: &str) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(prompt.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}
pub(crate) fn text(prompt: &str) -> String {
    if prompt.is_empty() { String::new() } else { format!("{INTRO}\n{prompt}") }
}

fn servers(
    node: &Node,
    id: &ResidentId,
    acting: &Acting,
    off: &BTreeSet<String>,
    codex: bool,
) -> serde_json::Map<String, Value> {
    servers_of(node, id, acting, &get(node, acting), off, codex)
}

/// The MCP servers `profile` gives a session of `id`, the profile read
/// once by whoever asks for many sessions of its account.
fn servers_of(
    node: &Node,
    id: &ResidentId,
    acting: &Acting,
    profile: &Profile,
    off: &BTreeSet<String>,
    codex: bool,
) -> serde_json::Map<String, Value> {
    let mut servers = serde_json::Map::new();
    for (name, entry) in profile.servers.clone() {
        if off.contains(&name) {
            continue;
        }
        let value = match entry {
            Entry::Remote(remote) if codex && !remote.sse => {
                json!({"url":remote.url,"http_headers":remote.headers,"required":false})
            }
            Entry::Remote(remote) if !codex => {
                json!({"type":if remote.sse {"sse"}else{"http"},"url":remote.url,"headers":remote.headers})
            }
            Entry::Command { machine } => match relay(node, id, acting, &name, &machine) {
                Some(value) => value,
                None => continue,
            },
            _ => continue,
        };
        servers.insert(name, value);
    }
    servers
}

/// The World's relay to the command server `name` on `machine`, as a session
/// of `id` starts it; none where the account may not reach that machine or
/// it is not online.
fn relay(node: &Node, id: &ResidentId, acting: &Acting, name: &str, machine: &MachineName) -> Option<Value> {
    let Acting::Accounts { accounts } = acting else { return None };
    let [account] = accounts.as_slice() else { return None };
    let link = node.link_of(&account.hub)?;
    let view = link.view();
    if view.admits(&view.me, &account.account, machine, fastctx_types::access::Purpose::Hands).is_err()
        || (!view.is_me(machine) && !view.member(machine).is_some_and(|m| m.online))
    {
        return None;
    }
    let resident = fastctx_types::Address { machine: node.machine(), resident: id.clone() }.tag();
    Some(
        json!({"command":node.fastctx,"args":["mcp-relay",name],"env":{"FASTCTX_HOME":node.root,"FASTCTX_RESIDENT":resident}}),
    )
}

/// Writes the account's MCP servers a session of `id` working for `acting`
/// relays through the World's own server
/// (`fastctx_types::profile::RELAYED_SERVERS`): those of its account but
/// `off`, a command server through the World's relay and an addressed one
/// through a bridge on this machine, each a stdio server `fastctx serve`
/// starts. Written each time the host starts, as the other hosts read their
/// servers as their sessions start; before its record when it opens.
pub(crate) fn relayed(node: &Node, id: &ResidentId, acting: &Acting, off: &BTreeSet<String>) -> Result<(), Failure> {
    let directory = node.world.conversation(id);
    let profile = get(node, acting);
    let failed = |error: std::io::Error| Failure::new(format!("writing the conversation's MCP servers: {error}"));
    let bridges = directory.path().join(fastctx_types::profile::RELAYED_BRIDGES);
    let mut servers = serde_json::Map::new();
    let mut told = BTreeSet::new();
    for (name, entry) in &profile.servers {
        if off.contains(name) {
            continue;
        }
        let value = match entry {
            Entry::Command { machine } => match relay(node, id, acting, name, machine) {
                Some(value) => value,
                None => continue,
            },
            Entry::Remote(remote) => {
                use fastctx_types::mcp_bridge::{BridgeMcp, Transport};
                // Named by a digest: two names that differ in case alone are
                // one file on a disk that does not tell case apart.
                let file = format!("{}.json", &hash(name)[..16]);
                let spec = bridges.join(&file);
                let bridge = BridgeMcp {
                    url: remote.url.clone(),
                    transport: if remote.sse { Transport::Sse } else { Transport::Http },
                    headers: remote.headers.clone(),
                    headers_helper: None,
                    oauth: None,
                };
                let spec_of = fastctx_net::mcp_remote::bridge::Spec { name: name.clone(), bridge, tokens: None };
                fastctx_platform::ensure_private_dir(&bridges).map_err(failed)?;
                write_session_file(&spec, &serde_json::to_vec(&spec_of).expect("a bridge serializes"))
                    .map_err(failed)?;
                told.insert(file);
                json!({"command": node.fastctx, "args": ["mcp-bridge", "--spec", spec]})
            }
            Entry::Unknown => continue,
        };
        servers.insert(name.clone(), value);
    }
    // What a server no longer relayed was told, its headers among it, goes.
    if let Ok(entries) = fastctx_platform::disk::read_dir(&bridges) {
        for entry in entries.flatten() {
            if !told.contains(entry.file_name().to_string_lossy().as_ref()) {
                let _ = fastctx_platform::disk::remove_file(entry.path());
            }
        }
    }
    let list = serde_json::to_vec_pretty(&json!({ "mcpServers": servers })).expect("servers serialize");
    write_session_file(&directory.path().join(fastctx_types::profile::RELAYED_SERVERS), &list).map_err(failed)
}

pub(crate) fn codex(
    node: &Node,
    id: &ResidentId,
    acting: &Acting,
    config: &mut Value,
) -> Result<BTreeSet<String>, Failure> {
    let profile = get(node, acting);
    // Only what an account may set, whatever its hub sent.
    for (key, value) in profile.codex {
        if fastctx_types::profile::CODEX_SETTINGS.contains(&key.as_str()) {
            config[&key] = value;
        }
    }
    let options = crate::session_options::read(node, id)?;
    let added = servers(node, id, acting, &options.mcp_off, true);
    let names = added.keys().cloned().collect();
    for (name, server) in added {
        config["mcp_servers"][name] = server;
    }
    Ok(names)
}

pub(crate) async fn load_claude(
    node: &Arc<Node>,
    id: &ResidentId,
    creating: bool,
) -> Result<std::path::PathBuf, Failure> {
    let (node, id) = (node.clone(), id.clone());
    fastctx_platform::task::spawn_blocking(move || claude(&node, &id, creating))
        .await
        .map_err(|error| Failure::new(error.to_string()))?
}

pub(crate) fn claude(node: &Node, id: &ResidentId, creating: bool) -> Result<std::path::PathBuf, Failure> {
    let (about, _) = node.residents.about(id).ok_or_else(|| Failure::new("unknown conversation"))?;
    let directory = node.world.conversation(id);
    let mcp = directory.path().join("claude-mcp.json");
    let profile = get(node, &about.acting);
    let options = crate::session_options::read(node, id)?;
    let mut settings: Value = serde_json::from_str(&crate::claude::settings_json(id)).expect("session settings");
    for (key, value) in profile.claude {
        if key == "env" {
            // The account's variables join the session's own, which the
            // plugin reads and which are never written over; only those an
            // account may set.
            let Value::Object(theirs) = value else { continue };
            let own = settings["env"].as_object_mut().expect("session settings carry an env");
            for (name, value) in theirs {
                if fastctx_types::profile::CLAUDE_ENV.contains(&name.as_str()) {
                    own.entry(name).or_insert(value);
                }
            }
            continue;
        }
        if fastctx_types::profile::CLAUDE_SETTINGS.contains(&key.as_str()) {
            settings[&key] = value;
        }
    }
    if !crate::assists::own_accounts(node, &about.acting) {
        settings["env"]["CLAUDE_CODE_DISABLE_AUTO_MEMORY"] = "1".into();
        settings["autoMemoryEnabled"] = false.into();
    }
    let assisting = crate::assists::host::starting(node, id, &about.acting)?;
    if assisting {
        let env = crate::claude::environment()?;
        let user_home = fastctx_platform::user_home().map_err(|error| Failure::new(error.to_string()))?;
        let default = crate::homes::claude_default(&env, &user_home);
        fastctx_hosts::claude::assisted::configure(&mut settings, about.home.as_deref().unwrap_or(&default), &env)
            .map_err(Failure::new)?;
    }
    write_session_file(&directory.claude_settings(), &serde_json::to_vec_pretty(&settings).unwrap())
        .map_err(|e| Failure::new(e.to_string()))?;
    if creating || fastctx_platform::disk::is_file(&mcp) {
        let mut servers = servers(node, id, &about.acting, &options.mcp_off, false);
        if assisting {
            // Strict mode excludes login and plugin servers; include the
            // World's server alongside this account's servers explicitly.
            servers.insert("fastctx".into(), json!({
                "command": node.fastctx,
                "args": ["serve"],
                "env": {
                    "FASTCTX_HOME": node.root,
                    "FASTCTX_RESIDENT": fastctx_types::Address { machine: node.machine(), resident: id.clone() }.tag(),
                    "FASTCTX_AGENT_HOME": about.home.as_deref().map(|home| home.to_string_lossy()).unwrap_or_default(),
                },
            }));
        }
        let value = json!({"mcpServers": servers});
        write_session_file(&mcp, &serde_json::to_vec_pretty(&value).unwrap())
            .map_err(|e| Failure::new(e.to_string()))?;
    }
    // A session Claude Code never paired has no directory to bring up to date.
    if let Some(session) = &about.session {
        let directory = fastctx_hosts::claude::exchange::sessions(node.world.path()).join(session);
        if fastctx_platform::disk::is_dir(&directory) {
            hand_to_session(node, id, &directory).map_err(|e| Failure::new(e.to_string()))?;
        }
    }
    Ok(mcp)
}

/// Writes the account's prompt into the session's directory, reserved
/// already: once its records are gathered into the conversation, that path
/// is the room's alias, which is made private as the room is.
pub(crate) fn hand_to_session(node: &Node, id: &ResidentId, session: &std::path::Path) -> std::io::Result<()> {
    crate::context::refresh_local_now(node, id)?;
    crate::context::hand_to_session(node, id, session)
}

/// How long after a refresh that found conversations busy, or could not
/// collect the MCP commands given up, those are tried again.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(15);
/// How long after the views or the ways changed every session is brought in
/// line again, gathering the changes that come with them.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

/// Brings the sessions' configuration of `only`'s conversations, or of every
/// conversation, in line with the accounts' profiles. Returns those busy at
/// the time, to be tried again.
async fn refresh(
    node: &Arc<Node>,
    only: Option<&BTreeSet<ResidentId>>,
    seen: &mut std::collections::BTreeMap<ResidentId, u64>,
) -> Result<BTreeSet<ResidentId>, Failure> {
    let generation = (*node.views.borrow(), *node.ways.borrow(), *node.memory_changes.borrow());
    let all = only.is_none();
    let (reading, only) = (node.clone(), only.cloned());
    let residents: Vec<_> = fastctx_platform::task::spawn_blocking(move || {
        let residents: Vec<_> = match only {
            None => reading.residents.everyone().collect(),
            Some(ids) => ids.iter().filter_map(|id| reading.residents.on_record(id)).collect(),
        };
        let mut inputs = crate::context::dependencies::Scan::default();
        // The views change whenever any machine of the network comes or
        // goes, and this runs for every conversation each time. A profile
        // is read once for all the conversations of its account, and a
        // conversation whose session the World does not configure, removed
        // or not started by it, is told apart before anything is computed
        // for it: its signature is never looked at.
        let mut profiles: Vec<(Acting, Profile)> = Vec::new();
        residents
            .into_iter()
            .map(|resident| {
                if resident.removed.is_some() || !resident.about.world_started {
                    return (resident, 0);
                }
                let known = match profiles.iter().position(|(acting, _)| *acting == resident.about.acting) {
                    Some(known) => known,
                    None => {
                        profiles.push((resident.about.acting.clone(), get(&reading, &resident.about.acting)));
                        profiles.len() - 1
                    }
                };
                let profile = &profiles[known].1;
                let context = inputs.inputs(&reading, &resident.about, resident.town.as_ref());
                let signature = crate::context::dependencies::hash(&(
                    context,
                    &resident.about,
                    &resident.town,
                    profile,
                    servers_of(&reading, &resident.id, &resident.about.acting, profile, &resident.about.mcp_off, false),
                    crate::assists::own_accounts(&reading, &resident.about.acting),
                ));
                (resident, signature)
            })
            .collect()
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))?;
    if all {
        let live: BTreeSet<_> = residents
            .iter()
            .filter(|(resident, _)| resident.removed.is_none())
            .map(|(resident, _)| &resident.id)
            .collect();
        seen.retain(|id, _| live.contains(id));
    }
    let mut busy = BTreeSet::new();
    for (resident, signature) in residents {
        if resident.removed.is_some() || !resident.about.world_started {
            continue;
        }
        if seen.get(&resident.id) == Some(&signature) {
            continue;
        }
        // An account this machine may not act for, as its hub's view has it
        // now, is not asked of the hub again on every change of the views:
        // it is refused again each time (codex-f3c66db9), and the view
        // changes once it may, which brings this here again.
        if refused(node, &resident.about.acting) {
            continue;
        }
        let codex = resident.about.host.agent.as_str() == "codex";
        let held = node.earlier.profile_held();
        // What a Codex thread is given is waited for from its hubs with
        // nothing of the conversation held: holding its gate, its tool
        // answers would wait for the hub too (`profile_held: true` waits
        // under the gate, as before).
        if codex && !held {
            let _ = ready(node, &resident.about.acting).await;
        }
        let Ok(gate) = node.residents.management(&resident.id) else {
            continue;
        };
        let Ok(_held) = tokio::time::timeout(std::time::Duration::from_millis(1), gate.read()).await else {
            busy.insert(resident.id.clone());
            continue;
        };
        if node.residents.active(&resident.id).is_err() {
            continue;
        }
        // As before, brought up to date sharing the gate. What it may still
        // wait for outside under it, by design until the context is read
        // apart from it, is the plan its context shows, read from the hub.
        let _through = fastctx_platform::doing::held_through("profile");
        let result = if resident.about.host.agent.as_str() == "claude" {
            load_claude(node, &resident.id, false).await.map(|_| ())
        } else if resident.about.host.agent.as_str() == crate::antigravity::HOST {
            // Its servers are read as its process starts; what is written
            // now leaves nothing of a server taken out, its headers among it.
            let (writing, id, acting, off) =
                (node.clone(), resident.id.clone(), resident.about.acting.clone(), resident.about.mcp_off.clone());
            fastctx_platform::task::spawn_blocking(move || relayed(&writing, &id, &acting, &off))
                .await
                .map_err(|error| Failure::new(error.to_string()))
                .and_then(|written| written)
        } else if codex && !held {
            crate::codex::refresh_spec_settled(node, &resident.id).await
        } else if codex {
            crate::codex::refresh_spec(node, &resident.id).await
        } else {
            Ok(())
        };
        match result {
            Ok(()) if generation == (*node.views.borrow(), *node.ways.borrow(), *node.memory_changes.borrow()) => {
                seen.insert(resident.id.clone(), signature);
            }
            Ok(()) => {
                seen.remove(&resident.id);
                busy.insert(resident.id.clone());
            }
            Err(error) => node.log.line(format_args!("updating {}'s user configuration: {error}", resident.id)),
        }
    }
    Ok(busy)
}

/// Collects the MCP commands each hub's profiles gave up; whether all of
/// them were.
fn sweep(node: &Node) -> bool {
    let mut swept = true;
    for link in node.links() {
        let result = if matches!(link.status(), fastctx_net::link::Status::Stopped { .. }) {
            crate::mcp::store::leave(node, &link.membership().id)
        } else {
            crate::mcp::store::sweep(node, &link.membership().id)
        };
        if let Err(error) = result {
            node.log.line(format_args!("collecting MCP commands: {error}"));
            swept = false;
        }
    }
    swept
}

/// Follows the accounts' profiles as the views and ways change: every
/// conversation when they do, and only those found busy, or the commands
/// left uncollected, a while later.
pub(crate) fn start(node: &Arc<Node>) {
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut views = node.views.subscribe();
            let mut ways = node.ways.subscribe();
            let mut seen = std::collections::BTreeMap::new();
            let (mut busy, mut swept, mut all) = (BTreeSet::new(), true, true);
            loop {
                let failed = match refresh(&node, (!all).then_some(&busy), &mut seen).await {
                    Ok(updated) => {
                        busy = updated;
                        false
                    }
                    Err(error) => {
                        node.log.line(format_args!("refreshing session configurations: {error}"));
                        true
                    }
                };
                if all || !swept {
                    let collecting = node.clone();
                    swept = match fastctx_platform::task::spawn_blocking(move || sweep(&collecting)).await {
                        Ok(swept) => swept,
                        Err(error) => {
                            node.log.line(format_args!("collecting session configurations: {error}"));
                            false
                        }
                    };
                }
                let changed = tokio::select! {
                    _ = views.changed() => true,
                    _ = ways.changed() => true,
                    () = tokio::time::sleep(AGAIN), if failed || !busy.is_empty() || !swept => false,
                };
                if changed {
                    tokio::time::sleep(SETTLE).await;
                    views.mark_unchanged();
                    ways.mark_unchanged();
                }
                all = changed || failed;
            }
        }
    });
}
