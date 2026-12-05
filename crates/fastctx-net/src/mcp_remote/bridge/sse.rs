//! The older HTTP with server-sent events (MCP 2024-11-05): a GET opens the
//! stream the server answers on, its first event names where messages are
//! posted, and every answer and request of the server's comes on the
//! stream. A stream that ends loses the requests still unanswered, which the
//! host is told; the next one is a new session, given the host's handshake
//! again before anything else is posted.

use super::auth::{Auth, Refused};
use super::{Handshake, Host, LOST, Outstanding, cancelled, requests};
use crate::mcp_remote::events::Events;
use crate::mcp_remote::http::Client;
use fastctx_platform::sync::Mutex;
use fastctx_types::mcp_message;
use hyper::http::Uri;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// How long a message waits for the stream to be open before it fails.
const OPEN_WITHIN: Duration = Duration::from_secs(30);

struct Link {
    url: String,
    client: Arc<Client>,
    auth: Arc<Auth>,
    host: Arc<Host>,
    /// Where messages are posted, while a stream is open and its handshake
    /// made.
    endpoint: watch::Sender<Option<String>>,
    /// Where messages go once the handshake made again is answered.
    pending: Mutex<Option<String>>,
    handshake: Mutex<Handshake>,
    outstanding: Outstanding,
}

pub(super) async fn run(
    url: String,
    client: Arc<Client>,
    auth: Arc<Auth>,
    host: Arc<Host>,
    mut from_host: mpsc::Receiver<Value>,
) -> Result<(), String> {
    let link = Arc::new(Link {
        url,
        client,
        auth,
        host,
        endpoint: watch::channel(None).0,
        pending: Mutex::new(None),
        handshake: Mutex::new(Handshake::default()),
        outstanding: Outstanding::default(),
    });
    let streaming = fastctx_platform::task::spawn(link.clone().stream());
    while let Some(message) = from_host.recv().await {
        if let Some(id) = cancelled(&message) {
            link.outstanding.remove(&[id]);
        }
        link.post(message).await;
    }
    streaming.abort();
    Ok(())
}

impl Link {
    async fn post(&self, message: Value) {
        let ids = requests(&message);
        let mut open = self.endpoint.subscribe();
        let endpoint = match tokio::time::timeout(OPEN_WITHIN, open.wait_for(Option::is_some)).await {
            Ok(Ok(endpoint)) => endpoint.clone().expect("an endpoint"),
            _ => {
                for id in ids {
                    self.host.fail(id, "the MCP server's stream did not open within 30 s").await;
                }
                return;
            }
        };
        self.outstanding.add(&ids);
        self.handshake.lock().note(&message);
        if let Err(why) = self.send(&endpoint, &message).await {
            self.outstanding.remove(&ids);
            for id in ids {
                self.host.fail(id, &why).await;
            }
        }
    }

    async fn send(&self, endpoint: &str, message: &Value) -> Result<(), String> {
        let body = serde_json::to_vec(message).expect("JSON");
        let mut refused: Option<Refused> = None;
        loop {
            let prepared = self.auth.headers(refused.as_ref()).await?;
            let mut headers = prepared.headers.clone();
            headers.push(("Content-Type".into(), "application/json".into()));
            let response = self.client.send("POST", endpoint, &headers, Some(body.clone())).await?;
            match response.status {
                401 if refused.is_none() => refused = Some(prepared.refused()),
                status if (200..300).contains(&status) => {
                    let _ = response.bytes(64 * 1024).await;
                    return Ok(());
                }
                status => {
                    let said = response.said().await;
                    return Err(format!(
                        "the MCP server answered HTTP {status}{}",
                        if said.is_empty() { String::new() } else { format!(": {said}") }
                    ));
                }
            }
        }
    }

