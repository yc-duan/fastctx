//! Command definitions stay on their execution machine. A hub profile is
//! the sole roster; its acknowledged version orders writes and collection.
//! A server the machine bridges (`fastctx_types::mcp_bridge`) is kept
//! beside the commands, with its credentials in a private file of its own.

use crate::Node;
use fastctx_types::{
    AccountName,
    access::HubId,
    mcp_bridge::BridgeMcp,
    profile::{CommandMcp, Entry},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize)]
struct Kept {
    account_opened: jiff::Timestamp,
    version: u64,
    /// For a bridged server, what a release before bridges runs in its
    /// place: a command that fails, naming why.
    server: CommandMcp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bridge: Option<BridgeMcp>,
}

/// What a session's server is started as on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Run {
    Command(CommandMcp),
    Bridge(BridgeMcp),
}

fn path(node: &Node, hub: &HubId, account: &AccountName) -> PathBuf {
    node.world.path().join("mcp").join(hub.as_str()).join(format!("{account}.json"))
}

/// Where the credentials of a bridged server are kept.
pub(super) fn tokens(node: &Node, hub: &HubId, account: &AccountName, name: &str) -> PathBuf {
    node.world.path().join("mcp").join(hub.as_str()).join("oauth").join(account.as_str()).join(format!("{name}.json"))
}

/// Where a bridge is told what it bridges, as it starts.
pub(super) fn spec(node: &Node, hub: &HubId, account: &AccountName, name: &str) -> PathBuf {
    node.world.path().join("mcp").join(hub.as_str()).join("run").join(account.as_str()).join(format!("{name}.json"))
}

fn read(path: &std::path::Path) -> Result<BTreeMap<String, Kept>, String> {
    match fastctx_platform::disk::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("reading {}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("reading {}: {e}", path.display())),
    }
}

fn write(path: &std::path::Path, entries: &BTreeMap<String, Kept>) -> Result<(), String> {
    fastctx_platform::ensure_private_dir(path.parent().expect("MCP directory")).map_err(|e| e.to_string())?;
    fastctx_platform::publish(
        path,
        &serde_json::to_vec(entries).expect("commands serialize"),
        fastctx_platform::Permissions::Private,
    )
    .map_err(|e| format!("writing {}: {e}", path.display()))
}

pub(super) fn get(node: &Node, hub: &HubId, account: &AccountName, name: &str) -> Result<Run, String> {
    fastctx_types::profile::name_of(name)?;
    let _one = node.mcp_keeping.lock();
    let link = node.link_of(hub).ok_or("the account's hub is no longer joined")?;
    let view = link.view();
    let listed = view
        .account(account)
        .and_then(|account| account.profile.as_ref())
        .and_then(|profile| profile.servers.get(name));
    if !matches!(listed, Some(Entry::Command { machine }) if view.is_me(machine)) {
        return Err(format!("{name} is not registered on this machine"));
    }
    let opened = view.account(account).ok_or("the account was removed")?.opened;
    read(&path(node, hub, account))?
        .remove(name)
        .filter(|kept| kept.account_opened == opened)
        .map(|kept| match kept.bridge {
            Some(bridge) => Run::Bridge(bridge),
            None => Run::Command(kept.server),
        })
        .ok_or_else(|| {
            format!("{name} is registered, but its command has not been stored on this machine; add it again")
        })
}

/// Keeps a server this machine bridges, at the profile `version` that lists
/// it here. Credentials kept for it go where its address or its client
/// changed: they were granted for another.
pub(super) async fn keep_bridge(
    node: &Node,
    hub: &HubId,
    account: &AccountName,
    name: String,
    version: u64,
    bridge: BridgeMcp,
) -> Result<(), String> {
    fastctx_types::profile::name_of(&name)?;
    bridge.validate()?;
    let link = node.link_of(hub).ok_or("the account's hub is no longer joined")?;
    link.refresh_unless_current().await?;
    let _one = node.mcp_keeping.lock();
    let view = link.view();
    let profile =
        view.account(account).and_then(|account| account.profile.as_ref()).ok_or("the account has no profile")?;
    if profile.version != version
        || !matches!(profile.servers.get(&name), Some(Entry::Command { machine }) if view.is_me(machine))
    {
        return Err("the profile changed before the server arrived; read it and add the server again".into());
    }
    let path = path(node, hub, account);
    let mut entries = read(&path)?;
    if entries.get(&name).is_some_and(|kept| kept.version > version) {
        return Err("a newer definition is already stored".into());
    }
    let granted_for =
        |bridge: &BridgeMcp| (bridge.url.clone(), bridge.oauth.as_ref().map(|oauth| oauth.client_id.clone()));
    let before = entries.get(&name).and_then(|kept| kept.bridge.as_ref()).map(granted_for);
    if before.is_some_and(|before| before != granted_for(&bridge)) || bridge.oauth.is_none() {
        delete_file(&tokens(node, hub, account, &name))?;
    }
    let placeholder = CommandMcp {
        command: "fastctx".into(),
        args: vec!["mcp-bridge".into(), "--earlier".into()],
        env: BTreeMap::new(),
        cwd: None,
    };
    entries.insert(
        name,
        Kept {
            account_opened: view.account(account).expect("checked account").opened,
            version,
            server: placeholder,
            bridge: Some(bridge),
        },
    );
    write(&path, &entries)
}

