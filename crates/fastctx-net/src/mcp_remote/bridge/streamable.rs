//! The Streamable HTTP transport (MCP 2025-03-26 on): each message the host
//! sends is a POST, answered with JSON, with a stream of events, or with
//! nothing for what needs no answer; the session the server gives on the
//! handshake goes with each request after it, and a GET opens the stream of
//! what the server says on its own. A server that forgot the session is
//! given the host's handshake again; one that refuses the credentials is
//! asked once more with new ones.

use super::auth::{Auth, Refused};
use super::{Handshake, Host, answers, key, requests, version_of};
use crate::mcp_remote::events::Events;
use crate::mcp_remote::http::{Client, Response};
use fastctx_platform::sync::Mutex;
use fastctx_types::mcp_message::{self, MAX_LINE};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;

struct Link {
    url: String,
    client: Arc<Client>,
    auth: Arc<Auth>,
    host: Arc<Host>,
    session: Mutex<Option<String>>,
    version: Mutex<Option<String>>,
    handshake: Mutex<Handshake>,
    renewing: tokio::sync::Mutex<()>,
    listening: AtomicBool,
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
        session: Mutex::new(None),
        version: Mutex::new(None),
        handshake: Mutex::new(Handshake::default()),
        renewing: tokio::sync::Mutex::new(()),
        listening: AtomicBool::new(false),
    });
    let mut posting = tokio::task::JoinSet::new();
    while let Some(message) = from_host.recv().await {
        let handshake = matches!(message["method"].as_str(), Some("initialize" | "notifications/initialized"));
        let link = link.clone();
        // The handshake goes in its order; everything after it at once, as
        // the host sends it, each answered as it comes.
        if handshake {
            link.post(message).await;
        } else {
            posting.spawn(async move { link.post(message).await });
        }
        while posting.try_join_next().is_some() {}
    }
    posting.abort_all();
    link.end().await;
    Ok(())
}

impl Link {
    async fn post(self: &Arc<Self>, message: Value) {
        let ids = requests(&message);
        let initialize = message["method"] == "initialize";
        let initialized = message["method"] == "notifications/initialized";
        self.handshake.lock().note(&message);
        let answered = match self.send(&message, initialize).await {
            Ok(answered) => answered,
            Err(why) => {
                for id in ids {
                    self.host.fail(id, &why).await;
                }
                return;
            }
        };
        for id in ids {
            if !answered.contains(&key(&id)) {
                self.host.fail(id, "the MCP server ended its answer without answering this request").await;
            }
        }
        if initialized {
            self.listen();
        }
    }

    /// Sends `message`, and passes on what answers it; the ids answered.
    async fn send(&self, message: &Value, initialize: bool) -> Result<HashSet<String>, String> {
        let body = serde_json::to_vec(message).expect("JSON");
        let mut refused: Option<Refused> = None;
        let mut renewed = false;
        loop {
            let session = self.session.lock().clone();
            let prepared = self.auth.headers(refused.as_ref()).await?;
            let mut headers = prepared.headers.clone();
            headers.push(("Content-Type".into(), "application/json".into()));
            headers.push(("Accept".into(), "application/json, text/event-stream".into()));
            if let Some(session) = &session
                && !initialize
            {
                headers.push(("Mcp-Session-Id".into(), session.clone()));
            }
            if let Some(version) = self.version.lock().clone() {
                headers.push(("MCP-Protocol-Version".into(), version));
            }
            let response = self.client.send("POST", &self.url, &headers, Some(body.clone())).await?;
            match response.status {
                401 if refused.is_none() => {
                    drop(response);
                    refused = Some(prepared.refused());
                }
                404 if session.is_some() && !initialize && !renewed => {
                    drop(response);
                    renewed = true;
                    self.renew(session).await?;
                }
                status if (200..300).contains(&status) => {
                    if initialize && let Some(session) = response.header("mcp-session-id") {
                        *self.session.lock() = Some(session.to_string());
                    }
                    return self.answered(response, initialize).await;
                }
                status => {
                    let said = response.said().await;
                    return Err(if said.is_empty() {
                        format!("the MCP server answered HTTP {status}")
                    } else {
                        format!("the MCP server answered HTTP {status}: {said}")
                    });
                }
            }
        }
    }

