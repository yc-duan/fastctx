//! Configure MCP servers for the account the caller works for.

use clap::{Args, Subcommand};
use fastctx_types::mcp::*;
use fastctx_types::mcp_bridge::{AuthState, BridgeMcp, OAuth, Transport};
use fastctx_types::profile::{self, CommandMcp, RemoteMcp, Server};
use fastctx_types::{AccountName, Call, HubName, Reply, access::Written};

#[derive(Args)]
pub(crate) struct McpArgs {
    #[arg(long = "as", global = true)]
    account: Option<AccountName>,
    #[arg(long, global = true)]
    hub: Option<HubName>,
    #[command(subcommand)]
    command: McpCommand,
}
#[derive(Subcommand)]
// Parsed once, from the command line.
#[allow(clippy::large_enum_variant)]
enum McpCommand {
    List,
    Add {
        name: Option<String>,
        #[arg(long)]
        on: Option<Written>,
        #[arg(long,conflicts_with_all=["url","command"])]
        json: Option<String>,
        #[arg(long, conflicts_with = "command")]
        url: Option<String>,
        /// The server speaks the older HTTP with server-sent events: reached
        /// through one of your machines (`--on`), as the Codex has none.
        #[arg(long, requires = "url")]
        sse: bool,
        /// A header sent with every request, as `Name: value` or `Name=value`.
        #[arg(long, requires = "url")]
        header: Vec<String>,
        /// A command on the server's machine that prints a JSON object of
        /// headers sent with every request.
        #[arg(long = "headers-helper", requires = "url")]
        headers_helper: Option<String>,
        /// A client registered with the server's authorization server
        /// beforehand.
        #[arg(long = "client-id", requires = "url")]
        client_id: Option<String>,
        #[arg(long = "client-secret", requires = "client_id")]
        client_secret: Option<String>,
        /// The OAuth scopes asked for.
        #[arg(long, requires = "url")]
        scope: Option<String>,
        /// The loopback port the browser comes back to, as the client was
        /// registered with it.
        #[arg(long = "callback-port", requires = "url")]
        callback_port: Option<u16>,
        /// Reach the server through one of your machines (`--on`), not from
        /// each session's own.
        #[arg(long, requires = "url")]
        bridge: bool,
        /// Replace a server reached through a machine at the same address,
        /// keeping the secrets kept for it that this leaves out: a header
        /// given with no value (`--header Name:`), the headers helper, the
        /// OAuth client, and the secret of the same client.
        #[arg(long = "keep-secrets", requires = "url")]
        keep_secrets: bool,
        /// Add a server that asks for authorization without beginning it.
        #[arg(long = "no-auth")]
        no_auth: bool,
        #[arg(long)]
        env: Vec<String>,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(last = true)]
        command: Vec<String>,
    },
    /// List existing configurations; select their numbered entries to import.
    Import {
        #[arg(long)]
        on: Option<Written>,
        #[arg(long, value_delimiter = ',')]
        select: Vec<usize>,
        /// The name it is kept under, for the one selected.
        #[arg(long, requires = "select")]
        as_name: Option<String>,
    },
    Test {
        name: String,
    },
    /// Authorize, with OAuth, a server one of your machines reaches: the
    /// address to open is printed, and the browser comes back to that
    /// machine; where it cannot, give the address it ended on.
    Auth {
        name: String,
        /// The whole address the browser ended on.
        #[arg(long)]
        callback: Option<String>,
        /// Wait for the browser to come back; the default in a terminal.
        #[arg(long, conflicts_with = "no_wait")]
        wait: bool,
        #[arg(long = "no-wait")]
        no_wait: bool,
    },
    Remove {
        name: String,
    },
}