pub(super) async fn keep(
    node: &Node,
    hub: &HubId,
    account: &AccountName,
    name: String,
    version: u64,
    server: CommandMcp,
) -> Result<(), String> {
    fastctx_types::profile::name_of(&name)?;
    super::process::validate(&server)?;
    let link = node.link_of(hub).ok_or("the account's hub is no longer joined")?;
    link.refresh_unless_current().await?;
    let _one = node.mcp_keeping.lock();
    let view = link.view();
    let profile =
        view.account(account).and_then(|account| account.profile.as_ref()).ok_or("the account has no profile")?;
    if profile.version != version
        || !matches!(profile.servers.get(&name), Some(Entry::Command { machine }) if view.is_me(machine))
    {
        return Err("the profile changed before the command arrived; read it and add the server again".into());
    }
    let path = path(node, hub, account);
    let mut entries = read(&path)?;
    if entries.get(&name).is_some_and(|kept| kept.version > version) {
        return Err("a newer command is already stored".into());
    }
    if entries.get(&name).is_some_and(|kept| kept.bridge.is_some()) {
        delete_file(&tokens(node, hub, account, &name))?;
    }
    entries.insert(
        name,
        Kept { account_opened: view.account(account).expect("checked account").opened, version, server, bridge: None },
    );
    write(&path, &entries)
}

pub(crate) fn sweep(node: &Node, hub: &HubId) -> Result<(), String> {
    let _one = node.mcp_keeping.lock();
    let Some(link) = node.link_of(hub) else { return Ok(()) };
    let view = link.view();
    if !view.profiles || view.me().is_none() {
        return Ok(());
    }
    let dir = node.world.path().join("mcp").join(hub.as_str());
    let paths = match fastctx_platform::disk::read_dir(&dir) {
        Ok(paths) => paths,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    for path in paths {
        let path = path.map_err(|e| e.to_string())?.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Some(account) = path.file_stem().and_then(|v| v.to_str()).and_then(|v| v.parse::<AccountName>().ok())
        else {
            continue;
        };
        let mut entries = read(&path)?;
        let before = entries.len();
        let found = view.account(&account);
        let mut deleted = Vec::new();
        entries.retain(|name, kept| {
            let retain = match found {
                None => false,
                Some(account) if account.opened != kept.account_opened => false,
                Some(account) => account.profile.as_ref().is_none_or(|profile| {
                    profile.version < kept.version
                        || matches!(profile.servers.get(name), Some(Entry::Command { machine }) if view.is_me(machine))
                }),
            };
            if !retain {
                deleted.push(name.clone());
            }
            retain
        });
        if entries.len() != before {
            // Remove logs and credentials first, so a failed removal remains
            // discoverable on the next sweep.
            for name in deleted {
                delete_file(&log(node, hub, &account, &name))?;
                delete_file(&tokens(node, hub, &account, &name))?;
                delete_file(&spec(node, hub, &account, &name))?;
            }
            if entries.is_empty() {
                delete_file(&path)?;
            } else {
                write(&path, &entries)?;
            }
        }
    }
    Ok(())
}

pub(super) fn log(node: &Node, hub: &HubId, account: &AccountName, name: &str) -> PathBuf {
    node.world.path().join("mcp").join(hub.as_str()).join("logs").join(account.as_str()).join(format!("{name}.log"))
}
fn delete_file(path: &std::path::Path) -> Result<(), String> {
    match fastctx_platform::disk::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn leave(node: &Node, hub: &HubId) -> Result<(), String> {
    let _one = node.mcp_keeping.lock();
    match fastctx_platform::disk::remove_dir_all(node.world.path().join("mcp").join(hub.as_str())) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub(super) fn keep_log(
    node: &Node,
    hub: &HubId,
    account: &AccountName,
    name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let _one = node.mcp_keeping.lock();
    if !read(&path(node, hub, account))?.contains_key(name) {
        return Ok(());
    }
    let path = log(node, hub, account, name);
    fastctx_platform::ensure_private_dir(path.parent().expect("MCP log directory")).map_err(|e| e.to_string())?;
    fastctx_platform::publish(&path, bytes, fastctx_platform::Permissions::Private).map_err(|e| e.to_string())
}

/// Of `names`, those kept here for the account, and of those the servers
/// bridged.
pub(super) fn status(
    node: &Node,
    hub: &HubId,
    account: &AccountName,
    names: &[String],
) -> Result<(std::collections::BTreeSet<String>, BTreeMap<String, BridgeMcp>), String> {
    let _one = node.mcp_keeping.lock();
    let kept = read(&path(node, hub, account))?;
    let opened = node.link_of(hub).and_then(|link| link.view().account(account).map(|a| a.opened));
    let mut held = std::collections::BTreeSet::new();
    let mut bridges = BTreeMap::new();
    for name in names {
        if let Some(entry) = kept.get(name).filter(|k| Some(k.account_opened) == opened) {
            held.insert(name.clone());
            if let Some(bridge) = &entry.bridge {
                bridges.insert(name.clone(), bridge.clone());
            }
        }
    }
    Ok((held, bridges))
}