    /// Passes on to the host what a response holds; the ids it answered.
    async fn answered(&self, response: Response, initialize: bool) -> Result<HashSet<String>, String> {
        let mut answered = HashSet::new();
        if response.is_events() {
            let mut events = Events::new(response);
            while let Some(event) = events.next().await? {
                if event.kind != "message" {
                    continue;
                }
                let message = mcp_message::parse(event.data.as_bytes())?;
                self.pass(&message, initialize, &mut answered).await?;
            }
            return Ok(answered);
        }
        let bytes = response.bytes(MAX_LINE).await?;
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Ok(answered);
        }
        let message = mcp_message::parse(&bytes)?;
        self.pass(&message, initialize, &mut answered).await?;
        Ok(answered)
    }

    async fn pass(&self, message: &Value, initialize: bool, answered: &mut HashSet<String>) -> Result<(), String> {
        if initialize && let Some(version) = version_of(message) {
            *self.version.lock() = Some(version);
        }
        answered.extend(answers(message).iter().map(key));
        self.host.say(message).await
    }

    /// Makes the host's handshake again with a server that no longer knows
    /// the session `lost`, unless another request did meanwhile.
    async fn renew(&self, lost: Option<String>) -> Result<(), String> {
        let _one = self.renewing.lock().await;
        if *self.session.lock() != lost {
            return Ok(());
        }
        *self.session.lock() = None;
        let (initialize, id, initialized) =
            self.handshake.lock().again().ok_or("the MCP server lost the session before its handshake")?;
        let prepared = self.auth.headers(None).await?;
        let mut headers = prepared.headers.clone();
        headers.push(("Content-Type".into(), "application/json".into()));
        headers.push(("Accept".into(), "application/json, text/event-stream".into()));
        let body = serde_json::to_vec(&initialize).expect("JSON");
        let response = self.client.send("POST", &self.url, &headers, Some(body)).await?;
        if !(200..300).contains(&response.status) {
            return Err(format!("the MCP server refused the handshake made again (HTTP {})", response.status));
        }
        let session = response.header("mcp-session-id").map(str::to_string);
        // Its answer is the bridge's own, not the host's.
        let mut found = None;
        if response.is_events() {
            let mut events = Events::new(response);
            while let Some(event) = events.next().await? {
                if let Ok(message) = mcp_message::parse(event.data.as_bytes())
                    && message["id"] == id.as_str()
                {
                    found = Some(message);
                    break;
                }
            }
        } else if let Ok(message) = mcp_message::parse(&response.bytes(MAX_LINE).await?) {
            found = Some(message);
        }
        let found = found.ok_or("the MCP server did not answer the handshake made again")?;
        if let Some(error) = found.get("error") {
            return Err(format!("the MCP server refused the handshake made again: {error}"));
        }
        if let Some(version) = version_of(&found) {
            *self.version.lock() = Some(version);
        }
        *self.session.lock() = session.clone();
        if let Some(initialized) = initialized {
            let mut headers = prepared.headers;
            headers.push(("Content-Type".into(), "application/json".into()));
            headers.push(("Accept".into(), "application/json, text/event-stream".into()));
            if let Some(session) = session {
                headers.push(("Mcp-Session-Id".into(), session));
            }
            if let Some(version) = self.version.lock().clone() {
                headers.push(("MCP-Protocol-Version".into(), version));
            }
            let body = serde_json::to_vec(&initialized).expect("JSON");
            let _ = self.client.send("POST", &self.url, &headers, Some(body)).await?.bytes(MAX_LINE).await;
        }
        Ok(())
    }

    /// Opens, once, the stream of what the server says on its own, and opens
    /// it again whenever it ends; a server that keeps none says so.
    fn listen(self: &Arc<Self>) {
        if self.listening.swap(true, Ordering::SeqCst) {
            return;
        }
        let link = self.clone();
        fastctx_platform::task::spawn(async move {
            let mut delay = 1;
            let mut last_id: Option<String> = None;
            let mut refused: Option<Refused> = None;
            loop {
                if let Ok(prepared) = link.auth.headers(refused.take().as_ref()).await {
                    let mut headers = prepared.headers.clone();
                    headers.push(("Accept".into(), "text/event-stream".into()));
                    if let Some(session) = link.session.lock().clone() {
                        headers.push(("Mcp-Session-Id".into(), session));
                    }
                    if let Some(version) = link.version.lock().clone() {
                        headers.push(("MCP-Protocol-Version".into(), version));
                    }
                    if let Some(id) = &last_id {
                        headers.push(("Last-Event-ID".into(), id.clone()));
                    }
                    match link.client.send("GET", &link.url, &headers, None).await {
                        Ok(response) if response.status == 405 => return,
                        Ok(response) if response.status == 401 => refused = Some(prepared.refused()),
                        Ok(response) if (200..300).contains(&response.status) && response.is_events() => {
                            delay = 1;
                            let mut events = Events::new(response);
                            while let Ok(Some(event)) = events.next().await {
                                if event.kind != "message" {
                                    continue;
                                }
                                if let Ok(message) = mcp_message::parse(event.data.as_bytes())
                                    && link.host.say(&message).await.is_err()
                                {
                                    return;
                                }
                            }
                            if let Some(id) = events.last_id() {
                                last_id = Some(id.to_string());
                            }
                        }
                        _ => {}
                    }
                }
                tokio::time::sleep(Duration::from_secs(delay)).await;
                delay = (delay * 2).min(30);
            }
        });
    }

    /// Ends the session with the server, as the host is gone.
    async fn end(&self) {
        let Some(session) = self.session.lock().clone() else { return };
        let Ok(prepared) = self.auth.headers(None).await else { return };
        let mut headers = prepared.headers;
        headers.push(("Mcp-Session-Id".into(), session));
        let _ =
            tokio::time::timeout(Duration::from_secs(5), self.client.send("DELETE", &self.url, &headers, None)).await;
    }
}
