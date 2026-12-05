//! `fastctx mcp auth`: authorizing a server one of the user's machines
//! reaches with OAuth. The machine answers the address the user opens; in a
//! terminal on that machine the browser is opened, and the command waits
//! for it to come back. A browser elsewhere ends on an address that does
//! not open: given back with `--callback`, it finishes the authorization.

use anyhow::bail;
use fastctx_types::mcp::{ListedServer, McpCall, McpReply};
use fastctx_types::mcp_bridge::AuthState;
use std::io::IsTerminal as _;
use std::time::{Duration, Instant};

/// How long the command waits for the browser to come back.
const WAITS: Duration = Duration::from_secs(600);

pub(crate) fn run(
    ask: &dyn Fn(McpCall) -> anyhow::Result<McpReply>,
    name: String,
    callback: Option<String>,
    wait: Option<bool>,
) -> anyhow::Result<()> {
    if let Some(address) = callback {
        return match ask(McpCall::Authorize { name: name.clone(), callback: Some(address) })? {
            McpReply::Authorized { .. } => {
                println!("{name} is authorized");
                Ok(())
            }
            _ => bail!("the node did not answer the authorization"),
        };
    }
    let McpReply::Authorizing { machine, url, redirect, .. } =
        ask(McpCall::Authorize { name: name.clone(), callback: None })?
    else {
        bail!("the node did not answer the authorization");
    };
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    println!("Open this address to authorize {name}:\n\n{url}\n");
    println!(
        "The browser comes back to {redirect} on {machine}. Where it cannot reach {machine}, the page it ends on does not open: give its whole address with `fastctx mcp auth {name} --callback 'ADDRESS'`."
    );
    let here = here(&redirect);
    if terminal && here {
        open_browser(&url);
    }
    if !wait.unwrap_or(terminal) {
        return Ok(());
    }
    let pasted = terminal.then(read_pasted);
    let began = Instant::now();
    while began.elapsed() < WAITS {
        if let Some(pasted) = &pasted
            && let Ok(address) = pasted.try_recv()
        {
            match ask(McpCall::Authorize { name: name.clone(), callback: Some(address) }) {
                Ok(McpReply::Authorized { .. }) => {
                    println!("{name} is authorized");
                    return Ok(());
                }
                Ok(_) => bail!("the node did not answer the authorization"),
                Err(error) => eprintln!("{error}"),
            }
        }
        match state(ask, &name)? {
            Some(AuthState::Authorized) => {
                println!("{name} is authorized");
                return Ok(());
            }
            Some(AuthState::Needed) => bail!("the authorization of {name} did not finish; begin it again"),
            _ => {}
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    bail!("the browser did not come back within {} minutes", WAITS.as_secs() / 60)
}

/// How the server `name` stands authorized, as the account's list says.
fn state(ask: &dyn Fn(McpCall) -> anyhow::Result<McpReply>, name: &str) -> anyhow::Result<Option<AuthState>> {
    let McpReply::Listed { servers } = ask(McpCall::List)? else { bail!("the node did not list MCP servers") };
    Ok(servers.into_iter().find(|server| server.name == name).and_then(|server| match server.server {
        ListedServer::Command { bridge, .. } => bridge.map(|said| said.auth),
        _ => None,
    }))
}

/// Whether the browser coming back to `redirect` comes back to this
/// machine: something listens on that loopback port here.
fn here(redirect: &str) -> bool {
    let Some(port) =
        redirect.strip_prefix("http://127.0.0.1:").and_then(|rest| rest.split('/').next()?.parse::<u16>().ok())
    else {
        return false;
    };
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// Reads addresses pasted into the terminal, as the browser ended on them.
fn read_pasted() -> std::sync::mpsc::Receiver<String> {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            let line = line.trim().to_string();
            if line.contains("code=") && send.send(line).is_err() {
                break;
            }
        }
    });
    receive
}

/// Opens `url` in this machine's browser, where it has one.
fn open_browser(url: &str) {
    let opened = if cfg!(windows) {
        std::process::Command::new("rundll32.exe").arg("url.dll,FileProtocolHandler").arg(url).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else if std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        std::process::Command::new("xdg-open").arg(url).spawn()
    } else {
        return;
    };
    if opened.is_ok() {
        println!("The address was opened in this machine's browser.");
    }
}
