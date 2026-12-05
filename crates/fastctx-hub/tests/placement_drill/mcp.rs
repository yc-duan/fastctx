//! MCP servers a machine of the account reaches for its sessions
//! (`design-3`, 5), against the zoo of fake servers placement.py starts in
//! the drill's network (`FASTCTX_DRILL_MCP_MANIFEST`): each kind added as
//! the app adds it; those that ask for OAuth authorized, the drill playing
//! the browser, which comes back to the machine once and is pasted back
//! once; each then tried by its machine and reached as a session's host
//! reaches it, through `fastctx mcp-relay`, a cancellation reaching the
//! server, and called by the model of a real Codex session and, where the
//! drill has Claude Code, of a Claude Code one; the credentials staying on
//! that machine; an address changed
//! voiding what was granted for the old one, and a server removed taking
//! its credentials away.
use super::*;
use fastctx_types::mcp::{ListedServer, McpCall, McpReply};
use fastctx_types::mcp_bridge::{AuthState, BridgeMcp, OAuth, Transport};
use fastctx_types::profile::Server;
use std::collections::BTreeMap;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _};

const MACHINE: &str = "mcp-pc";

struct Case {
    name: &'static str,
    fixture: &'static str,
    /// The transport the zoo says it was reached by.
    wire: &'static str,
    bridge: BridgeMcp,
    /// The browser's address is pasted back, not come back to the machine.
    paste: bool,
}

