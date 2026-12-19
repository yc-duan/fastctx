//! Resolve login defaults once when opening a thread. Resumes and forks
//! inherit the original base instructions from Codex's thread history.

use super::{AppServer, ThreadSpec};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const CONVERSATION: &str = "You are Codex, a powerful, curious mind in Fastctx, acting in the real world with imagination, judgment, and drive.";

pub(super) fn default_base(config: &Value, text: &'static str) -> Option<&'static str> {
    let configured = |settings: &Value| {
        ["instructions", "model_instructions_file", "experimental_instructions_file"]
            .iter()
            .any(|key| settings[*key].as_str().is_some_and(|s| !s.trim().is_empty()))
    };
    let profile = config["profile"].as_str().map(|name| &config["profiles"][name]);
    (config.is_object() && !configured(config) && !profile.is_some_and(configured)).then_some(text)
}

pub(super) async fn opening(
    server: &AppServer,
    spec: &ThreadSpec,
    assisting: bool,
) -> Result<(ThreadSpec, Option<&'static str>), String> {
    let current = server.request("config/read", json!({"cwd":spec.cwd,"includeLayers":false})).await;
    let needs_mcp = !spec.user_mcp.is_empty() || assisting;
    // A host that cannot report its settings keeps its own instructions.
    // MCP isolation, when required, still depends on a successful read.
    let answer = match current {
        Ok(answer) => answer,
        Err(_) if !needs_mcp => return Ok((spec.clone(), None)),
        Err(error) => return Err(error),
    };
    let base = default_base(&answer["config"], CONVERSATION);
    let spec = if needs_mcp { merge(spec, assisting, &answer["config"])? } else { spec.clone() };
    Ok((spec, base))
}

pub(super) async fn effective(server: &AppServer, spec: &ThreadSpec, assisting: bool) -> Result<ThreadSpec, String> {
    if spec.user_mcp.is_empty() && !assisting {
        return Ok(spec.clone());
    }
    let answer = server.request("config/read", json!({"cwd":spec.cwd,"includeLayers":false})).await?;
    merge(spec, assisting, &answer["config"])
}

fn merge(spec: &ThreadSpec, assisting: bool, login: &Value) -> Result<ThreadSpec, String> {
    let mut occupied: BTreeSet<String> =
        login["mcp_servers"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();

    let inherited = occupied.clone();
    let mut effective = spec.clone();
    let servers = effective.config["mcp_servers"].as_object_mut().ok_or("the thread has no MCP table")?;
    occupied.extend(servers.keys().cloned());
    let mut renamed = Vec::new();
    for name in &spec.user_mcp {
        if !inherited.contains(name) {
            continue;
        }
        let Some(server) = servers.remove(name) else {
            continue;
        };
        let stem = format!("user_{}", &name[..name.len().min(24)]);
        let alias = (0u64..)
            .map(|n| if n == 0 { stem.clone() } else { format!("{stem}_{n}") })
            .find(|n| !occupied.contains(n))
            .expect("an unused name");
        occupied.insert(alias.clone());
        renamed.push(format!("{name} is available as {alias}"));
        servers.insert(alias, server);
    }
    if assisting {
        for name in &inherited {
            if name != super::SERVER_NAME {
                effective.config["mcp_servers"][name] = json!({"enabled":false});
            }
        }
        super::assisted::configure_thread(&mut effective.config);
    }
    if !renamed.is_empty() {
        effective
            .developer_instructions
            .push_str(&format!("\n\nYour account's MCP servers in this thread: {}.", renamed.join("; ")));
    }
    Ok(effective)
}
