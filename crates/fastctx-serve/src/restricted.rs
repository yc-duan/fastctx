//! A fixed tool surface for sessions that must never enter the ordinary
//! workbench dispatch path. Only the advertised names are callable.

use crate::{PROTOCOL_VERSIONS, error_response, protocol, response, stdio};
use serde_json::{Value, json};
use std::future::Future;

/// Serve calls in order. A slow reader backpressures the input thread
/// instead of accumulating work or spawning a task per request.
pub async fn serve<F>(tools: Vec<Value>, mut call: impl FnMut(String, Value) -> F) -> anyhow::Result<()>
where
    F: Future<Output = Result<Vec<Value>, String>>,
{
    let mut input = stdio::input();
    let (output, printing) = stdio::Output::start();
    let mut initialized = false;
    let host = fastctx_platform::host_process::parent_identity();
    let gone = async move {
        if let Ok(host) = host
            && fastctx_platform::host_process::exited(&host).await.is_ok()
        {
            return;
        }
        std::future::pending::<()>().await;
    };
    tokio::pin!(gone);
    loop {
        let line = tokio::select! {
            () = output.closed() => break,
            () = &mut gone => break,
            next = input.recv() => match next {
                Some(stdio::Input::Line(bytes)) => bytes,
                Some(stdio::Input::Failed(e)) => return Err(e.into()),
                Some(stdio::Input::TooLong) => {
                    output.send(&error_response(&Value::Null, -32600, "request too large")).await;
                    continue;
                }
                Some(stdio::Input::Ended) | None => break,
            },
        };
        if line.trim_ascii().is_empty() {
            continue;
        }
        let Ok(mut message) = serde_json::from_slice::<Value>(&line) else {
            output.send(&error_response(&Value::Null, -32700, "invalid JSON")).await;
            continue;
        };
        let Some(id) = message.get_mut("id").map(Value::take) else { continue };
        let mut params = message.get_mut("params").map(Value::take).unwrap_or(Value::Null);
        let method = message["method"].as_str().unwrap_or_default();
        let proto = match protocol::Protocol::request(method, &params, initialized) {
            Ok(value) => value,
            Err(error) => {
                output.send(&json!({"jsonrpc":"2.0","id":id,"error":error})).await;
                continue;
            }
        };
        let answer = match method {
            "initialize" => {
                initialized = true;
                let revision = params["protocolVersion"]
                    .as_str()
                    .filter(|v| PROTOCOL_VERSIONS.contains(v))
                    .unwrap_or(PROTOCOL_VERSIONS[0]);
                response(
                    &id,
                    json!({"protocolVersion":revision,"serverInfo":protocol::server_info(),"capabilities":{"tools":{}}}),
                )
            }
            "server/discover" => proto.response(&id, protocol::discovery(), true),
            "ping" => proto.response(&id, json!({}), false),
            "tools/list" => proto.response(&id, json!({"tools": tools}), true),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or_default();
                if !tools.iter().any(|tool| tool["name"] == name) {
                    error_response(&id, -32602, "no such tool in this session")
                } else {
                    let name = name.to_owned();
                    let args = params.get_mut("arguments").map(Value::take).unwrap_or_else(|| json!({}));
                    let result = match call(name, args).await {
                        Ok(content) => json!({"content": content}),
                        Err(error) => json!({"isError": true, "content": [{"type":"text", "text":error}]}),
                    };
                    proto.response(&id, result, false)
                }
            }
            _ => error_response(&id, -32601, "method not found"),
        };
        output.send(&answer).await;
    }
    drop(output);
    printing.await??;
    Ok(())
}