fn cases(manifest: &Value) -> Result<Vec<Case>> {
    let fixture = |name: &str| -> Result<Value> {
        manifest["fixtures"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|fixture| fixture["name"] == name)
            .cloned()
            .with_context(|| format!("the zoo has no {name}"))
    };
    let url = |name: &str| -> Result<String> {
        Ok(fixture(name)?["url"].as_str().context("a fixture's address")?.to_string())
    };
    let headers = |name: &str| -> Result<BTreeMap<String, String>> {
        Ok(fixture(name)?["auth"]["headers"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
            .collect())
    };
    let auth = |name: &str, key: &str, otherwise: &str| -> Result<String> {
        Ok(fixture(name)?["auth"][key].as_str().unwrap_or(otherwise).to_string())
    };
    let bridge = |url: String| BridgeMcp { url, ..Default::default() };
    Ok(vec![
        Case {
            name: "open",
            fixture: "http-open",
            wire: "streamable-http",
            bridge: bridge(url("http-open")?),
            paste: false,
        },
        Case {
            name: "static",
            fixture: "http-static",
            wire: "streamable-http",
            bridge: BridgeMcp { headers: headers("http-static")?, ..bridge(url("http-static")?) },
            paste: false,
        },
        Case {
            name: "events",
            fixture: "http-events",
            wire: "streamable-http",
            bridge: bridge(url("http-events")?),
            paste: false,
        },
        Case {
            name: "sse",
            fixture: "sse-static",
            wire: "sse",
            bridge: BridgeMcp {
                transport: Transport::Sse,
                headers: headers("sse-static")?,
                ..bridge(url("sse-static")?)
            },
            paste: false,
        },
        Case {
            name: "ws",
            fixture: "ws",
            wire: "ws",
            bridge: BridgeMcp { transport: Transport::WebSocket, ..bridge(url("ws")?) },
            paste: false,
        },
        Case {
            name: "helper",
            fixture: "headers-helper",
            wire: "streamable-http",
            bridge: BridgeMcp {
                headers_helper: Some(auth("headers-helper", "headers_helper", "")?),
                ..bridge(url("headers-helper")?)
            },
            paste: false,
        },
        Case {
            name: "env",
            fixture: "http-env",
            wire: "streamable-http",
            bridge: BridgeMcp {
                headers: BTreeMap::from([("X-Api-Key".into(), "${ZOO_API_KEY}".into())]),
                ..bridge("${ZOO_ORIGIN}/http/env?${ZOO_QUERY}".into())
            },
            paste: false,
        },
        Case {
            name: "oauth_http",
            fixture: "oauth-http",
            wire: "streamable-http",
            bridge: BridgeMcp { oauth: Some(OAuth::default()), ..bridge(url("oauth-http")?) },
            paste: false,
        },
        Case {
            name: "oauth_sse",
            fixture: "oauth-sse",
            wire: "sse",
            bridge: BridgeMcp { transport: Transport::Sse, oauth: Some(OAuth::default()), ..bridge(url("oauth-sse")?) },
            paste: false,
        },
        Case {
            name: "oauth_fixed",
            fixture: "oauth-fixed",
            wire: "streamable-http",
            bridge: BridgeMcp {
                oauth: Some(OAuth {
                    client_id: Some(auth("oauth-fixed", "client_id", "zoo-fixed-client")?),
                    callback_port: Some(39190),
                    ..Default::default()
                }),
                ..bridge(url("oauth-fixed")?)
            },
            paste: true,
        },
        Case {
            name: "oauth_secret",
            fixture: "oauth-secret",
            wire: "streamable-http",
            bridge: BridgeMcp {
                oauth: Some(OAuth {
                    client_id: Some(auth("oauth-secret", "client_id", "zoo-fixed-client")?),
                    client_secret: Some(auth("oauth-secret", "client_secret", "zoo-fixed-secret")?),
                    callback_port: Some(39191),
                    ..Default::default()
                }),
                ..bridge(url("oauth-secret")?)
            },
            paste: false,
        },
    ])
}

/// A plain GET on loopback, as a browser makes it without following
/// redirects: the status and where it is sent, where it is.
async fn get(url: &str) -> Result<(u16, Option<String>)> {
    let rest = url.strip_prefix("http://").context("a loopback address")?;
    let (authority, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(a, p)| (a, format!("/{p}")));
    let mut stream = tokio::net::TcpStream::connect(authority).await?;
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n").as_bytes())
        .await?;
    let mut read = Vec::new();
    tokio::time::timeout(Duration::from_secs(30), stream.read_to_end(&mut read)).await??;
    let text = String::from_utf8_lossy(&read);
    let status = text.split(' ').nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
    let location = text.lines().take_while(|line| !line.is_empty()).find_map(|line| {
        line.split_once(':')
            .filter(|(name, _)| name.eq_ignore_ascii_case("location"))
            .map(|(_, value)| value.trim().to_string())
    });
    Ok((status, location))
}

async fn auth_of(world: &World, name: &str) -> Option<AuthState> {
    let Ok(McpReply::Listed { servers }) = world.mcp(None, None, McpCall::List).await else { return None };
    servers.into_iter().find(|server| server.name == name).and_then(|server| match server.server {
        ListedServer::Command { bridge, .. } => bridge.map(|said| said.auth),
        _ => None,
    })
}

async fn authorize(world: &World, case: &Case) -> Result<()> {
    let reply = world.mcp(None, None, McpCall::Authorize { name: case.name.into(), callback: None }).await?;
    let McpReply::Authorizing { url, redirect, .. } = reply else {
        anyhow::bail!("{}: no authorization began: {reply:?}", case.name)
    };
    // The zoo's authorization server consents at once and sends the browser
    // back to where it was told.
    let (status, location) = get(&url).await?;
    let location =
        location.with_context(|| format!("{}: the authorization server sent nowhere (HTTP {status})", case.name))?;
    record(
        &format!("{}: the authorization server sends the browser back where the machine said", case.name),
        location.starts_with(&redirect),
        json!({"redirect": redirect, "location": location}),
    );
    if case.paste {
        let finished =
            world.mcp(None, None, McpCall::Authorize { name: case.name.into(), callback: Some(location) }).await;
        record(
            &format!("{}: authorized with the address the browser was sent to, given back", case.name),
            matches!(finished, Ok(McpReply::Authorized { .. })),
            json!(format!("{finished:?}")),
        );
    } else {
        let (status, _) = get(&location).await?;
        let mut state = None;
        for _ in 0..60 {
            state = auth_of(world, case.name).await;
            if state == Some(AuthState::Authorized) {
                break;
            }
            pause().await;
        }
        record(
            &format!("{}: the browser comes back to its machine, and it is authorized", case.name),
            status == 200 && state == Some(AuthState::Authorized),
            json!({"status": status, "state": format!("{state:?}")}),
        );
    }
    Ok(())
}

/// Reaches `case` as a session's host does: `fastctx mcp-relay` speaking
/// MCP on its standard streams, for the conversation `address`.
async fn relay(root: &Path, address: &fastctx_types::Address, case: &Case, wire: &Path) -> Result<()> {
    let mut command = tokio::process::Command::from(super::command(root, KERNEL.get().expect("kernel path")));
    command
        .arg("mcp-relay")
        .arg(case.name)
        .env("FASTCTX_RESIDENT", address.tag())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = command.spawn()?;
    let mut input = child.stdin.take().context("the relay's input")?;
    let mut lines = tokio::io::BufReader::new(child.stdout.take().context("the relay's output")?).lines();
    let mut send = async |message: Value| -> Result<()> {
        input.write_all(format!("{message}\n").as_bytes()).await?;
        input.flush().await?;
        Ok(())
    };
    async fn answer(
        lines: &mut tokio::io::Lines<tokio::io::BufReader<tokio::process::ChildStdout>>,
        id: u64,
        within: u64,
    ) -> Option<Value> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(within);
        loop {
            let line = tokio::time::timeout_at(deadline, lines.next_line()).await.ok()?.ok()??;
            let message: Value = serde_json::from_str(&line).ok()?;
            if message["id"] == id && message.get("method").is_none() {
                return Some(message);
            }
        }
    }
    send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"drill","version":"1"}}})).await?;
    let opened = answer(&mut lines, 1, 60).await;
    record(
        &format!("{}: a session's host reaches it through the relay", case.name),
        opened.as_ref().is_some_and(|m| m.get("result").is_some()),
        json!(opened),
    );
    send(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await?;
    send(json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"whoami","arguments":{}}})).await?;
    let who = answer(&mut lines, 2, 60).await;
    let said = who
        .as_ref()
        .map(|m| m["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string())
        .unwrap_or_default();
    record(
        &format!("{}: a tool called by the host is answered by the server", case.name),
        said == format!("mcp-zoo/{}/{}", case.fixture, case.wire),
        json!({"said": said}),
    );
    send(json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"image","arguments":{}}})).await?;
    let image = answer(&mut lines, 3, 60).await;
    record(
        &format!("{}: a picture comes back whole", case.name),
        image.as_ref().is_some_and(|m| m["result"]["content"][0]["type"] == "image"),
        json!(null),
    );
    let before = std::fs::read_to_string(wire).map(|text| text.lines().count()).unwrap_or(0);
    send(json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"wait","arguments":{"seconds":6}}}))
        .await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":4,"reason":"drill"}})).await?;
    let late = answer(&mut lines, 4, 8).await;
    let heard = std::fs::read_to_string(wire).unwrap_or_default().lines().skip(before).any(|line| {
        serde_json::from_str::<Value>(line).is_ok_and(|event| {
            event["event"] == "cancel_notification" && event["fixture"] == case.fixture && event["matched"] == true
        })
    });
    record(
        &format!("{}: a call the host cancels is cancelled at the server, and not answered", case.name),
        heard && late.as_ref().is_none_or(|m| m.get("result").is_none()),
        json!({"heard": heard, "late": late}),
    );
    // Its input closed, as a host's is when its session ends.
    drop(input);
    let _ = tokio::time::timeout(Duration::from_secs(15), child.wait()).await;
    Ok(())
}

