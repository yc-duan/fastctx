//! The bridge: a program on a machine of the user's that speaks stdio to a
//! session's host, through the World's relay, and the server's own
//! transport to the server (`fastctx_types::mcp_bridge`). Messages pass as
//! they are; what the bridge adds is the transport, the credentials, and a
//! handshake made again with a server that lost the session. A request a
//! server leaves unanswered because its connection went is answered to the
//! host as failed, never sent again.

mod auth;
mod sse;
mod streamable;
mod websocket;

use auth::Auth;
use fastctx_platform::sync::Mutex;
use fastctx_types::mcp_bridge::{BridgeMcp, Transport, expand};
use fastctx_types::mcp_message;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

/// What a bridge is started with: the server, by the name sessions list it
/// under, and where its credentials are kept where it is authorized with
/// OAuth.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Spec {
    pub name: String,
    pub bridge: BridgeMcp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<PathBuf>,
}

/// Runs the bridge until the host closes its input.
pub async fn run(spec: Spec) -> Result<(), String> {
    spec.bridge.validate()?;
    let url = expand(&spec.bridge.url, |name| std::env::var(name).ok())?;
    let client = super::http::Client::new();
    let auth = Arc::new(Auth::new(&spec, &url, client.clone())?);
    let (to_bridge, from_host) = mpsc::channel::<Value>(16);
    let (to_host, printed) = mpsc::channel::<Vec<u8>>(16);
    read_input(to_bridge);
    let written = write_output(printed);
    let host = Arc::new(Host { out: to_host });
    let ran = match spec.bridge.transport {
        Transport::Http => streamable::run(url, client, auth, host.clone(), from_host).await,
        Transport::Sse => sse::run(url, client, auth, host.clone(), from_host).await,
        Transport::WebSocket => websocket::run(url, auth, host.clone(), from_host).await,
    };
    // The requests the host left are dropped; a refresh one of them began
    // is kept before the bridge ends.
    if let Some(tokens) = &spec.tokens {
        super::tokens::settle(tokens).await;
    }
    drop(host);
    let _ = written.await;
    ran
}

/// Reads the host's messages, one a line, until its input closes.
fn read_input(to_bridge: mpsc::Sender<Value>) {
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        loop {
            let mut line = Vec::new();
            match (&mut stdin).take((mcp_message::MAX_LINE + 2) as u64).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            if line.is_empty() {
                continue;
            }
            match mcp_message::parse(&line) {
                Ok(message) => {
                    if to_bridge.blocking_send(message).is_err() {
                        break;
                    }
                }
                Err(why) => eprintln!("fastctx mcp-bridge: a message from the host was left out: {why}"),
            }
        }
    });
}

/// Writes what the server says to the host, one message a line.
fn write_output(mut printed: mpsc::Receiver<Vec<u8>>) -> tokio::task::JoinHandle<()> {
    fastctx_platform::task::spawn_blocking(move || {
        let mut stdout = std::io::stdout().lock();
        while let Some(line) = printed.blocking_recv() {
            if stdout.write_all(&line).and_then(|()| stdout.write_all(b"\n")).and_then(|()| stdout.flush()).is_err() {
                break;
            }
        }
    })
}

/// The longest line a host is given: Claude Code drops a server whose line
/// reaches 16 MiB.
const HOST_LINE: usize = 15 * 1024 * 1024;

/// How many of the host's requests are sent to a Streamable HTTP server at
/// once, each on a connection of its own; more wait for one to be answered.
pub(super) const AT_ONCE: usize = 64;

/// The host's side: what the server says goes to it.
pub(super) struct Host {
    out: mpsc::Sender<Vec<u8>>,
}

impl Host {
    /// Passes `message` on. One longer than the host takes on a line is not:
    /// the requests it answers are answered as failed, and anything else of
    /// it is left out.
    pub(super) async fn say(&self, message: &Value) -> Result<(), String> {
        let line = serde_json::to_vec(message).expect("JSON");
        if line.len() <= HOST_LINE {
            return self.put(line).await;
        }
        let size = line.len() >> 20;
        eprintln!("fastctx mcp-bridge: a message of {size} MiB from the server is longer than the host takes");
        for id in answers(message) {
            self.fail(id, &format!("the MCP server's answer, {size} MiB, is longer than the 15 MiB the host takes"))
                .await;
        }
        Ok(())
    }

