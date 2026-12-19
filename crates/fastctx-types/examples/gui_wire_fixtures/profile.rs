use fastctx_types::mcp_bridge::{AuthState, BridgeMcp, BridgeSaid, OAuth, OAuthSaid, Transport};
use fastctx_types::{Call, Reply, mcp::*, profile::*};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct Fixtures {
    calls: Vec<Call>,
    replies: Vec<Reply>,
}

pub fn fixtures() -> Fixtures {
    let remote = RemoteMcp {
        url: "https://mcp.example.org/tools".into(),
        sse: false,
        headers: BTreeMap::from([("Authorization".into(), "Bearer fixture".into())]),
    };
    let command = CommandMcp {
        command: "python".into(),
        args: vec!["-m".into(), "example_mcp".into()],
        env: BTreeMap::from([("PYTHONUTF8".into(), "1".into())]),
        cwd: None,
    };
    let profile = Profile {
        version: 4,
        memory: false,
        layer: Some(fastctx_types::layers::Layer::Workbench),
        subagents: None,
        antigravity: Some(serde_json::json!({"mode":"plan"}).as_object().unwrap().clone()),
        prompt: "Use concise answers.".into(),
        prompts: Some(Prompts { claude: Some("Answer in English.".into()), codex: None }),
        claude: serde_json::json!({"language":"English"}).as_object().unwrap().clone(),
        codex: serde_json::json!({"model_verbosity":"low"}).as_object().unwrap().clone(),
        servers: BTreeMap::from([
            ("docs".into(), Entry::Remote(remote.clone())),
            ("editor".into(), Entry::Command { machine: "laptop".parse().unwrap() }),
        ]),
    };
    let calls = vec![
        Call::ProfileRead { hub: None, account: None },
        Call::ProfileWrite {
            hub: Some("home".parse().unwrap()),
            account: Some("ada".parse().unwrap()),
            profile: profile.clone(),
        },
        Call::Mcp {
            hub: None,
            account: None,
            mcp: McpCall::Keep {
                name: "editor".into(),
                machine: Some("laptop".parse().unwrap()),
                server: Server::Command(command),
                keeping: false,
            },
        },
        Call::Mcp {
            hub: None,
            account: None,
            mcp: McpCall::Keep {
                name: "tracker".into(),
                keeping: true,
                machine: Some("laptop".parse().unwrap()),
                server: Server::Bridge(BridgeMcp {
                    url: "https://mcp.example.org/oauth".into(),
                    transport: Transport::Sse,
                    headers: BTreeMap::from([("X-Api-Key".into(), "${TRACKER_KEY}".into())]),
                    headers_helper: Some("print-headers".into()),
                    oauth: Some(OAuth {
                        client_id: Some("fastctx-fixture".into()),
                        client_secret: Some("fixture-secret".into()),
                        scope: Some("read".into()),
                        callback_port: Some(39190),
                    }),
                }),
            },
        },
        Call::Mcp {
            hub: None,
            account: None,
            mcp: McpCall::Authorize {
                name: "tracker".into(),
                callback: Some("http://127.0.0.1:39190/callback?code=fixture&state=fixture".into()),
            },
        },
    ];
    let listed = vec![
        Listed { name: "docs".into(), server: ListedServer::Remote(remote) },
        Listed {
            name: "editor".into(),
            server: ListedServer::Command {
                machine: "laptop".parse().unwrap(),
                state: CommandState::Kept,
                bridge: None,
            },
        },
        Listed {
            name: "tracker".into(),
            server: ListedServer::Command {
                machine: "laptop".parse().unwrap(),
                state: CommandState::Kept,
                bridge: Some(BridgeSaid {
                    url: "https://mcp.example.org/oauth".into(),
                    transport: Transport::WebSocket,
                    headers: vec!["X-Api-Key".into()],
                    helper: true,
                    auth: AuthState::Needed,
                    oauth: Some(OAuthSaid {
                        client_id: Some("fastctx-fixture".into()),
                        scope: Some("read".into()),
                        callback_port: Some(39190),
                        secret: true,
                    }),
                }),
            },
        },
    ];
    let replies = vec![
        Reply::Profile(Box::new(ProfileView {
            hub: "home".parse().unwrap(),
            account: "ada".parse().unwrap(),
            profile,
            kept: true,
            families: true,
            antigravity_preferences: true,
        })),
        Reply::ProfileWritten { version: 5 },
        Reply::Mcp { result: McpReply::Listed { servers: listed } },
        Reply::Mcp { result: McpReply::Tested(Tested { tools: vec!["scene".into()], problem: None, log: None }) },
        Reply::Mcp { result: McpReply::Kept { name: "tracker".into(), version: 6, authorize: true } },
        Reply::Mcp {
            result: McpReply::Authorizing {
                name: "tracker".into(),
                machine: "laptop".parse().unwrap(),
                url: "https://auth.example.org/authorize?client_id=fastctx-fixture".into(),
                redirect: "http://127.0.0.1:39190/callback".into(),
            },
        },
        Reply::Mcp { result: McpReply::Authorized { name: "tracker".into() } },
        Reply::Mcp {
            result: McpReply::Found {
                machine: "laptop".parse().unwrap(),
                servers: vec![
                    Found { source: Source::Cursor, name: "editor".into(), server: FoundServer::Command },
                    Found {
                        source: Source::Codex { home: "C:/Users/ada/.codex".into() },
                        name: "notes".into(),
                        server: FoundServer::Command,
                    },
                    Found {
                        source: Source::ClaudePlugin { home: "C:/Users/ada/.claude".into(), plugin: "design".into() },
                        name: "figma".into(),
                        server: FoundServer::Command,
                    },
                ],
            },
        },
    ];
    Fixtures { calls, replies }
}