pub(super) async fn run(base: &Path) -> Result<()> {
    let manifest_path =
        std::env::var("FASTCTX_DRILL_MCP_MANIFEST").context("FASTCTX_DRILL_MCP_MANIFEST names the zoo's manifest")?;
    let manifest: Value = serde_json::from_slice(&std::fs::read(&manifest_path)?)?;
    let wire = PathBuf::from(manifest["log"].as_str().context("the zoo's log")?);
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let listen = listener.local_addr()?;
    drop(listener);
    fastctx_hub::init(
        &base.join("hub"),
        fastctx_hub::New {
            name: "lab".parse()?,
            public: vec![listen],
            listen,
            admin: name("owner"),
            password: PASS.into(),
        },
    )?;
    let mut hub = serve(base)?;
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(listen).await.is_ok() {
            break;
        }
        pause().await;
    }
    let (_device, world) = device(base, "mcp-phone", "owner", listen).await?;
    let (root, child) = node(base, MACHINE, "owner", listen).await?;
    let home = base.join("codex");
    let agent: AgentName = "codex".parse()?;
    world.add_agent_login(MACHINE.parse()?, agent.clone(), home.clone()).await.context("adding the mock login")?;
    world
        .change_agent_login(MACHINE.parse()?, agent.clone(), home.clone(), true, true, true, None, Some(true))
        .await
        .context("enabling the mock login")?;
    let choices = fastctx_types::agents::Choices { home: Some(home.clone()), ..Default::default() };
    let said = world
        .open_with(agent.clone(), None, Some(MACHINE.parse()?), "MCP_CONVERSATION".into(), Default::default(), choices)
        .await
        .context("opening a conversation")?;
    anyhow::ensure!(idle_after(&root, said.to.resident.as_str(), None).await, "the conversation did not settle");
    let accounts = ask(&root, json!({"call": "accounts"})).await?;
    let hub_id = accounts["hubs"][0]["hub"].as_str().context("the hub's id")?.to_string();

    let cases = cases(&manifest)?;
    for case in &cases {
        let kept = world
            .mcp(
                None,
                None,
                McpCall::Keep {
                    name: case.name.into(),
                    server: Server::Bridge(case.bridge.clone()),
                    machine: Some(MACHINE.parse()?),
                    keeping: false,
                },
            )
            .await;
        let asks = matches!(kept, Ok(McpReply::Kept { authorize: true, .. }));
        record(
            &format!(
                "{}: added, reached through its machine{}",
                case.name,
                if case.bridge.oauth.is_some() { ", to be authorized" } else { "" }
            ),
            kept.is_ok() && asks == case.bridge.oauth.is_some(),
            json!(format!("{kept:?}")),
        );
        if case.bridge.oauth.is_some() {
            authorize(&world, case).await?;
        }
        let tested = world.mcp(None, None, McpCall::Test { name: case.name.into() }).await;
        record(
            &format!("{}: tried by its machine, its tools listed", case.name),
            matches!(&tested, Ok(McpReply::Tested(tested)) if tested.tools.iter().any(|tool| tool == "whoami") && tested.problem.is_none()),
            json!(format!("{tested:?}")),
        );
        relay(&root, &said.to, case, &wire).await?;
    }

    // Each kind reached by real hosts: a Codex session, and a Claude Code one
    // where the drill has Claude Code, the node starts with the account's
    // servers.
    host_calls(&world, &root, &agent, &home, Default::default(), "Codex", &cases).await?;
    if let Ok(login) = std::env::var("FASTCTX_DRILL_CLAUDE_HOME") {
        let claude: AgentName = "claude".parse()?;
        let login = PathBuf::from(login);
        world
            .add_agent_login(MACHINE.parse()?, claude.clone(), login.clone())
            .await
            .context("adding the Claude login")?;
        world
            .change_agent_login(MACHINE.parse()?, claude.clone(), login.clone(), true, true, true, None, Some(true))
            .await
            .context("enabling the Claude login")?;
        let options =
            fastctx_types::agents::SessionOptions { model: Some("claude-fable-5-2".into()), ..Default::default() };
        host_calls(&world, &root, &claude, &login, options, "Claude Code", &cases).await?;
    }

    // The credentials stay on the machine that reaches the servers: in a
    // private file there, nowhere at the hub or on the device.
    let tokens = root.join("world/mcp").join(&hub_id).join("oauth/owner");
    let kept: Vec<String> = ["oauth_http", "oauth_sse", "oauth_fixed", "oauth_secret"]
        .iter()
        .filter_map(|name| std::fs::read(tokens.join(format!("{name}.json"))).ok())
        .filter_map(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter_map(|kept| kept["access_token"].as_str().map(str::to_string))
        .collect();
    #[cfg(unix)]
    let private = {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(tokens.join("oauth_http.json")).is_ok_and(|meta| meta.permissions().mode() & 0o077 == 0)
    };
    #[cfg(not(unix))]
    let private = tokens.join("oauth_http.json").is_file();
    let mut leaked = Vec::new();
    for place in [base.join("hub"), base.join("mcp-phone")] {
        for entry in walk(&place) {
            if let Ok(bytes) = std::fs::read(&entry)
                && kept.iter().any(|token| bytes.windows(token.len()).any(|window| window == token.as_bytes()))
            {
                leaked.push(entry.display().to_string());
            }
        }
    }
    record(
        "the credentials are kept privately on the machine, and found neither at the hub nor on the device",
        kept.len() == 4 && private && leaked.is_empty(),
        json!({"kept": kept.len(), "private": private, "leaked": leaked}),
    );

    // An edit saved as the app saves one, shown no secret: what it leaves
    // empty stays as the machine keeps it; replaced outright, it does not.
    let keep_as = async |name: &str, bridge: BridgeMcp, keeping: bool| -> Result<()> {
        world
            .mcp(
                None,
                None,
                McpCall::Keep {
                    name: name.into(),
                    server: Server::Bridge(bridge),
                    machine: Some(MACHINE.parse()?),
                    keeping,
                },
            )
            .await?;
        Ok(())
    };
    let tried = async |name: &str| world.mcp(None, None, McpCall::Test { name: name.into() }).await;
    let mut unshown = cases.iter().find(|case| case.name == "static").context("static")?.bridge.clone();
    unshown.headers.values_mut().for_each(String::clear);
    keep_as("static", unshown.clone(), true).await?;
    let tested = tried("static").await;
    record(
        "an edit that names a header with no value keeps the value the machine stored",
        matches!(&tested, Ok(McpReply::Tested(tested)) if tested.problem.is_none() && tested.tools.iter().any(|tool| tool == "whoami")),
        json!(format!("{tested:?}")),
    );
    keep_as("static", unshown, false).await?;
    let tested = tried("static").await;
    record(
        "the same server replaced outright sends the header empty, and the server refuses it",
        matches!(&tested, Ok(McpReply::Tested(tested)) if tested.problem.is_some()),
        json!(format!("{tested:?}")),
    );
    let mut secretless = cases.iter().find(|case| case.name == "oauth_secret").context("oauth_secret")?.bridge.clone();
    if let Some(oauth) = secretless.oauth.as_mut() {
        oauth.client_secret = None;
    }
    keep_as("oauth_secret", secretless, true).await?;
    let state = auth_of(&world, "oauth_secret").await;
    let tested = tried("oauth_secret").await;
    record(
        "an edit that leaves the client's secret out keeps it, and the credentials granted with it",
        state == Some(AuthState::Authorized)
            && matches!(&tested, Ok(McpReply::Tested(tested)) if tested.problem.is_none()),
        json!({"state": format!("{state:?}"), "tested": format!("{tested:?}")}),
    );

    // An address changed voids what was granted for the old one.
    let mut moved = cases.iter().find(|case| case.name == "oauth_http").context("oauth_http")?.bridge.clone();
    moved.url.push_str("?moved=1");
    world
        .mcp(
            None,
            None,
            McpCall::Keep {
                name: "oauth_http".into(),
                server: Server::Bridge(moved),
                machine: Some(MACHINE.parse()?),
                keeping: false,
            },
        )
        .await?;
    let state = auth_of(&world, "oauth_http").await;
    record(
        "an address changed voids the credentials granted for the old one",
        state == Some(AuthState::Needed) && !tokens.join("oauth_http.json").exists(),
        json!({"state": format!("{state:?}")}),
    );

    // A server removed takes its credentials away.
    world.mcp(None, None, McpCall::Remove { name: "oauth_secret".into() }).await?;
    let mut gone = false;
    for _ in 0..120 {
        if !tokens.join("oauth_secret.json").exists() {
            gone = true;
            break;
        }
        pause().await;
    }
    record("a server removed takes its credentials away", gone, json!(null));

    let mut child = child;
    let _ = child.kill();
    let _ = child.wait();
    let _ = hub.kill();
    let _ = hub.wait();
    anyhow::ensure!(FAILED.load(std::sync::atomic::Ordering::Relaxed) == 0, "a check failed");
    Ok(())
}

