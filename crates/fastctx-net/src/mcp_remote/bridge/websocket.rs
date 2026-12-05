//! MCP over a WebSocket, sub-protocol `mcp`: each message a text frame,
//! both ways. A connection that ends loses the requests still unanswered,
//! which the host is told; the next one is given the host's handshake again
//! before anything else.

use super::auth::{Auth, Refused};
use super::{Handshake, Host, LOST, Outstanding, requests};
use crate::mcp_remote::http::{Io, Origin, connect};
use fastctx_types::mcp_message;
use futures_util::{SinkExt as _, StreamExt as _};
use hyper::http::Uri;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};
use tokio_tungstenite::tungstenite::{self, Message};

/// How long the handshake made again may take.
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(30);

type Socket = WebSocketStream<Box<dyn Io>>;

pub(super) async fn run(
    url: String,
    auth: Arc<Auth>,
    host: Arc<Host>,
    mut from_host: mpsc::Receiver<Value>,
) -> Result<(), String> {
    let mut handshake = Handshake::default();
    let outstanding = Outstanding::default();
    let mut delay = 1;
    let mut refused: Option<Refused> = None;
    let mut opened_before = false;
    loop {
        let socket = match open(&url, &auth, refused.take().as_ref()).await {
            Ok(socket) => Some(socket),
            Err(Opened::Refused(again)) => {
                refused = Some(again);
                continue;
            }
            Err(Opened::Failed(why)) => {
                eprintln!("fastctx mcp-bridge: {why}");
                // What the host sent meanwhile fails rather than waits.
                while let Ok(message) = from_host.try_recv() {
                    handshake.note(&message);
                    for id in requests(&message) {
                        host.fail(id, &format!("the MCP server cannot be reached: {why}")).await;
                    }
                }
                None
            }
        };
        if let Some(mut socket) = socket {
            let made = if opened_before { again(&mut socket, &mut handshake).await } else { Ok(()) };
            opened_before = true;
            if made.is_ok() {
                delay = 1;
                if !carry(&mut socket, &mut from_host, &mut handshake, &outstanding, &host).await {
                    let _ = socket.close(None).await;
                    return Ok(());
                }
            }
            outstanding.fail_all(&host, LOST).await;
        }
        if from_host.is_closed() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(delay)).await;
        delay = (delay * 2).min(30);
    }
}

/// Carries messages both ways until the connection ends: whether the host
/// is still there.
async fn carry(
    socket: &mut Socket,
    from_host: &mut mpsc::Receiver<Value>,
    handshake: &mut Handshake,
    outstanding: &Outstanding,
    host: &Host,
) -> bool {
    loop {
        tokio::select! {
            message = from_host.recv() => {
                let Some(message) = message else { return false };
                handshake.note(&message);
                let ids = requests(&message);
                outstanding.add(&ids);
                let text = serde_json::to_string(&message).expect("JSON");
                if socket.send(Message::text(text)).await.is_err() {
                    return true;
                }
            }
            frame = socket.next() => {
                let bytes = match frame {
                    Some(Ok(Message::Text(text))) => text.as_str().as_bytes().to_vec(),
                    Some(Ok(Message::Binary(bytes))) => bytes.to_vec(),
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return true,
                    Some(Ok(_)) => continue,
                };
                let Ok(message) = mcp_message::parse(&bytes) else { continue };
                outstanding.answered(&message);
                if host.say(&message).await.is_err() {
                    return false;
                }
            }
        }
    }
}

/// Gives a new connection the host's handshake, its answer kept from the
/// host; requests of the server's meanwhile are refused.
async fn again(socket: &mut Socket, handshake: &mut Handshake) -> Result<(), String> {
    let Some((initialize, id, initialized)) = handshake.again() else { return Ok(()) };
    let made = async {
        socket
            .send(Message::text(serde_json::to_string(&initialize).expect("JSON")))
            .await
            .map_err(|e| e.to_string())?;
        loop {
            let bytes = match socket.next().await {
                Some(Ok(Message::Text(text))) => text.as_str().as_bytes().to_vec(),
                Some(Ok(Message::Binary(bytes))) => bytes.to_vec(),
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                    return Err("the connection ended in the handshake".to_string());
                }
                Some(Ok(_)) => continue,
            };
            let Ok(message) = mcp_message::parse(&bytes) else { continue };
            if message["id"] == id.as_str() && message.get("method").is_none() {
                if let Some(error) = message.get("error") {
                    return Err(format!("the MCP server refused the handshake made again: {error}"));
                }
                break;
            }
            if message.get("method").is_some()
                && let Some(asked) = message.get("id")
            {
                let refusal = serde_json::json!({"jsonrpc":"2.0","id":asked,"error":{"code":-32000,"message":"the client is making its handshake again"}});
                socket.send(Message::text(refusal.to_string())).await.map_err(|e| e.to_string())?;
            }
        }
        if let Some(initialized) = initialized {
            socket
                .send(Message::text(serde_json::to_string(&initialized).expect("JSON")))
                .await
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    tokio::time::timeout(HANDSHAKE_WITHIN, made)
        .await
        .map_err(|_| "the handshake made again took too long".to_string())?
}

enum Opened {
    Refused(Refused),
    Failed(String),
}

async fn open(url: &str, auth: &Auth, refused: Option<&Refused>) -> Result<Socket, Opened> {
    let prepared = auth.headers(refused).await.map_err(Opened::Failed)?;
    let mut request = url.into_client_request().map_err(|e| Opened::Failed(format!("{url}: {e}")))?;
    request.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static("mcp"));
    for (name, value) in &prepared.headers {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|e| Opened::Failed(format!("{name}: {e}")))?;
        let value = HeaderValue::from_str(value).map_err(|e| Opened::Failed(format!("{name}: {e}")))?;
        request.headers_mut().insert(name, value);
    }
    let uri: Uri = url.parse().map_err(|e| Opened::Failed(format!("{url}: {e}")))?;
    let origin = Origin::of(&uri).map_err(Opened::Failed)?;
    let io = connect(&origin).await.map_err(Opened::Failed)?;
    match tokio_tungstenite::client_async(request, io).await {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::Error::Http(response)) if response.status() == 401 && refused.is_none() => {
            Err(Opened::Refused(prepared.refused()))
        }
        Err(error) => Err(Opened::Failed(format!("the MCP WebSocket: {error}"))),
    }
}
