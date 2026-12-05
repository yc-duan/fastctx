//! The Streamable HTTP transport (MCP 2025-03-26 on): each message the host
//! sends is a POST, answered with JSON, with a stream of events, or with
//! nothing for what needs no answer; the session the server gives on the
//! handshake goes with each request after it, and a GET opens the stream of
//! what the server says on its own. A stream that breaks before its answers
//! came is taken up again after its last event, where the server numbers
//! them. A server that forgot the session is given the host's handshake
//! again, once for all the requests that found it forgotten, and what still
//! comes of the forgotten session is left out. One that refuses the
//! credentials is asked once more with new ones.

use super::auth::{Auth, Refused};
use super::{AT_ONCE, Handshake, Host, answers, cancelled, key, requests, version_of};
use crate::mcp_remote::events::Events;
use crate::mcp_remote::http::{Client, Response};
use fastctx_platform::sync::Mutex;
use fastctx_types::mcp_message::{self, MAX_LINE};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::time::Instant;

/// How many times in a row taking a stream up again may fail to connect.
const RESUMES: u32 = 3;
/// How long a request's stream is taken up again with no message coming:
/// a server may close it and have it asked again until the answer is
/// ready, for as long as the request runs.
const QUIET_MOST: Duration = Duration::from_secs(3600);
/// What a server may ask a stream taken up again to wait, at least and at
/// most.
const RETRY_LEAST: u64 = 500;
const RETRY_MOST: u64 = 30_000;
/// How many requests may wait for a place before the host's messages wait.
const QUEUED_MOST: usize = 4 * AT_ONCE;

/// What an answer that ended without answering a request is told as.
const UNANSWERED: &str = "the MCP server ended its answer without answering this request";

/// The session the server gave, in the generation of the handshake that
/// began it: each handshake made again begins the next.
#[derive(Clone, Default)]
struct Session {
    generation: u64,
    id: Option<String>,
}

struct Link {
    url: String,
    client: Arc<Client>,
    auth: Arc<Auth>,
    host: Arc<Host>,
    session: Mutex<Session>,
    /// The generation, for what waits on a session to end.
    generations: watch::Sender<u64>,
    version: Mutex<Option<String>>,
    handshake: Mutex<Handshake>,
    renewing: tokio::sync::Mutex<()>,
    listening: AtomicBool,
    /// The requests sent and not answered, and of them those the host
    /// cancelled: a server need not answer one it was told is cancelled.
    waiting: Mutex<HashSet<String>>,
    cancelled: Mutex<HashSet<String>>,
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
        session: Mutex::new(Session::default()),
        generations: watch::channel(0).0,
        version: Mutex::new(None),
        handshake: Mutex::new(Handshake::default()),
        renewing: tokio::sync::Mutex::new(()),
        listening: AtomicBool::new(false),
        waiting: Mutex::new(HashSet::new()),
        cancelled: Mutex::new(HashSet::new()),
    });
    let slots = Arc::new(Semaphore::new(AT_ONCE));
    let mut posting = tokio::task::JoinSet::new();
    while let Some(message) = from_host.recv().await {
        if let Some(id) = cancelled(&message) {
            let id = key(&id);
            if link.waiting.lock().contains(&id) {
                link.cancelled.lock().insert(id);
            }
        }
        let handshake = matches!(message["method"].as_str(), Some("initialize" | "notifications/initialized"));
        let ids: Vec<String> = requests(&message).iter().map(key).collect();
        let link = link.clone();
        // The handshake goes in its order; everything after it at once, as
        // the host sends it, each answered as it comes. A request waits for
        // a place in its own task, so the host's next messages are read
        // meanwhile: a cancellation is never held up behind a full house.
        if handshake {
            link.post(message).await;
        } else if ids.is_empty() {
            posting.spawn(async move { link.post(message).await });
        } else {
            link.waiting.lock().extend(ids.iter().cloned());
            let slots = slots.clone();
            posting.spawn(async move {
                let Ok(_slot) = slots.acquire_owned().await else { return };
                // One the host cancelled while it waited is never sent.
                if ids.iter().all(|id| link.cancelled.lock().contains(id)) {
                    for id in &ids {
                        link.cancelled.lock().remove(id);
                        link.waiting.lock().remove(id);
                    }
                    return;
                }
                link.post(message).await;
            });
        }
        while posting.try_join_next().is_some() {}
        while posting.len() > QUEUED_MOST {
            posting.join_next().await;
        }
    }
    posting.abort_all();
    link.end().await;
    Ok(())
}

