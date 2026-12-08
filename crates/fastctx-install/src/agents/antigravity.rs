//! Antigravity App 2.28.2 and CLI 1.4.12 share MCP and permission grants.
//! The IDE has not been verified against the shared permission file.
//! See https://antigravity.google/docs/permissions and the captured App fixture.
//!
//! Its CLI is also a workbench host (`fastctx_hosts::acp::antigravity`): the
//! World starts its conversations with a custom agent of its own
//! (`WORKBENCH_AGENT`) whose allowlist leaves out Antigravity's terminal and
//! file tools, keeping its default prompt and web search
//! (https://antigravity.google/docs/subagents, custom agents).

use serde_json::{Value, json};

use super::spec::{Agent, Edit, Format, Guidance, Home, Mcp, Place, Program, Server, Slot, To};

/// The custom agent the World starts Antigravity's conversations with.
pub const WORKBENCH_AGENT: &str = "fastctx-world";

/// Where that agent is defined, relative to the login's home.
pub const WORKBENCH_AGENT_FILE: &str = "config/agents/fastctx-world.md";

/// The World's tools, each declared to the model directly (`eager`) rather
/// than reached through `call_mcp_tool`, whose schemas only Antigravity's
/// own file tools read (https://antigravity.google/docs/mcp).
pub const WORLD_TOOLS: [&str; 4] = ["run", "ask_colleague", "message_colleague", "message_user"];

/// The definition of `WORKBENCH_AGENT`: of Antigravity's own tools, web
/// search alone; Antigravity's default prompt kept.
pub const WORKBENCH_AGENT_BODY: &str = "---
name: fastctx-world
description: Fastctx's agent, which works through Fastctx's tools, with web search of Antigravity's own.
tools:
  - search_web
mainAgent: true
subagent: false
---
You work through Fastctx's tools: its run tool is your shell and file access on every machine of the user's.
";

pub(super) const AGENT: Agent = Agent {
    name: "antigravity",
    title: "Antigravity App / CLI",
    home: Home { env: &[], default: ".gemini" },
    marks: &[],
    programs: &[Program::Command("agy"), Program::Command("antigravity")],
    mcp: Mcp {
        to: To::One(Place { file: "config/mcp_config.json", format: Format::Json, at: &["mcpServers"] }),
        slot: Slot::Named,
        entry,
    },
    // One instructions file is read up to 24,000 bytes.
    guidance: Some(Guidance { file: "AGENTS.md", head: None, most: Some(24_000) }),
    // Its terminal is denied to every conversation of the login; the
    // workbench's are started with an agent whose allowlist leaves out its
    // terminal and file tools as well.
    shell: &[
        Edit::Add {
            to: To::One(Place {
                file: "config/config.json",
                format: Format::Json,
                at: &["userSettings", "globalPermissionGrants", "deny"],
            }),
            item: || json!("command(*)"),
        },
        Edit::Own { file: WORKBENCH_AGENT_FILE, body: WORKBENCH_AGENT_BODY },
    ],
    limits: &[],
    data: None,
    identity: |_| None,
};

/// How long Antigravity waits for the World's server to start and list its
/// tools, and for each call (`timeoutSeconds`, 3 minutes a call when unset):
/// as long as Codex waits for one, a minute above the longest wait a `run`
/// may ask for.
const TIMEOUT_SECONDS: u64 = fastctx_hosts::codex::TOOL_TIMEOUT.as_secs();

fn entry(server: &Server<'_>) -> Value {
    let env: serde_json::Map<String, Value> =
        server.env.iter().map(|(name, value)| (name.clone(), json!(value))).collect();
    let tools: serde_json::Map<String, Value> =
        WORLD_TOOLS.iter().map(|tool| ((*tool).to_string(), json!({ "eager": true }))).collect();
    json!({
        "command": server.command,
        "args": server.args,
        "env": env,
        "timeoutSeconds": TIMEOUT_SECONDS,
        "tools": tools,
    })
}
