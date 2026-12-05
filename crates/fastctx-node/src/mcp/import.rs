//! Read other clients' account-level MCP definitions without starting them:
//! Claude Desktop, Claude Code and the plugins its logins turned on,
//! Cursor, and Codex.

use crate::Node;
use fastctx_types::mcp::{Found, FoundServer, ImportCandidate, ImportKind, Source};
use fastctx_types::profile::{Server, parse_servers};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

fn files(node: &Node) -> Result<Vec<(Source, PathBuf)>, String> {
    let home = fastctx_platform::user_home().map_err(|e| e.to_string())?;
    let mut files = vec![(Source::Cursor, home.join(".cursor/mcp.json"))];
    let env = fastctx_platform::user_environment().map_err(|e| e.to_string())?;
    if cfg!(windows) {
        if let Some((_, appdata)) = env.iter().find(|(key, _)| key.eq_ignore_ascii_case("APPDATA")) {
            files.push((Source::ClaudeDesktop, PathBuf::from(appdata).join("Claude/claude_desktop_config.json")));
        }
    } else if cfg!(target_os = "macos") {
        files.push((Source::ClaudeDesktop, home.join("Library/Application Support/Claude/claude_desktop_config.json")));
    }
    files.push((
        Source::ClaudeCode { home: home.join(".claude").to_string_lossy().into_owned() },
        home.join(".claude.json"),
    ));
    for dir in crate::logins::claude_directories(node).map_err(|e| e.message)? {
        files.push((Source::ClaudeCode { home: dir.to_string_lossy().into_owned() }, dir.join(".claude.json")));
    }
    Ok(files)
}

pub(super) fn candidates(node: &Node) -> Result<Vec<(Found, Server)>, String> {
    let mut found = read_files(files(node)?)?;
    found.extend(codex(node));
    found.extend(plugins(node));
    Ok(found)
}

pub(super) fn selected(node: &Node, source: &Source, name: &str) -> Result<Server, String> {
    candidates(node)?
        .into_iter()
        .find(|(found, _)| found.source == *source && found.name == name)
        .map(|(_, server)| server)
        .ok_or_else(|| "the import candidate disappeared".into())
}

