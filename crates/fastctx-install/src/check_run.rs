//! Check the local MCP endpoint over its normal stdio transport. The only
//! command is a fixed shell builtin that reports the executing machine.
//! This does not launch an AI host or validate a particular host's session.

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use fastctx_client::{Client, command_peer};
use fastctx_hosts::stdio_rpc::{Connection, Inbound};
use fastctx_types::{MachineName, ipc::Peer, layout::WorldDir};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Node,
    Start,
    Initialize,
    Tools,
    Run,
    Verified,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub stage: Stage,
    pub from: Option<MachineName>,
    pub target: Option<MachineName>,
    pub server: Option<String>,
    pub elapsed_ms: u64,
    pub problem: Option<String>,
}

/// Resolve the MCP program from a running CLI or terminal UI. The desktop
/// application supplies its bundled program directly to [check].
pub async fn from_cli(target: Option<MachineName>) -> std::io::Result<Report> {
    let installed = crate::executable::installed_path(&fastctx_platform::fastctx_root()?);
    let program = if installed.is_file() { installed } else { std::env::current_exe()? };
    Ok(check(&program, target).await)
}

/// Use the same Fastctx program that this installation gives an MCP host.
/// Shell startup and the check are visible in the normal activity record.
pub async fn check(program: &Path, target: Option<MachineName>) -> Report {
    let began = Instant::now();
    let mut report = Report { stage: Stage::Node, from: None, target, server: None, elapsed_ms: 0, problem: None };
    report.problem = match tokio::time::timeout(Duration::from_secs(45), run(program, &mut report)).await {
        Ok(result) => result.err(),
        Err(_) => Some("the check did not finish within 45 seconds".into()),
    };
    report.elapsed_ms = began.elapsed().as_millis() as u64;
    report
}

async fn run(program: &Path, report: &mut Report) -> Result<(), String> {
    let peer = command_peer().map_err(|e| e.to_string())?;
    if !matches!(peer, Peer::Command { resident: None, session: None })
        || std::env::var_os("FASTCTX_CONVERSATION").is_some()
    {
        return Err("run this check from a terminal outside the agent or from the Fastctx Agents page".into());
    }
    let root = fastctx_platform::fastctx_root().map_err(|e| e.to_string())?;
    let world = WorldDir::under(&root);
    let client = Client::connect_or_start_with(&world, peer, Some(program)).await.map_err(|e| e.to_string())?;
    report.from = Some(client.machine.clone());
    let target = report.target.get_or_insert(client.machine).clone();
    report.stage = Stage::Start;
    let cwd = fastctx_platform::user_home().map_err(|e| e.to_string())?;
    let program = program.to_owned();
    let mut server = fastctx_platform::task::blocking(move || {
        let mut env: Vec<_> = std::env::vars_os().collect();
        // This explicit diagnostic starts a new run-capable MCP session,
        // independent of any older file-only Codex registration.
        env.push(("FASTCTX_AGENT_HOME".into(), std::ffi::OsString::new()));
        let (rpc, events) = Connection::spawn(
            &program,
            &["serve".into(), "--writes".into(), "off".into()],
            &cwd,
            &env,
            "Fastctx check",
            Arc::new(|_| {}),
        )
        .map_err(|e| format!("starting {}: {e}", program.display()))?;
        Ok::<_, String>(Server { rpc, events, exited: false })
    })
    .await?;
    let result = server.verify(&target, report).await;
    server.rpc.close();
    let _ = tokio::time::timeout(Duration::from_secs(2), server.drain()).await;
    result?;
    report.stage = Stage::Verified;
    Ok(())
}

struct Server {
    rpc: Arc<Connection>,
    events: UnboundedReceiver<Inbound>,
    exited: bool,
}

impl Drop for Server {
    fn drop(&mut self) {
        if !self.exited {
            self.rpc.kill();
        }
    }
}

impl Server {
    async fn drain(&mut self) {
        while !self.exited {
            match self.events.recv().await {
                Some(Inbound::Exited { .. }) => self.exited = true,
                None => return,
                _ => {}
            }
        }
    }

    async fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let (id, written) = self.rpc.send_request(method, params).map_err(|e| e.to_string())?;
        if !written.wait().await {
            return Err(format!("could not write {method} to fastctx serve"));
        }
        while let Some(event) = self.events.recv().await {
            match event {
                Inbound::Response { id: received, answer, .. } if received == id => {
                    return answer.map_err(|e| e.to_string());
                }
                Inbound::Exited { why, .. } => {
                    self.exited = true;
                    return Err(format!("fastctx serve stopped before replying to {method}: {why}"));
                }
                Inbound::Request { id, method, .. } if method == "ping" => self.rpc.answer(&id, json!({}))?,
                Inbound::Request { id, .. } => self.rpc.refuse(&id, -32601, "method not supported")?,
                _ => {}
            }
        }
        Err(format!("fastctx serve closed before replying to {method}"))
    }

    async fn verify(&mut self, target: &MachineName, report: &mut Report) -> Result<(), String> {
        report.stage = Stage::Initialize;
        let welcome = self
            .ask(
                "initialize",
                json!({
                    "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": { "name":"fastctx-doctor", "version":env!("CARGO_PKG_VERSION") }
                }),
            )
            .await?;
        if welcome["serverInfo"]["name"] != "fastctx" {
            return Err("the MCP process did not identify itself as fastctx".into());
        }
        report.server = welcome["serverInfo"]["version"].as_str().map(str::to_owned);
        self.rpc.notify("notifications/initialized", json!({}))?;
        report.stage = Stage::Tools;
        let tools = self.ask("tools/list", json!({})).await?;
        if !tools["tools"].as_array().is_some_and(|list| list.iter().any(|tool| tool["name"] == "run")) {
            return Err("fastctx serve did not offer the run tool".into());
        }
        report.stage = Stage::Run;
        // MachineName contains only letters, digits and hyphens. The marker
        // comes from the shell's location, not from the name we requested.
        let command = format!("on {target} <<'CHECK'\nprintf 'fastctx-check %s\\n' \"$FASTCTX_MACHINE\"\nCHECK");
        let answer = self.ask("tools/call", json!({"name":"run","arguments":{"command":command,"wait":25}})).await?;
        let lines = || {
            answer["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|block| block["text"].as_str())
                .flat_map(str::lines)
        };
        let machine = lines()
            .find_map(|line| line.strip_prefix("fastctx-check ").and_then(|name| MachineName::try_from(name).ok()));
        if answer["isError"] != true && machine.as_ref() == Some(target) {
            return Ok(());
        }
        if let Some(actual) = machine
            && actual != *target
        {
            return Err(format!("asked for {target} but received a response from {actual}"));
        }
        let mut answer_lines = lines();
        let header = answer_lines.find(|line| line.starts_with("=== run ")).unwrap_or("no command receipt");
        let detail = if header == "=== run (not run) ===" { answer_lines.next().unwrap_or(header) } else { header };
        Err(format!("the command did not confirm {target}. {}", detail.chars().take(480).collect::<String>()))
    }
}