/// Headers as `Name: value` or `Name=value`.
fn headers(values: Vec<String>) -> anyhow::Result<std::collections::BTreeMap<String, String>> {
    values
        .into_iter()
        .map(|value| {
            let colon = value.find(':');
            let equals = value.find('=');
            let at = match (colon, equals) {
                (Some(colon), Some(equals)) => colon.min(equals),
                (Some(at), None) | (None, Some(at)) => at,
                (None, None) => anyhow::bail!("expected a header as Name: value"),
            };
            Ok((value[..at].trim().to_string(), value[at + 1..].trim().to_string()))
        })
        .collect()
}
fn pairs(values: Vec<String>) -> anyhow::Result<std::collections::BTreeMap<String, String>> {
    values
        .into_iter()
        .map(|value| {
            value
                .split_once('=')
                .map(|(k, v)| (k.into(), v.into()))
                .ok_or_else(|| anyhow::anyhow!("expected NAME=VALUE"))
        })
        .collect()
}
pub(crate) fn run(args: McpArgs) -> anyhow::Result<()> {
    let ask = |mcp| -> anyhow::Result<McpReply> {
        match crate::ask::call(Call::Mcp { hub: args.hub.clone(), account: args.account.clone(), mcp })?.0 {
            Reply::Mcp { result: reply } => Ok(reply),
            _ => anyhow::bail!("the node did not answer the MCP call"),
        }
    };
    match args.command {
        McpCommand::List => show(ask(McpCall::List)?)?,
        McpCommand::Test { name } => show(ask(McpCall::Test { name })?)?,
        McpCommand::Auth { name, callback, wait, no_wait } => {
            let wait = if wait {
                Some(true)
            } else if no_wait {
                Some(false)
            } else {
                None
            };
            crate::mcp_auth::run(&ask, name, callback, wait)?;
        }
        McpCommand::Remove { name } => show(ask(McpCall::Remove { name })?)?,
        McpCommand::Add {
            name,
            on,
            json,
            url,
            sse,
            header,
            headers_helper,
            client_id,
            client_secret,
            scope,
            callback_port,
            bridge,
            keep_secrets,
            no_auth,
            env,
            cwd,
            command,
        } => {
            let servers = if let Some(mut text) = json {
                if text == "-" {
                    use std::io::Read as _;
                    text.clear();
                    std::io::stdin().read_to_string(&mut text)?;
                }
                profile::parse_servers(&text).map_err(anyhow::Error::msg)?
            } else {
                let name = name.ok_or_else(|| anyhow::anyhow!("name the MCP server"))?;
                let server = if let Some(url) = url {
                    let headers = headers(header)?;
                    let websocket = url.starts_with("ws://") || url.starts_with("wss://");
                    let oauth = (client_id.is_some() || scope.is_some() || callback_port.is_some()).then_some(OAuth {
                        client_id,
                        client_secret,
                        scope,
                        callback_port,
                    });
                    let variables = url.contains("${") || headers.values().any(|value| value.contains("${"));
                    if bridge || sse || websocket || headers_helper.is_some() || oauth.is_some() || variables {
                        let transport = if websocket {
                            Transport::WebSocket
                        } else if sse {
                            Transport::Sse
                        } else {
                            Transport::Http
                        };
                        Server::Bridge(BridgeMcp { url, transport, headers, headers_helper, oauth })
                    } else {
                        Server::Remote(RemoteMcp { url, sse, headers })
                    }
                } else {
                    let (program, args) =
                        command.split_first().ok_or_else(|| anyhow::anyhow!("give --url or -- PROGRAM ARGUMENTS"))?;
                    Server::Command(CommandMcp { command: program.clone(), args: args.to_vec(), env: pairs(env)?, cwd })
                };
                vec![(name, server)]
            };
            for (name, server) in servers {
                let kept =
                    ask(McpCall::Keep { name: name.clone(), server, machine: on.clone(), keeping: keep_secrets })?;
                let authorize = matches!(kept, McpReply::Kept { authorize: true, .. });
                show(kept)?;
                if authorize && !no_auth {
                    crate::mcp_auth::run(&ask, name, None, None)?;
                }
            }
        }
        McpCommand::Import { on, select, as_name } => {
            if as_name.is_some() && select.len() != 1 {
                anyhow::bail!("--as-name names one server: select one");
            }
            let McpReply::Candidates { machine, servers } = ask(McpCall::Candidates { machine: on.clone() })? else {
                anyhow::bail!("the machine did not list import candidates");
            };
            if select.is_empty() {
                for (index, server) in servers.iter().enumerate() {
                    println!(
                        "{}: {} on {} ({:?}, {})",
                        index + 1,
                        server.name,
                        machine,
                        server.source,
                        match server.kind {
                            ImportKind::Command => "command",
                            ImportKind::Remote => "URL",
                        }
                    );
                }
            } else {
                let McpReply::Listed { servers: listed } = ask(McpCall::List)? else {
                    anyhow::bail!("the node did not list MCP servers");
                };
                let mut names: std::collections::BTreeSet<_> = listed.into_iter().map(|s| s.name).collect();
                for index in select {
                    let found = servers
                        .get(index.wrapping_sub(1))
                        .ok_or_else(|| anyhow::anyhow!("no import candidate {index}"))?;
                    let name = match &as_name {
                        Some(name) => name.clone(),
                        None => profile::free_name(&found.name, machine.as_str(), |name| names.contains(name)),
                    };
                    names.insert(name.clone());
                    show(ask(McpCall::Import {
                        machine: Written { name: machine.clone(), hub: on.as_ref().and_then(|m| m.hub.clone()) },
                        source: found.source.clone(),
                        name: found.name.clone(),
                        as_name: name,
                    })?)?;
                }
            }
        }
    }
    Ok(())
}
fn show(reply: McpReply) -> anyhow::Result<()> {
    match reply {
        McpReply::Listed { servers } => {
            if servers.is_empty() {
                println!("no MCP servers");
            }
            for server in servers {
                match server.server {
                    ListedServer::Remote(remote) => {
                        println!("{}: URL{}", server.name, if remote.sse { " (SSE; unavailable in Codex)" } else { "" })
                    }
                    ListedServer::Command { machine, state, bridge } => {
                        let stands = match state {
                            CommandState::Kept => match bridge.as_ref().map(|said| said.auth) {
                                Some(AuthState::Authorized) => "authorized".into(),
                                Some(AuthState::Authorizing) => "authorization begun, waiting for the browser".into(),
                                Some(AuthState::Needed) => {
                                    format!("to be authorized: fastctx mcp auth {}", server.name)
                                }
                                Some(AuthState::None) | None => "stored".into(),
                            },
                            CommandState::Offline => "offline".into(),
                            CommandState::Missing => "command missing; add it again".into(),
                            CommandState::Older => "upgrade this machine".into(),
                            CommandState::Failed { problem } => problem,
                        };
                        match bridge {
                            Some(said) => println!(
                                "{}: {} ({}) through {} — {}",
                                server.name,
                                said.url,
                                said.transport.word(),
                                machine,
                                stands
                            ),
                            None => println!("{}: {} — {}", server.name, machine, stands),
                        }
                    }
                    ListedServer::Unknown => println!("{}: upgrade Fastctx to read this kind", server.name),
                }
            }
        }
        McpReply::Kept { name, version, .. } => println!("{name}: stored at profile version {version}"),
        McpReply::Authorizing { url, .. } => println!("{url}"),
        McpReply::Authorized { name } => println!("{name} is authorized"),
        McpReply::Removed { version } => println!("removed at profile version {version}"),
        McpReply::Tested(tested) => {
            for tool in tested.tools {
                println!("{tool}");
            }
            if let Some(problem) = tested.problem {
                if let Some(log) = tested.log {
                    eprintln!("{log}");
                }
                anyhow::bail!("{problem}");
            }
            println!("MCP initialized and listed its tools");
        }
        McpReply::Found { .. } | McpReply::Candidates { .. } => anyhow::bail!("unexpected import answer"),
    }
    Ok(())
}