    /// Answers the host's request `id` as failed, for `why`.
    pub(super) async fn fail(&self, id: Value, why: &str) {
        let failed = json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":why}});
        let _ = self.put(serde_json::to_vec(&failed).expect("JSON")).await;
    }

    async fn put(&self, line: Vec<u8>) -> Result<(), String> {
        self.out.send(line).await.map_err(|_| "the host stopped reading".to_string())
    }
}

/// The request a host's message cancels, where it is a cancellation.
pub(super) fn cancelled(message: &Value) -> Option<Value> {
    (message["method"] == "notifications/cancelled")
        .then(|| message["params"]["requestId"].clone())
        .filter(|id| !id.is_null())
}

/// The ids of the requests in a message or a batch.
pub(super) fn requests(message: &Value) -> Vec<Value> {
    let one = |message: &Value| message.get("method").is_some().then(|| message.get("id").cloned()).flatten();
    match message {
        Value::Array(items) => items.iter().filter_map(one).collect(),
        message => one(message).into_iter().collect(),
    }
}

/// The ids a message or batch answers.
pub(super) fn answers(message: &Value) -> Vec<Value> {
    let one = |message: &Value| message.get("method").is_none().then(|| message.get("id").cloned()).flatten();
    match message {
        Value::Array(items) => items.iter().filter_map(one).collect(),
        message => one(message).into_iter().collect(),
    }
}

/// An id as a key.
pub(super) fn key(id: &Value) -> String {
    id.to_string()
}

/// What the bridge remembers of the host's handshake, to make it again
/// with a server that lost the session or the connection: noted as it is
/// sent to a server, so a handshake no server has seen is not made again.
#[derive(Default)]
pub(super) struct Handshake {
    pub initialize: Option<Value>,
    pub initialized: Option<Value>,
    /// How many handshakes the bridge made again, for their ids.
    pub again: u64,
}

impl Handshake {
    /// Notes what of the handshake `message` is.
    pub(super) fn note(&mut self, message: &Value) {
        match message["method"].as_str() {
            Some("initialize") => self.initialize = Some(message.clone()),
            Some("notifications/initialized") => self.initialized = Some(message.clone()),
            _ => {}
        }
    }

    /// The host's handshake again, under an id of the bridge's own; none
    /// before the host made one.
    pub(super) fn again(&mut self) -> Option<(Value, String, Option<Value>)> {
        let mut initialize = self.initialize.clone()?;
        self.again += 1;
        let id = format!("fastctx-bridge-handshake-{}", self.again);
        initialize["id"] = id.clone().into();
        Some((initialize, id, self.initialized.clone()))
    }
}

/// The requests sent and not answered yet, by id: answered as failed when
/// the connection they went on ends.
#[derive(Default)]
pub(super) struct Outstanding {
    ids: Mutex<HashMap<String, Value>>,
}

impl Outstanding {
    pub(super) fn add(&self, ids: &[Value]) {
        let mut held = self.ids.lock();
        for id in ids {
            held.insert(key(id), id.clone());
        }
    }

    pub(super) fn answered(&self, message: &Value) {
        self.remove(&answers(message));
    }

    /// No longer waits for `ids`: answered, failed, or cancelled by the host,
    /// which a server need not answer.
    pub(super) fn remove(&self, ids: &[Value]) {
        let mut held = self.ids.lock();
        for id in ids {
            held.remove(&key(id));
        }
    }

    /// Answers every outstanding request as failed.
    pub(super) async fn fail_all(&self, host: &Host, why: &str) {
        let ids: Vec<Value> = self.ids.lock().drain().map(|(_, id)| id).collect();
        for id in ids {
            host.fail(id, why).await;
        }
    }
}

/// What a server's answer to the handshake says the protocol is.
pub(super) fn version_of(message: &Value) -> Option<String> {
    message["result"]["protocolVersion"].as_str().map(str::to_string)
}

/// The words a request lost to an ended connection is answered with.
pub(super) const LOST: &str =
    "the connection to the MCP server ended before this request was answered; whether it ran is unknown";
