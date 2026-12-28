//! Loopback only. There is no native path resolver, process service, URL
//! fetch, directory listing, write operation or route to another machine.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use fastctx_platform::sync::Mutex;
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::{
    Message,
    handshake::server::{ErrorResponse, Request, Response},
    protocol::WebSocketConfig,
};

pub(super) struct Original {
    pub file: Mutex<std::fs::File>,
    pub size: u64,
}

type Originals = Mutex<HashMap<String, Arc<Original>>>;
pub(super) type Files = Arc<Originals>;
// Neither a lingering connection nor an open handle owns a turn's files.
type Handles = HashMap<String, Weak<Original>>;

// Bound the encoded bodies still being written to official clients across
// every conversation, not only files concurrently being prepared.
static PAYLOADS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
const MAX: u64 = 32 << 20;

pub(super) async fn serve(listener: TcpListener, token: String, files: Weak<Originals>) {
    let mut peers = tokio::task::JoinSet::new();
    let auth = Arc::new(format!("Bearer {token}"));
    loop {
        tokio::select! {
            ready=listener.accept()=>{
                let Ok((socket,peer))=ready else {break};
                if !peer.ip().is_loopback() || peers.len()>=4 { continue; }
                peers.spawn(connection(socket,auth.clone(),files.clone()));
            }
            _=peers.join_next(), if !peers.is_empty()=>{}
        }
    }
}

async fn connection(socket: TcpStream, auth: Arc<String>, files: Weak<Originals>) {
    let check = move |req: &Request, response: Response| {
        if req.uri().path() == "/"
            && req.uri().query().is_none()
            && !req.headers().contains_key("origin")
            && req.headers().get("authorization").is_some_and(|v| v.as_bytes() == auth.as_bytes())
        {
            Ok(response)
        } else {
            let mut refused = ErrorResponse::new(None);
            *refused.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
            Err(refused)
        }
    };
    let config = WebSocketConfig::default().max_message_size(Some(64 << 10)).max_frame_size(Some(64 << 10));
    let accept = tokio_tungstenite::accept_hdr_async_with_config(socket, check, Some(config));
    let Ok(Ok(mut ws)) = tokio::time::timeout(Duration::from_secs(3), accept).await else { return };
    let mut handles = Handles::new();
    let mut ready = false;
    while let Some(Ok(frame)) = ws.next().await {
        if frame.is_close() {
            break;
        }
        if !frame.is_text() {
            continue;
        }
        let Ok(request) = serde_json::from_slice::<Value>(&frame.into_data()) else { break };
        let Some(method) = request["method"].as_str() else { break };
        if method == "initialized" {
            ready = true;
            continue;
        }
        let Some(id) = request.get("id") else { break };
        let args = &request["params"];
        let body = ready && matches!(method, "fs/readFile" | "fs/readBlock");
        let _permit = if body {
            let Ok(Ok(slot)) = tokio::time::timeout(Duration::from_secs(15), PAYLOADS.acquire()).await else { break };
            Some(slot)
        } else {
            None
        };
        let answer = if body {
            payload(&files, &handles, method, args, id).await
        } else {
            let result = match method {
                "initialize" if !ready && args["resumeSessionId"].is_null() => {
                    let Ok(session) = super::random() else { break };
                    Some(json!({"sessionId":session,"environmentInfo":info()}))
                }
                "environment/info" if ready => Some(info()),
                _ if ready => files.upgrade().and_then(|files| read(&files, &mut handles, method, args)),
                _ => None,
            };
            result.map(|value| json!({"id":id,"result":value}).to_string())
        };
        let body = answer.filter(|_| !method.starts_with("fs/") || files.strong_count() > 0).unwrap_or_else(|| {
            json!({"id":id,"error":{"code":-32602,"message":"Only prepared media files can be read in this turn."}})
                .to_string()
        });
        if !matches!(
            tokio::time::timeout(Duration::from_secs(20), ws.send(Message::Text(body.into()))).await,
            Ok(Ok(()))
        ) {
            break;
        }
    }
}

fn info() -> Value {
    json!({
        "shell":{"name":"sh","path":"/bin/false"},"cwd":format!("file://{}",super::ROOT),
        "platformOs":"linux","capabilities":{"sandboxedFileStreaming":true}
    })
}

fn read(files: &Files, handles: &mut Handles, method: &str, args: &Value) -> Option<Value> {
    let handle = || args["handleId"].as_str().filter(|s| !s.is_empty() && s.len() <= 160);
    if method == "fs/close" {
        handles.remove(handle()?)?;
        return Some(json!({}));
    }
    let uri = args["path"].as_str()?;
    let file = files.lock().get(uri)?.clone();
    match method {
        "fs/getMetadata" => Some(json!({
            "isDirectory":false,"isFile":true,"isSymlink":false,
            "size":file.size,"createdAtMs":0,"modifiedAtMs":0
        })),
        "fs/canonicalize" => Some(json!({"path":uri})),
        "fs/open" if handles.len() < 32 && (args["mode"].is_null() || args["mode"] == "read") => {
            let key = handle()?;
            if handles.contains_key(key) {
                return None;
            }
            handles.insert(key.to_string(), Arc::downgrade(&file));
            Some(json!({"handleId":key}))
        }
        _ => None,
    }
}

/// Write aligned Base64 blocks into the final JSON buffer, avoiding a
/// full-sized raw allocation and multiple copies of the encoded picture.
async fn payload(files: &Weak<Originals>, handles: &Handles, method: &str, args: &Value, id: &Value) -> Option<String> {
    let whole = method == "fs/readFile";
    let (file, offset, len) = if whole {
        let file = files.upgrade()?.lock().get(args["path"].as_str()?)?.clone();
        let n = file.size;
        (file, 0, n)
    } else {
        let file = handles.get(args["handleId"].as_str()?)?.upgrade()?;
        let start = args["offset"].as_u64()?;
        let n = args["len"].as_u64()?.min(1 << 20).min(file.size.checked_sub(start)?);
        (file, start, n)
    };
    if len > MAX {
        return None;
    }
    let mut answer = format!("{{\"id\":{id},\"result\":{{");
    fastctx_platform::task::blocking(move || {
        answer.push_str(if whole { "\"dataBase64\":\"" } else { "\"chunk\":\"" });
        answer.reserve(usize::try_from(len.div_ceil(3) * 4).ok()? + 32);
        let mut source = file.file.lock();
        source.seek(SeekFrom::Start(offset)).ok()?;
        let mut block = vec![0u8; 96 * 1024];
        let mut left = usize::try_from(len).ok()?;
        while left > 0 {
            let n = block.len().min(left);
            source.read_exact(&mut block[..n]).ok()?;
            STANDARD.encode_string(&block[..n], &mut answer);
            left -= n;
        }
        answer.push('"');
        if !whole {
            answer.push_str(if offset + len == file.size { ",\"eof\":true" } else { ",\"eof\":false" });
        }
        answer.push_str("}}");
        Some(answer)
    })
    .await
}
