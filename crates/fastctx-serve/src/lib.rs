//! `fastctx serve`: the MCP server an agent session starts.
//!
//! It speaks MCP's stdio transport with the host and turns each tool call
//! into a call to this machine's node, starting the node if it is not
//! running. It keeps nothing of the World itself: when the node restarts,
//! calls in flight fail and say that whether they took effect is unknown;
//! the session goes on and the next call reaches the new node.

mod answer;
mod file_session;
mod listing;
mod pending;
mod protocol;
mod relayed;
pub mod restricted;
mod run_failure;
mod session;
mod stdio;
mod tools;

pub use file_session::serve_files;
use std::sync::Arc;

use fastctx_types::layout::WorldDir;
use serde_json::{Value, json};

use session::Session;
use stdio::{Input, Output};

/// The MCP revisions this server speaks; it answers in the client's when it
/// knows it, and in the newest otherwise, as the protocol asks.
const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Serves one session until its host closes standard input, then lets the
/// calls in flight answer. Each call ends within the `run` wait, so this
/// ends too.
pub async fn serve(world: WorldDir, writes_off: bool) -> anyhow::Result<()> {
    serve_starting(world, writes_off, None).await
}

pub async fn serve_starting(
    world: WorldDir,
    writes_off: bool,
    startup: Option<fastctx_platform::FileLock>,
) -> anyhow::Result<()> {
    let host = fastctx_platform::host_process::parent_identity();
    let gone = async {
        match host {
            Ok(host) => match fastctx_platform::host_process::exited(&host).await {
                Ok(()) => return,
                Err(error) => eprintln!(
                    "fastctx serve: observing its host failed: {error}; standard input still determines its lifetime"
                ),
            },
            Err(error) => eprintln!(
                "fastctx serve: identifying its host failed: {error}; standard input still determines its lifetime"
            ),
        }
        std::future::pending::<()>().await;
    };
    tokio::select! {
        result = serve_session(world, writes_off, startup) => result,
        () = gone => {
            eprintln!("fastctx serve: the process that started it exited; leaving");
            Ok(())
        }
    }
}