    /// Keeps a stream open for as long as the bridge runs.
    async fn stream(self: Arc<Self>) {
        let mut delay = 1;
        let mut refused: Option<Refused> = None;
        loop {
            match self.open(refused.take()).await {
                Ok(()) => delay = 1,
                Err(Opened::Refused(again)) => refused = Some(again),
                Err(Opened::Failed(why)) => eprintln!("fastctx mcp-bridge: {why}"),
            }
            self.endpoint.send_replace(None);
            self.outstanding.fail_all(&self.host, LOST).await;
            tokio::time::sleep(Duration::from_secs(delay)).await;
            delay = (delay * 2).min(30);
        }
    }

    /// One stream, until it ends.
    async fn open(&self, refused: Option<Refused>) -> Result<(), Opened> {
        let prepared = self.auth.headers(refused.as_ref()).await.map_err(Opened::Failed)?;
        let mut headers = prepared.headers.clone();
        headers.push(("Accept".into(), "text/event-stream".into()));
        let response = self.client.send("GET", &self.url, &headers, None).await.map_err(Opened::Failed)?;
        if response.status == 401 && refused.is_none() {
            return Err(Opened::Refused(prepared.refused()));
        }
        if !(200..300).contains(&response.status) || !response.is_events() {
            return Err(Opened::Failed(format!("the MCP server answered its stream with HTTP {}", response.status)));
        }
        let mut events = Events::new(response);
        let mut handshake: Option<String> = None;
        while let Some(event) = events.next().await.map_err(Opened::Failed)? {
            if event.kind == "endpoint" {
                let endpoint = self.resolve(event.data.trim()).map_err(Opened::Failed)?;
                // A new stream is a new session: the host's handshake first,
                // where a stream before took it.
                let again = self.handshake.lock().again();
                match again {
                    Some((initialize, id, _)) => {
                        self.send(&endpoint, &initialize).await.map_err(Opened::Failed)?;
                        handshake = Some(id);
                        self.endpoint.send_replace(None);
                        // Kept aside until the handshake is answered.
                        *self.pending.lock() = Some(endpoint);
                    }
                    None => {
                        self.endpoint.send_replace(Some(endpoint));
                    }
                }
                continue;
            }
            if event.kind != "message" {
                continue;
            }
            let Ok(message) = mcp_message::parse_text(event.data.as_bytes()) else { continue };
            if let Some(id) = &handshake
                && message["id"] == id.as_str()
            {
                handshake = None;
                let endpoint = self.pending.lock().take();
                if let Some(endpoint) = endpoint {
                    let initialized = self.handshake.lock().initialized.clone();
                    if let Some(initialized) = initialized {
                        self.send(&endpoint, &initialized).await.map_err(Opened::Failed)?;
                    }
                    self.endpoint.send_replace(Some(endpoint));
                }
                continue;
            }
            self.outstanding.answered(&message);
            if self.host.say(&message).await.is_err() {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Where messages are posted, as the stream named it: on the server's
    /// own origin.
    fn resolve(&self, said: &str) -> Result<String, String> {
        let base: Uri = self.url.parse().map_err(|e| format!("{}: {e}", self.url))?;
        let scheme = base.scheme_str().unwrap_or("https");
        let authority = base.authority().ok_or("the MCP address has no host")?.as_str();
        let endpoint = if said.starts_with("http://") || said.starts_with("https://") {
            said.to_string()
        } else if said.starts_with('/') {
            format!("{scheme}://{authority}{said}")
        } else {
            let path = base.path();
            let directory = &path[..path.rfind('/').map_or(0, |at| at + 1)];
            format!("{scheme}://{authority}{directory}{said}")
        };
        let target: Uri = endpoint.parse().map_err(|e| format!("the MCP server named {said}: {e}"))?;
        if target.scheme_str() != base.scheme_str() || target.authority() != base.authority() {
            return Err("the MCP server named a place to post on another origin".into());
        }
        Ok(endpoint)
    }
}

enum Opened {
    Refused(Refused),
    Failed(String),
}