/// The servers each Codex login's `config.toml` has, as the JSON every other
/// tool writes them in: a header Codex takes from a variable is one taken
/// from it on that machine (`${…}`).
fn codex(node: &Node) -> Vec<(Found, Server)> {
    let mut homes: Vec<PathBuf> = "codex"
        .parse()
        .ok()
        .and_then(|agent| crate::logins::identities(node, &agent).ok())
        .map(|found| found.into_iter().map(|(dir, _)| dir).collect())
        .unwrap_or_default();
    if let Ok(home) = fastctx_platform::user_home() {
        homes.push(home.join(".codex"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for home in homes {
        if !seen.insert(home.clone()) {
            continue;
        }
        let Ok(text) = fastctx_platform::disk::read_to_string(home.join("config.toml")) else { continue };
        let Ok(config) = toml::from_str::<toml::Table>(&text) else { continue };
        let Some(servers) = config.get("mcp_servers").and_then(toml::Value::as_table) else { continue };
        let source = Source::Codex { home: home.to_string_lossy().into_owned() };
        for (name, entry) in servers {
            let Some(entry) = entry.as_table() else { continue };
            if name.eq_ignore_ascii_case(fastctx_types::profile::RESERVED) {
                continue;
            }
            let Some(written) = codex_entry(entry) else { continue };
            if let Some(one) = candidate(&source, name, &written) {
                found.push(one);
            }
        }
    }
    found
}

/// A Codex `[mcp_servers.<name>]` table as an `mcpServers` entry.
fn codex_entry(entry: &toml::Table) -> Option<Value> {
    let text = |key: &str| entry.get(key).and_then(toml::Value::as_str).map(str::to_string);
    let table = |key: &str| -> Map<String, Value> {
        entry
            .get(key)
            .and_then(toml::Value::as_table)
            .map(|table| table.iter().filter_map(|(k, v)| Some((k.clone(), Value::from(v.as_str()?)))).collect())
            .unwrap_or_default()
    };
    if let Some(command) = text("command") {
        let args: Vec<Value> = entry
            .get("args")
            .and_then(toml::Value::as_array)
            .map(|args| args.iter().filter_map(|arg| arg.as_str().map(Value::from)).collect())
            .unwrap_or_default();
        let mut written = json!({"command": command, "args": args, "env": table("env")});
        if let Some(cwd) = text("cwd") {
            written["cwd"] = cwd.into();
        }
        return Some(written);
    }
    let url = text("url")?;
    let mut headers = table("http_headers");
    for (header, variable) in table("env_http_headers") {
        if let Some(variable) = variable.as_str() {
            headers.insert(header, format!("${{{variable}}}").into());
        }
    }
    if let Some(variable) = text("bearer_token_env_var") {
        headers.insert("Authorization".into(), format!("Bearer ${{{variable}}}").into());
    }
    Some(json!({"url": url, "headers": headers}))
}

/// The servers of the plugins each Claude Code login turned on: its
/// `.mcp.json`, or those its manifest names, the plugin's root put in for
/// `${CLAUDE_PLUGIN_ROOT}` as Claude Code puts it in.
fn plugins(node: &Node) -> Vec<(Found, Server)> {
    let Ok(logins) = crate::logins::claude_directories(node) else { return Vec::new() };
    let mut found = Vec::new();
    for login in logins {
        for plugin in crate::logins::claude_plugins::enabled(&login) {
            let declared = match &plugin.manifest["mcpServers"] {
                Value::Object(servers) => Some(Value::Object(servers.clone())),
                Value::String(path) => crate::logins::claude_plugins::inside(&plugin.root, path)
                    .and_then(|path| crate::logins::claude_plugins::json(&path)),
                _ => crate::logins::claude_plugins::json(&plugin.root.join(".mcp.json")),
            };
            let Some(declared) = declared else { continue };
            let servers = declared.get("mcpServers").cloned().unwrap_or(declared);
            let Some(servers) = servers.as_object() else { continue };
            let source =
                Source::ClaudePlugin { home: login.to_string_lossy().into_owned(), plugin: plugin.name.clone() };
            for (name, entry) in servers {
                let written = rooted(entry, &plugin.root.to_string_lossy());
                if let Some(one) = candidate(&source, name, &written) {
                    found.push(one);
                }
            }
        }
    }
    found
}

/// `value` with each `${CLAUDE_PLUGIN_ROOT}` in its text made `root`.
fn rooted(value: &Value, root: &str) -> Value {
    match value {
        Value::String(text) => Value::String(text.replace("${CLAUDE_PLUGIN_ROOT}", root)),
        Value::Array(items) => Value::Array(items.iter().map(|item| rooted(item, root)).collect()),
        Value::Object(fields) => {
            Value::Object(fields.iter().map(|(key, field)| (key.clone(), rooted(field, root))).collect())
        }
        other => other.clone(),
    }
}

/// One candidate of `source`, as its `mcpServers` entry reads; none where it
/// does not.
fn candidate(source: &Source, name: &str, entry: &Value) -> Option<(Found, Server)> {
    let wrapped = json!({"candidate": entry});
    let (_, server) = parse_servers(&wrapped.to_string()).ok()?.pop()?;
    let shown = match &server {
        Server::Command(_) | Server::Bridge(_) => FoundServer::Command,
        Server::Remote(remote) => FoundServer::Remote(remote.clone()),
    };
    Some((Found { source: source.clone(), name: name.to_string(), server: shown }, server))
}

/// The metadata shown before a user chooses which definition to import.
pub(super) fn metadata(node: &Node) -> Result<Vec<ImportCandidate>, String> {
    Ok(candidates(node)?
        .into_iter()
        .map(|(found, server)| ImportCandidate {
            source: found.source,
            name: found.name,
            // A server reached through a bridge is kept on this machine, as a
            // command is.
            kind: match server {
                Server::Command(_) | Server::Bridge(_) => ImportKind::Command,
                Server::Remote(_) => ImportKind::Remote,
            },
        })
        .collect())
}

/// Earlier clients require URL contents in their candidate response, which
/// cannot represent a private candidate. Ask them to upgrade explicitly.
pub(super) fn legacy(node: &Node) -> Result<Vec<Found>, String> {
    let candidates = candidates(node)?;
    if candidates.iter().any(|(_, server)| matches!(server, Server::Remote(_) | Server::Bridge(_))) {
        return Err("upgrade the requesting Fastctx to list MCP import candidates without exposing credentials".into());
    }
    Ok(candidates.into_iter().map(|(found, _)| found).collect())
}

fn read_files(files: Vec<(Source, PathBuf)>) -> Result<Vec<(Found, Server)>, String> {
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (source, path) in files {
        if !seen.insert(path.clone()) {
            continue;
        }
        let text = match fastctx_platform::disk::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("reading {}: {e}", path.display())),
        };
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let Some(servers) = value.get("mcpServers") else {
            continue;
        };
        let servers = servers.as_object().ok_or("mcpServers is not an object")?;
        for (name, entry) in servers {
            if name.eq_ignore_ascii_case(fastctx_types::profile::RESERVED) {
                continue;
            }
            if let Some(one) = candidate(&source, name, entry) {
                result.push(one);
            }
        }
    }
    Ok(result)
}