async fn serve_session(
    world: WorldDir,
    writes_off: bool,
    mut startup: Option<fastctx_platform::FileLock>,
) -> anyhow::Result<()> {
    let session = Arc::new(Session::new(world, writes_off)?);
    let mut input = stdio::input();
    let (output, printing) = Output::start();
    // The account's MCP servers this session relays, started at once so
    // that their tools are ready by the host's first listing; the host is
    // told when they change after it.
    let (relayed, telling) = match session.relayed_list().and_then(|list| relayed::Relayed::start(&list)) {
        Some((relayed, mut changes)) => {
            let (told, output) = (relayed.clone(), output.clone());
            let telling = tokio::spawn(async move {
                while changes.recv().await.is_some() {
                    if told.changed() {
                        output.send(&tools::list_changed()).await;
                    }
                }
            });
            (Some(relayed), Some(telling))
        }
        None => (None, None),
    };
    // Hold each media slot through stdout flush, including when a
    // caller cancels after the response has already been queued.
    let media_slots = Arc::new(tokio::sync::Semaphore::new(2));
    let mut pending = pending::Pending::new();
    let lists = listing::Listings::start(session.clone(), output.clone(), relayed.clone(), writes_off);
    let mut ended = "standard input ended";
    let mut connected = true;
    loop {
        let input = tokio::select! {
            biased;
            () = output.closed() => {
                ended = "standard output closed";
                connected = false;
                break;
            }
            failed = pending.completed(), if pending.busy() => {
                if let Some(id) = failed {
                    output.send(&error_response(&id, -32603, "a tool call stopped unexpectedly; its outcome is unknown")).await;
                }
                continue;
            }
            input = input.recv() => match input { Some(input) => input, None => break },
        };
        let line = match input {
            Input::Line(line) => line,
            Input::Ended => break,
            Input::TooLong => {
                output
                    .send(&error_response(&Value::Null, -32600, "MCP request exceeds the local request budget"))
                    .await;
                continue;
            }
            Input::Failed(error) => {
                eprintln!("fastctx serve: reading standard input: {error}");
                ended = "reading standard input failed";
                break;
            }
        };
        if line.trim_ascii().is_empty() {
            continue;
        }
        let mut message: Value = match serde_json::from_slice(&line) {
            Ok(message) => message,
            Err(error) => {
                output.send(&error_response(&Value::Null, -32700, &format!("parse error: {error}"))).await;
                continue;
            }
        };
        let bytes = line.len();
        drop(line);
        let id = message.get_mut("id").map(Value::take);
        let mut params = message.get_mut("params").map(Value::take).unwrap_or(Value::Null);
        let method = message.get("method").and_then(Value::as_str);
        let protocol = match (method, id.as_ref()) {
            (Some(method), Some(id)) => match protocol::Protocol::request(method, &params, session.initialized()) {
                Ok(protocol) => protocol,
                Err(error) => {
                    output.send(&json!({ "jsonrpc": "2.0", "id": id, "error": error })).await;
                    continue;
                }
            },
            _ => protocol::Protocol::Legacy,
        };
        match (method, id) {
            (Some("initialize"), Some(id)) => {
                startup.take();
                session.introduce(params.get("clientInfo").unwrap_or(&Value::Null));
                let asked = params.get("protocolVersion").and_then(Value::as_str);
                let version = asked.filter(|asked| PROTOCOL_VERSIONS.contains(asked)).unwrap_or(PROTOCOL_VERSIONS[0]);
                output
                    .send(&response(
                        &id,
                        json!({
                            "protocolVersion": version,
                            "capabilities": { "tools": { "listChanged": true } },
                            "serverInfo": { "name": "fastctx", "version": env!("CARGO_PKG_VERSION") }
                        }),
                    ))
                    .await;
            }
            (Some("server/discover"), Some(id)) => {
                startup.take();
                output.send(&protocol.response(&id, protocol::discovery(), true)).await;
            }
            (Some("ping"), Some(id)) => output.send(&protocol.response(&id, json!({}), false)).await,
            (Some("tools/list"), Some(id)) => {
                lists.request(id, params.get_mut("_meta").map(Value::take), protocol).await?;
            }
            (Some("tools/call"), Some(id)) => {
                let key = id.to_string();
                let slot = match pending.reserve(&key, bytes) {
                    Ok(slot) => slot,
                    Err(error) => {
                        output.send(&error_response(&id, -32000, error)).await;
                        continue;
                    }
                };
                let main = session.clone();
                let (session, output) = (session.for_call(params.get("_meta")), output.clone());
                let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
                let found = relayed.as_ref().and_then(|relayed| relayed.find(name));
                let slots = (matches!(name, fastctx_types::media::TOOL | fastctx_types::media::PREPARE)
                    && session.codex(params.get("_meta")))
                .then(|| media_slots.clone());
                pending.start(key, found.is_some(), slot, async move {
                    let media = match slots {
                        Some(slots) => Some(slots.acquire_owned().await.expect("the media queue remains open")),
                        None => None,
                    };
                    let arguments = params.get_mut("arguments").map(Value::take).unwrap_or_else(|| json!({}));
                    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
                    let mut answer = if let Some((server, tool)) = found {
                        let allowance = session.allowance(params.get("_meta"));
                        relayed::Relayed::call(&server, &tool, arguments, allowance).await
                    } else {
                        match name {
                            "run" => session.run(&arguments, params.get("_meta")).await,
                            fastctx_types::desktop::TOOL if session.woken() && session.codex(params.get("_meta")) => {
                                session.computer_use(arguments, params.get("_meta")).await
                            }
                            fastctx_types::media::PREPARE if session.woken() && session.codex(params.get("_meta")) => {
                                session.prepare_media(arguments, params.get("_meta")).await
                            }
                            fastctx_types::media::TOOL if session.codex(params.get("_meta")) => {
                                session.read_media(arguments, params.get("_meta")).await
                            }
                            // Sessions whose host listed the tools before writing
                            // became the shell's commands may still call these.
                            "edit" | "write" | "apply_patch" => {
                                session.write(name, &arguments, params.get("_meta")).await
                            }
                            // Whether this conversation may ask for colleagues is
                            // the node's to say: a host may still hold the tools
                            // after the user turned them off.
                            "ask_colleague" => session.ask(&arguments, params.get("_meta")).await,
                            "message_colleague" => session.message(&arguments, params.get("_meta")).await,
                            // The node says again whether this session speaks.
                            fastctx_types::voice::TOOL => session.say(&arguments, params.get("_meta")).await,
                            _ => {
                                output.send(&error_response(&id, -32602, "unknown tool")).await;
                                return;
                            }
                        }
                    };
                    // A call that reached a node starts watching it, for
                    // the resident it now knows.
                    main.watch_tools(&output, params.get("_meta"));
                    match session.bound(&mut answer, params.get("_meta")) {
                        Ok(()) => {
                            if answer.facts.is_some() {
                                let kept = match session.client(params.get("_meta")).await {
                                    Ok(client) => answer.keep_facts(client).await.map_err(|error| error.to_string()),
                                    Err(error) => Err(error),
                                };
                                if let Err(error) = kept {
                                    output
                                        .send(&error_response(
                                            &id,
                                            -32603,
                                            &format!("could not preserve call facts: {error}"),
                                        ))
                                        .await;
                                    return;
                                }
                            }
                            let response =
                                protocol.response(&id, tools::result(&answer.content, answer.is_error), false);
                            let _ = output.send_answer(response, answer, media).await;
                        }
                        Err(error) => {
                            eprintln!("fastctx serve: could not preserve the full answer: {error}");
                            output
                                .send(&error_response(
                                    &id,
                                    -32603,
                                    "could not preserve the full answer; see the server's diagnostics",
                                ))
                                .await;
                        }
                    }
                });
            }
            (Some("notifications/cancelled"), None) => {
                // A cancelled call gets no answer. What it started in the
                // World goes on: a job does not end with the call.
                if let Some(request) = params.get("requestId") {
                    pending.cancel(request);
                }
            }
            (Some(_), None) => {}
            // Codex offers its models resource tools for every server; this
            // one has none, and files are read in the shell.
            (Some(method), Some(id)) if method.starts_with("resources/") => {
                output
                    .send(&error_response(
                        &id,
                        -32601,
                        "fastctx has no resources; to read a file, call the run tool with `fastctx view PATH`",
                    ))
                    .await
            }
            (Some(method), Some(id)) => {
                output.send(&error_response(&id, -32601, &format!("method not found: {method}"))).await
            }
            // Answers to requests this server never sends.
            (None, _) => {}
        }
    }
    eprintln!("fastctx serve: {ended}; closing the session");
    let (listed, ()) = tokio::join!(lists.finish(connected), pending.close(connected));
    session.stop_watching();
    if let Some(telling) = telling {
        telling.abort();
    }
    drop(output);
    printing.await??;
    listed?;
    Ok(())
}

fn response(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