impl Link {
    async fn post(self: &Arc<Self>, message: Value) {
        let ids = requests(&message);
        let wanted: HashSet<String> = ids.iter().map(key).collect();
        self.waiting.lock().extend(wanted.iter().cloned());
        let initialize = message["method"] == "initialize";
        let initialized = message["method"] == "notifications/initialized";
        self.handshake.lock().note(&message);
        let mut answered = HashSet::new();
        let result = self.send(&message, initialize, &wanted, &mut answered).await;
        for id in ids {
            let kept = key(&id);
            self.waiting.lock().remove(&kept);
            let cancelled = self.cancelled.lock().remove(&kept);
            if answered.contains(&kept) || cancelled {
                continue;
            }
            self.host.fail(id, result.as_ref().err().map_or(UNANSWERED, String::as_str)).await;
        }
        if initialized && result.is_ok() {
            self.listen();
        }
    }

    /// Sends `message`, and passes on what answers it, noting the ids it
    /// answered in `answered`.
    async fn send(
        &self,
        message: &Value,
        initialize: bool,
        wanted: &HashSet<String>,
        answered: &mut HashSet<String>,
    ) -> Result<(), String> {
        let body = serde_json::to_vec(message).expect("JSON");
        let mut refused: Option<Refused> = None;
        let mut renewed = false;
        loop {
            let session = self.session.lock().clone();
            let prepared = self.auth.headers(refused.as_ref()).await?;
            let mut headers = prepared.headers.clone();
            headers.push(("Content-Type".into(), "application/json".into()));
            headers.push(("Accept".into(), "application/json, text/event-stream".into()));
            if let Some(id) = &session.id
                && !initialize
            {
                headers.push(("Mcp-Session-Id".into(), id.clone()));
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
                404 if session.id.is_some() && !initialize && !renewed => {
                    drop(response);
                    renewed = true;
                    self.renew(session.generation).await?;
                }
                status if (200..300).contains(&status) => {
                    // The host's own handshake begins a session of its own.
                    let generation = if initialize {
                        self.begin(response.header("mcp-session-id").map(str::to_string))
                    } else {
                        session.generation
                    };
                    return self.answered(response, initialize, generation, wanted, answered).await;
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

    /// Begins the next session, `id` as the server named it; its generation.
    fn begin(&self, id: Option<String>) -> u64 {
        let mut session = self.session.lock();
        session.generation += 1;
        session.id = id;
        self.generations.send_replace(session.generation);
        session.generation
    }

    /// Passes on to the host what a response holds, until every request in
    /// `wanted` is answered or the answer ends: a stream that breaks first
    /// is taken up again after its last event while the session lasts.
    async fn answered(
        &self,
        response: Response,
        initialize: bool,
        generation: u64,
        wanted: &HashSet<String>,
        answered: &mut HashSet<String>,
    ) -> Result<(), String> {
        if !response.is_events() {
            let bytes = response.bytes(MAX_LINE).await?;
            if bytes.iter().all(u8::is_ascii_whitespace) {
                return Ok(());
            }
            let message = mcp_message::parse_text(&bytes)?;
            return self.pass(&message, initialize, answered).await;
        }
        // Done once every request is answered, or cancelled by the host: a
        // server need not answer one it was told is cancelled.
        let settled = |answered: &HashSet<String>| {
            wanted.iter().all(|id| answered.contains(id) || self.cancelled.lock().contains(id))
        };
        let mut events = Events::new(response);
        let mut failures = 0;
        let mut heard = Instant::now();
        loop {
            let ended = loop {
                if !wanted.is_empty() && settled(answered) {
                    return Ok(());
                }
                match events.next().await {
                    Ok(Some(event)) => {
                        heard = Instant::now();
                        if event.kind == "message" {
                            let message = mcp_message::parse_text(event.data.as_bytes())?;
                            self.pass(&message, initialize, answered).await?;
                        }
                    }
                    Ok(None) => break None,
                    Err(why) => break Some(why),
                }
            };
            if settled(answered) {
                return Ok(());
            }
            let lost = ended.unwrap_or_else(|| UNANSWERED.to_string());
            // A stream found malformed would say the same again.
            if events.spoiled {
                return Err(lost);
            }
            let Some(last) = events.last_id().map(str::to_string) else { return Err(lost) };
            // Taken up again for as long as the server takes it up and the
            // session lasts; a server that cannot be reached a few times in
            // a row, or says nothing for an hour, has lost it.
            let next = loop {
                if settled(answered) {
                    return Ok(());
                }
                if failures >= RESUMES || heard.elapsed() > QUIET_MOST || self.session.lock().generation != generation {
                    return Err(lost);
                }
                let wait = events.retry.unwrap_or(1000).clamp(RETRY_LEAST, RETRY_MOST);
                tokio::time::sleep(Duration::from_millis(wait)).await;
                match self.resume(&last).await {
                    Ok(Some(next)) => {
                        failures = 0;
                        break next;
                    }
                    Ok(None) => return Err(lost),
                    Err(_) => failures += 1,
                }
            };
            events = Events::after(next, &events);
        }
    }

    /// The stream the server takes up again after its event `last`; none
    /// where it takes none up.
    async fn resume(&self, last: &str) -> Result<Option<Response>, String> {
        let mut refused: Option<Refused> = None;
        loop {
            let session = self.session.lock().clone();
            let prepared = self.auth.headers(refused.as_ref()).await?;
            let mut headers = prepared.headers.clone();
            headers.push(("Accept".into(), "text/event-stream".into()));
            headers.push(("Last-Event-ID".into(), last.to_string()));
            if let Some(id) = &session.id {
                headers.push(("Mcp-Session-Id".into(), id.clone()));
            }
            if let Some(version) = self.version.lock().clone() {
                headers.push(("MCP-Protocol-Version".into(), version));
            }
            let response = self.client.send("GET", &self.url, &headers, None).await?;
            match response.status {
                401 if refused.is_none() => refused = Some(prepared.refused()),
                status if (200..300).contains(&status) && response.is_events() => return Ok(Some(response)),
                _ => return Ok(None),
            }
        }
    }

    async fn pass(&self, message: &Value, initialize: bool, answered: &mut HashSet<String>) -> Result<(), String> {
        if initialize && let Some(version) = version_of(message) {
            *self.version.lock() = Some(version);
        }
        answered.extend(answers(message).iter().map(key));
        self.host.say(message).await
    }

    /// Makes the host's handshake again with a server that forgot the
    /// session of generation `lost`, unless another request did meanwhile.
    async fn renew(&self, lost: u64) -> Result<(), String> {
        let _one = self.renewing.lock().await;
        if self.session.lock().generation != lost {
            return Ok(());
        }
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
                if let Ok(message) = mcp_message::parse_text(event.data.as_bytes())
                    && message["id"] == id.as_str()
                {
                    found = Some(message);
                    break;
                }
            }
        } else if let Ok(message) = mcp_message::parse_text(&response.bytes(MAX_LINE).await?) {
            found = Some(message);
        }
        let found = found.ok_or("the MCP server did not answer the handshake made again")?;
        if let Some(error) = found.get("error") {
            return Err(format!("the MCP server refused the handshake made again: {error}"));
        }
        if let Some(version) = version_of(&found) {
            *self.version.lock() = Some(version);
        }
        if let Some(initialized) = initialized {
            let mut headers = prepared.headers;
            headers.push(("Content-Type".into(), "application/json".into()));
            headers.push(("Accept".into(), "application/json, text/event-stream".into()));
            if let Some(session) = &session {
                headers.push(("Mcp-Session-Id".into(), session.clone()));
            }
            if let Some(version) = self.version.lock().clone() {
                headers.push(("MCP-Protocol-Version".into(), version));
            }
            let body = serde_json::to_vec(&initialized).expect("JSON");
            let _ = self.client.send("POST", &self.url, &headers, Some(body)).await?.bytes(MAX_LINE).await;
        }
        // Requests after it go in the new session only once it is whole.
        self.begin(session);
        Ok(())
    }

    /// Opens, once, the stream of what the server says on its own, and opens
    /// it again whenever it ends; a server that keeps none says so. A stream
    /// of a session forgotten since is left as the next one begins.
    fn listen(self: &Arc<Self>) {
        if self.listening.swap(true, Ordering::SeqCst) {
            return;
        }
        let link = self.clone();
        fastctx_platform::task::spawn(async move {
            let mut delay = 1;
            let mut last_id: Option<String> = None;
            let mut refused: Option<Refused> = None;
            let mut generations = link.generations.subscribe();
            let mut generation = *generations.borrow_and_update();
            loop {
                let session = link.session.lock().clone();
                if session.generation != generation {
                    generation = session.generation;
                    last_id = None;
                }
                if let Ok(prepared) = link.auth.headers(refused.take().as_ref()).await {
                    let mut headers = prepared.headers.clone();
                    headers.push(("Accept".into(), "text/event-stream".into()));
                    if let Some(id) = &session.id {
                        headers.push(("Mcp-Session-Id".into(), id.clone()));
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
                            loop {
                                let event = tokio::select! {
                                    event = events.next() => event,
                                    _ = generations.wait_for(|now| *now != generation) => break,
                                };
                                let Ok(Some(event)) = event else { break };
                                if event.kind != "message" {
                                    continue;
                                }
                                if let Ok(message) = mcp_message::parse_text(event.data.as_bytes())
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
                // A new session opens its stream at once, whatever the wait.
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_secs(delay)) => delay = (delay * 2).min(30),
                    _ = generations.wait_for(|now| *now != generation) => delay = 1,
                }
            }
        });
    }

    /// Ends the session with the server, as the host is gone.
    async fn end(&self) {
        let Some(session) = self.session.lock().id.clone() else { return };
        let Ok(prepared) = self.auth.headers(None).await else { return };
        let mut headers = prepared.headers;
        headers.push(("Mcp-Session-Id".into(), session));
        let _ =
            tokio::time::timeout(Duration::from_secs(5), self.client.send("DELETE", &self.url, &headers, None)).await;
    }
}