/// Each case's tool called by a real session of `agent` in its login `home`
/// (`host` names it): a conversation opened there, and its model asked, in a
/// second turn so the session's servers are up by then, to call every
/// server's `whoami` in turn (`[[calls]]` of the drill's model stand-ins);
/// what each answered is in its reply.
async fn host_calls(
    world: &World,
    root: &Path,
    agent: &AgentName,
    home: &Path,
    options: fastctx_types::agents::SessionOptions,
    host: &str,
    cases: &[Case],
) -> Result<()> {
    let choices = fastctx_types::agents::Choices { home: Some(home.to_path_buf()), ..Default::default() };
    let opened = world
        .open_with(agent.clone(), None, Some(MACHINE.parse()?), "MCP_HOST".into(), options, choices)
        .await
        .with_context(|| format!("opening a {host} conversation to call the servers"))?;
    let resident = opened.to.resident.as_str();
    anyhow::ensure!(idle_after(root, resident, None).await, "the {host} conversation did not settle");
    let before = last_turn(root, resident);
    let calls: Vec<String> = cases.iter().map(|case| format!("{}/whoami", case.name)).collect();
    let (told, said) = cli(root, &["talk", &opened.to.tag(), &format!("[[calls: {}]]", calls.join(" "))]).await;
    let settled = idle_after(root, resident, before).await;
    let (_, text) = cli(root, &["conversation", "export", &opened.to.tag()]).await;
    let answered =
        text.lines().rev().find(|line| line.starts_with("called:") || line.starts_with("no tool")).unwrap_or_default();
    for case in cases {
        let answer = format!("{}/whoami=mcp-zoo/{}/{}", case.name, case.fixture, case.wire);
        record(
            &format!("{}: a real {host} session's call of its tool is answered by the server", case.name),
            told && settled && answered.contains(&answer),
            json!({"answered": answered, "told": told, "settled": settled, "said": said.chars().take(300).collect::<String>()}),
        );
    }
    Ok(())
}

/// What the command line of the node at `root` says to `args`, as the person
/// at the computer asks it: whether it succeeded, and its output.
async fn cli(root: &Path, args: &[&str]) -> (bool, String) {
    let mut command = tokio::process::Command::from(super::command(root, KERNEL.get().expect("kernel path")));
    command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    match tokio::time::timeout(Duration::from_secs(120), command.output()).await {
        Ok(Ok(out)) => (
            out.status.success(),
            format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)),
        ),
        Ok(Err(error)) => (false, error.to_string()),
        Err(_) => (false, "the command did not end within two minutes".into()),
    }
}

/// Every file under `dir`.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut left = vec![dir.to_path_buf()];
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                left.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found
}
