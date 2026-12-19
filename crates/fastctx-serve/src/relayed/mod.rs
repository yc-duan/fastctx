//! The account's MCP servers relayed in a session whose host takes MCP
//! servers only from the World's own: Antigravity, whose servers are its
//! login's and shared by all its conversations, and whose custom agents
//! cannot be given servers of their own per session. The node names the
//! conversation's servers as it starts the host
//! (`fastctx_types::profile::RELAYED_SERVERS`); each is started here as a
//! stdio server (the World's relay, or a bridge), its tools listed as this
//! server's own under `<server>__<tool>` (`names`), each call passed on as
//! it is and its answer given within what the host shows (`answer`).

mod answer;
mod names;
mod server;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use fastctx_hands::run::allowance::Allowance;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::answer::Answer;
use server::{Server, State};

/// How long the host's first listing waits for the servers still starting.
/// Antigravity opens its session about two seconds after it asks, with the
/// tools listed by then, the World's own among them; it declares those of
/// its first listing in full, and lists them again as soon as it is told
/// they changed, a tool listed only then reached through `call_mcp_tool`
/// (measured with agy 1.5.25, 2026-12-08). A server relayed from this
/// machine lists its tools well within this.
pub(crate) const FIRST_WITHIN: Duration = Duration::from_millis(1500);

/// `Relayed::listed` before the host's first listing.
const NEVER: u64 = u64::MAX;

pub(crate) struct Relayed {
    servers: Vec<Arc<Server>>,
    /// How many times the servers' tools changed, and how many of those the
    /// host's latest listing saw (`NEVER` before its first).
    changes: AtomicU64,
    listed: AtomicU64,
    /// Whether the answer of the host's latest listing went out: a change
    /// told before it would come ahead of the list it changes.
    answered: AtomicBool,
}

impl Relayed {
    /// Starts the servers `list` names, each telling the receiver returned
    /// as its tools change; none where it names none or cannot be read.
    pub(crate) fn start(list: &Path) -> Option<(Arc<Self>, mpsc::Receiver<()>)> {
        let bytes = match fastctx_platform::disk::read(list) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                eprintln!("fastctx serve: reading {}: {error}; no MCP server is relayed", list.display());
                return None;
            }
        };
        let listed: Value = match serde_json::from_slice(&bytes) {
            Ok(listed) => listed,
            Err(error) => {
                eprintln!("fastctx serve: {} is not JSON: {error}; no MCP server is relayed", list.display());
                return None;
            }
        };
        let specs = listed["mcpServers"].as_object().filter(|specs| !specs.is_empty())?;
        // Each signal invalidates the complete list. One queued signal
        // covers all changes until the next read.
        let (changed, changes) = mpsc::channel(1);
        let servers = specs.iter().map(|(name, spec)| Server::start(name, spec, changed.clone())).collect();
        let relayed = Self {
            servers,
            changes: AtomicU64::new(0),
            listed: AtomicU64::new(NEVER),
            answered: AtomicBool::new(false),
        };
        Some((Arc::new(relayed), changes))
    }

    /// Counts a change of the servers' tools; whether the host is to be told
    /// to list them again now: it listed them before and not since, and the
    /// answer of that listing went out (else `answered` tells it).
    pub(crate) fn changed(&self) -> bool {
        let now = self.changes.fetch_add(1, Ordering::SeqCst) + 1;
        let listed = self.listed.load(Ordering::SeqCst);
        listed != NEVER && listed < now && self.answered.load(Ordering::SeqCst)
    }

    /// Records that the answer of the host's latest listing went out;
    /// whether the host is to be told to list them again, the tools having
    /// changed since that listing.
    pub(crate) fn answered(&self) -> bool {
        self.answered.store(true, Ordering::SeqCst);
        self.changes.load(Ordering::SeqCst) > self.listed.load(Ordering::SeqCst)
    }

    /// The tools of the servers that have listed theirs, as listed to the
    /// host; the first time, after waiting at most `FIRST_WITHIN` for those
    /// still starting. A tool listed twice is listed once.
    pub(crate) async fn tools(&self) -> Vec<Value> {
        if self.listed.load(Ordering::SeqCst) == NEVER {
            let _ = tokio::time::timeout(FIRST_WITHIN, async {
                for server in &self.servers {
                    server.started().await;
                }
            })
            .await;
        }
        self.answered.store(false, Ordering::SeqCst);
        self.listed.store(self.changes.load(Ordering::SeqCst), Ordering::SeqCst);
        let mut named = std::collections::HashSet::new();
        let mut tools = Vec::new();
        for (server, mut tool) in self.listed_tools() {
            let name = names::name(&server.name, tool["name"].as_str().unwrap_or_default());
            if !named.insert(name.clone()) {
                continue;
            }
            tool["name"] = Value::String(name);
            // Its answers are passed on as text and images, which is what
            // Antigravity's CLI reads of a tool's answer.
            if let Some(tool) = tool.as_object_mut() {
                tool.remove("outputSchema");
            }
            if !tool["description"].is_string() {
                tool["description"] = Value::String(format!("A tool of the MCP server {}.", server.name));
            }
            tools.push(tool);
        }
        tools
    }

    /// Every tool the servers listed, with its server, in their order.
    fn listed_tools(&self) -> Vec<(Arc<Server>, Value)> {
        let mut tools = Vec::new();
        for server in &self.servers {
            let State::Listed(listed) = server.state() else { continue };
            tools.extend(listed.iter().map(|tool| (server.clone(), tool.clone())));
        }
        tools
    }

    /// The server and tool the listed name `name` stands for.
    pub(crate) fn find(&self, name: &str) -> Option<(Arc<Server>, String)> {
        if !name.contains("__") {
            return None;
        }
        self.servers.iter().find_map(|server| {
            let State::Listed(listed) = server.state() else { return None };
            listed
                .iter()
                .filter_map(|tool| tool["name"].as_str())
                .find(|tool| names::name(&server.name, tool) == name)
                .map(|tool| (server.clone(), tool.to_owned()))
        })
    }

    /// Calls the tool `tool` of `server` with `arguments`, answering within
    /// `allowance`; its images are made fit apart from the session's one
    /// thread.
    pub(crate) async fn call(server: &Server, tool: &str, arguments: Value, allowance: Allowance) -> Answer {
        let result = server.call(tool, arguments).await;
        let (name, tool_name) = (server.name.clone(), tool.to_owned());
        match tokio::task::spawn_blocking(move || answer::answer(&name, &tool_name, result, allowance)).await {
            Ok(answer) => answer,
            Err(error) => {
                Answer::error(format!("the answer of the MCP server {} could not be read: {error}", server.name))
            }
        }
    }
}
