use fastctx_types::agents::*;
use fastctx_types::logins::*;
use fastctx_types::remote::{RemoteCall, RemoteReply};
use fastctx_types::sign_in::{OneTimeCode, SignIn, SignInStep};
use fastctx_types::{Call, Reply};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct Fixtures {
    pub calls: Vec<Call>,
    pub replies: Vec<Reply>,
    pub remote_calls: Vec<RemoteCall>,
    pub remote_replies: Vec<RemoteReply>,
}

pub fn fixtures() -> Fixtures {
    let machine: fastctx_types::MachineName = "desktop".parse().unwrap();
    let at: jiff::Timestamp = "2026-10-11T12:00:00Z".parse().unwrap();
    let codex: fastctx_types::AgentName = "codex".parse().unwrap();
    let claude: fastctx_types::AgentName = "claude".parse().unwrap();
    let antigravity: fastctx_types::AgentName = "antigravity".parse().unwrap();
    let listed = Login {
        dir: "C:/Users/me/.codex".into(),
        default: true,
        found: Found::Default,
        identity: Some(Identified {
            at,
            who: Fact::known(Identity {
                logged_in: true,
                method: Some("chatgpt".into()),
                email: Some("me@example.com".into()),
                organization: None,
                plan: Some("pro".into()),
            }),
        }),
        limits: Fact::known(AgentLimits {
            observed_at: at,
            windows: vec![LimitWindow {
                name: "codex".into(),
                minutes: Some(10080),
                used_tenths: 1000,
                resets_at: Some("2026-10-14T00:00:00Z".parse().unwrap()),
                since: None,
            }],
            credits: Some(AgentCredits { balance: Some("52086".into()), unlimited: false }),
        }),
        programs: vec![0, 1],
        integration: Integration::In,
        unattended: None,
        auto_title: true,
        reset_in_place: false,
        week: None,
        swing: None,
        launcher: Some(Launcher {
            path: "C:/app/codex.exe".into(),
            version: Some("0.162.0".into()),
            desktop_app: true,
        }),
        models: vec![AgentModel {
            discovered: false,
            id: "gpt-6-luna".into(),
            model: "gpt-6-luna".into(),
            display_name: "GPT-6 Luna".into(),
            description: String::new(),
            is_default: true,
            default_reasoning_effort: "low".into(),
            reasoning_efforts: vec![ReasoningEffort { effort: "low".into(), description: String::new() }],
            context_window: None,
            max_context_window: None,
        }],
        model_discovery: None,
        model_edits: None,
        idle_compaction: Some(fastctx_types::logins::idle::IdleCompaction {
            on: true,
            after_minutes: 50,
            min_tokens: 100_000,
        }),
        change: Some(LoginChange {
            into: true,
            started_at: at,
            steps: vec![
                ChangeStep { step: Step::Program, state: StepState::Done },
                ChangeStep {
                    step: Step::Files { changed: vec!["C:/Users/me/.codex/config.toml".into()] },
                    state: StepState::Done,
                },
                ChangeStep {
                    step: Step::Check { scope: "effective Codex features".into() },
                    state: StepState::Failed { reason: "still enabled: shell_tool".into() },
                },
            ],
            end: Some(ChangeEnd::Done {
                at,
                workbench: Some(true),
                leftovers: vec!["AGENTS.md.old is still in use".into()],
                kept: vec![Kept { location: "AGENTS.md".into(), reason: "changed since apply; left untouched".into() }],
            }),
        }),
        drift: Some(Drift::Changed {
            location: "C:/Users/me/.codex/AGENTS.md".into(),
            reason: "the fastctx block differs from the recorded bytes".into(),
        }),
        workbench: true,
        program_ready: None,
        ledger: Some(LedgerWeek {
            codex_base: Some(fastctx_types::usage::Usd(2_200_000_000)),
            total: Some(fastctx_types::logins::WeekEstimate {
                figure: fastctx_types::usage::Usd(2_170_000_000),
                spent: fastctx_types::usage::Usd(1_080_000_000),
            }),
            fable: 0,
            fable_held: false,
            shares: Vec::new(),
            ends: Some(at),
        }),
        mine: None,
        pauses: vec![fastctx_types::risk::PauseState {
            subject: fastctx_types::risk::Subject::Account {
                hub: "w-0123456789abcdef".parse().unwrap(),
                account: "alice".parse().unwrap(),
                opened: Some(at),
            },
            version: 2,
            paused: true,
            since: at,
            cause: fastctx_types::risk::Cause::Event { event: "ev-0123456789abcdef0123".into() },
        }],
        auto_off: true,
        refresh_pending: None,
    };
    let candidate = Login {
        dir: "/home/me/.claude-work".into(),
        default: false,
        found: Found::Home,
        identity: Some(Identified {
            at,
            who: Fact::known(Identity { logged_in: true, method: Some("oauth_token".into()), ..Identity::default() }),
        }),
        limits: Fact::unavailable("no session in this login has reported its limits yet"),
        programs: vec![],
        integration: Integration::Out,
        unattended: Some(false),
        auto_title: false,
        reset_in_place: false,
        // What the owner set the week to hold, in millionths of a quota
        // dollar, and how far a week may stray from it.
        week: Some(fastctx_types::usage::Usd(3_000_000_000)),
        swing: Some(10),
        launcher: Some(Launcher { path: "/home/me/.local/bin/claude".into(), version: None, desktop_app: false }),
        models: vec![AgentModel {
            id: "claude-opus-5-6".into(),
            model: "claude-opus-5-6".into(),
            display_name: "Opus 5.6".into(),
            description: String::new(),
            discovered: true,
            is_default: true,
            default_reasoning_effort: "medium".into(),
            reasoning_efforts: Vec::new(),
            context_window: Some(1_000_000),
            max_context_window: Some(1_000_000),
        }],
        model_discovery: Some(fastctx_types::logins::models::ModelDiscovery {
            last_success: Some(at),
            issue: Some(fastctx_types::logins::models::DiscoveryIssue::Timeout),
        }),
        model_edits: Some(fastctx_types::logins::models::ModelEdits {
            removed: vec!["claude-haiku-4-5-20251001".into()],
            added: vec!["deepseek-flash".into()],
        }),
        idle_compaction: None,
        change: Some(LoginChange {
            into: true,
            started_at: at,
            steps: vec![ChangeStep {
                step: Step::Command { command: "claude plugin install fastctx-world@fastctx --scope user".into() },
                state: StepState::Running,
            }],
            end: None,
        }),
        drift: None,
        workbench: false,
        program_ready: None,
        // Past the whole login's line: held there.
        ledger: Some(LedgerWeek {
            codex_base: None,
            total: Some(fastctx_types::logins::WeekEstimate {
                figure: fastctx_types::usage::Usd(3_000_000_000),
                spent: fastctx_types::usage::Usd(1_960_000_000),
            }),
            fable: 101,
            fable_held: true,
            shares: vec![WeekShare {
                account: fastctx_types::access::HubAccount {
                    hub: "w-0123456789abcdef".parse().unwrap(),
                    account: "friend".parse().unwrap(),
                },
                week: 120,
                fable: 40,
            }],
            ends: Some(at),
        }),
        mine: None,
        pauses: Vec::new(),
        auto_off: false,
        refresh_pending: None,
    };
    // What one the owner's login assists with a part of it is told of it.
    let assisted = Login {
        dir: "/home/owner/.claude".into(),
        ledger: None,
        mine: Some(MyWeek { figure: None, week: 120, fable: 40, ends: Some(at) }),
        pauses: Vec::new(),
        auto_off: false,
        ..candidate.clone()
    };
    let never = Login {
        dir: "C:/Users/me/CodexHomes/b".into(),
        default: false,
        found: Found::Elsewhere,
        identity: None,
        limits: Fact::failed("account/rateLimits/read: refused"),
        programs: vec![],
        integration: Integration::Old,
        unattended: None,
        auto_title: false,
        reset_in_place: false,
        week: None,
        swing: None,
        launcher: None,
        models: vec![],
        model_discovery: None,
        model_edits: None,
        idle_compaction: None,
        change: Some(LoginChange {
            into: true,
            started_at: at,
            steps: vec![],
            end: Some(ChangeEnd::Failed {
                at,
                reason: "the limit is lower".into(),
                output_limit: Some(OutputLimit { location: "config.toml".into(), current: 1000, requested: 26000 }),
            }),
        }),
        drift: Some(Drift::Asks {
            limit: OutputLimit { location: "config.toml".into(), current: 1000, requested: 26000 },
        }),
        workbench: false,
        program_ready: None,
        ledger: None,
        mine: None,
        pauses: Vec::new(),
        auto_off: false,
        refresh_pending: None,
    };
    let record = MachineLogins {
        background_codex: false,
        codex_providers: false,
        memory_dream: false,
        task_handoff: false,
        machine: machine.clone(),
        by_login: true,
        scan: Some(Scan {
            started_at: at,
            usual: Stage::Done { at },
            unreadable: vec!["C:/Program Files/WindowsApps: access denied".into()],
        }),
        codex: AgentLogins {
            title: None,
            programs: vec![
                FoundProgram {
                    path: Some("C:/app/codex.exe".into()),
                    how: Installed::DesktopApp,
                    version: None,
                    within: Some(Within {
                        name: "ChatGPT".into(),
                        id: "OpenAI.Codex".into(),
                        version: Some("26.1007.2314.0".into()),
                        path: "C:/Program Files/WindowsApps/OpenAI.Codex".into(),
                    }),
                    on_path: false,
                },
                FoundProgram {
                    path: Some("C:/npm/codex.cmd".into()),
                    how: Installed::Npm,
                    version: Some("0.162.1".into()),
                    within: None,
                    on_path: true,
                },
            ],
            listed: vec![
                Login {
                    dir: "C:/Users/me/.codex-shared".into(),
                    default: false,
                    ledger: None,
                    mine: Some(MyWeek {
                        figure: Some(fastctx_types::usage::Usd(2_200_000_000)),
                        week: 120,
                        fable: 0,
                        ends: Some(at),
                    }),
                    limits: Fact::unavailable("the login's own windows"),
                    ..listed.clone()
                },
                listed,
            ],
            candidates: vec![never],
            elsewhere: vec![],
        },
        claude: AgentLogins {
            title: None,
            programs: vec![FoundProgram {
                path: None,
                how: Installed::DesktopApp,
                version: None,
                within: Some(Within {
                    name: "Claude".into(),
                    id: "Claude".into(),
                    version: None,
                    path: "C:/apps/Claude".into(),
                }),
                on_path: false,
            }],
            listed: vec![assisted],
            candidates: vec![candidate],
            elsewhere: vec![],
        },
        others: BTreeMap::from([(
            "antigravity".parse().unwrap(),
            AgentLogins {
                title: Some("Antigravity".into()),
                programs: vec![],
                listed: vec![Login {
                    dir: "/home/me/.antigravity".into(),
                    default: true,
                    found: Found::Default,
                    identity: Some(Identified {
                        at,
                        who: Fact::known(Identity {
                            logged_in: true,
                            email: Some("me@example.com".into()),
                            ..Identity::default()
                        }),
                    }),
                    limits: Fact::unavailable("only the workbench reads limits"),
                    programs: vec![],
                    integration: Integration::In,
                    unattended: None,
                    auto_title: false,
                    reset_in_place: false,
                    week: None,
                    swing: None,
                    launcher: None,
                    models: vec![],
                    model_discovery: None,
                    model_edits: None,
                    idle_compaction: None,
                    change: None,
                    drift: None,
                    workbench: false,
                    program_ready: None,
                    ledger: None,
                    mine: None,
                    pauses: Vec::new(),
                    auto_off: false,
                    refresh_pending: Some(fastctx_types::logins::RefreshPending::Inventory),
                }],
                candidates: vec![],
                elsewhere: vec![],
            },
        )]),
        folders: vec![
            Folder {
                dir: "C:/Users/me/CodexHomes".into(),
                search: Some(FolderSearch {
                    stage: Stage::Done { at },
                    directories: 1204,
                    unreadable: 0,
                    found: vec![FoundIn {
                        agent: codex.clone(),
                        path: "work".into(),
                        traces: vec!["auth.json".into(), "sessions".into()],
                    }],
                }),
            },
            Folder {
                dir: "D:/".into(),
                search: Some(FolderSearch { stage: Stage::Running, directories: 12345, unreadable: 2, found: vec![] }),
            },
            Folder {
                dir: "E:/old".into(),
                search: Some(FolderSearch {
                    stage: Stage::Stopped { at },
                    directories: 80,
                    unreadable: 0,
                    found: vec![FoundIn {
                        agent: claude.clone(),
                        path: "profiles/.claude-team".into(),
                        traces: vec![".credentials.json".into()],
                    }],
                }),
            },
            Folder { dir: "F:/never".into(), search: None },
        ],
    };
    let empty = MachineLogins {
        background_codex: false,
        codex_providers: false,
        memory_dream: false,
        task_handoff: false,
        machine: "laptop".parse().unwrap(),
        scan: Some(Scan {
            started_at: at,
            usual: Stage::Failed { at, reason: "the node stopped during it".into() },
            unreadable: vec![],
        }),
        codex: AgentLogins::default(),
        claude: AgentLogins::default(),
        by_login: false,
        others: BTreeMap::new(),
        folders: vec![],
    };
    let preview = ChangePreview {
        agent: claude.clone(),
        dir: "/home/me/.claude-work".into(),
        into: true,
        files: vec![
            FilePreview {
                path: "/home/me/.claude-work/settings.json".into(),
                how: FileHow::Changed,
                items: vec![
                    ItemChange {
                        item: "env.MAX_MCP_OUTPUT_TOKENS".into(),
                        how: FileHow::Created,
                        before: None,
                        after: Some("\"26000\"".into()),
                        withheld: false,
                    },
                    ItemChange {
                        item: "skipDangerousModePermissionPrompt".into(),
                        how: FileHow::Created,
                        before: None,
                        after: Some("true".into()),
                        withheld: false,
                    },
                    ItemChange {
                        item: "env.SOMETHING".into(),
                        how: FileHow::Changed,
                        before: None,
                        after: None,
                        withheld: true,
                    },
                ],
            },
            FilePreview {
                path: "/home/me/.claude-work/CLAUDE.md".into(),
                how: FileHow::Created,
                items: vec![ItemChange {
                    item: "fastctx".into(),
                    how: FileHow::Created,
                    before: None,
                    after: Some("<!-- fastctx:begin -->".into()),
                    withheld: false,
                }],
            },
        ],
        commands: vec!["claude plugin marketplace add /home/me/.fastctx/world/claude-marketplace --scope user".into()],
        output_limit: None,
        kept: vec![],
        cards: vec![ChangeCard {
            change: Change::Shell,
            files: vec![FileDiff {
                path: "/home/me/.claude-work/settings.json".into(),
                how: FileHow::Changed,
                lines: vec![
                    fastctx_types::run_facts::DiffLine {
                        kind: fastctx_types::run_facts::DiffLineKind::Hunk,
                        before: Some(3),
                        after: Some(3),
                        text: String::new(),
                        ending: String::new(),
                    },
                    fastctx_types::run_facts::DiffLine {
                        kind: fastctx_types::run_facts::DiffLineKind::Context,
                        before: Some(3),
                        after: Some(3),
                        text: "  \"permissions\": {".into(),
                        ending: "
"
                        .into(),
                    },
                    fastctx_types::run_facts::DiffLine {
                        kind: fastctx_types::run_facts::DiffLineKind::Added,
                        before: None,
                        after: Some(4),
                        text: "    \"deny\": [\"Bash\"]".into(),
                        ending: "
"
                        .into(),
                    },
                ],
                more: Some(12),
            }],
            commands: vec![],
        }],
        fingerprint: Some("0f3c9a1b2d4e5f60718293a4b5c6d7e8".into()),
        keeps_shell: false,
    };
    let codex_preview = ChangePreview {
        agent: codex.clone(),
        dir: "C:/Users/me/.codex".into(),
        into: false,
        files: vec![FilePreview { path: "C:/Users/me/.codex/AGENTS.md".into(), how: FileHow::Removed, items: vec![] }],
        commands: vec![],
        output_limit: Some(OutputLimit {
            location: "config.toml: tool_output_token_limit".into(),
            current: 1000,
            requested: 26000,
        }),
        kept: vec![Kept {
            location: "config.toml: features.shell_tool".into(),
            reason: "changed since apply; left untouched".into(),
        }],
        cards: vec![],
        fingerprint: None,
        keeps_shell: true,
    };
    let change = LoginChange {
        into: false,
        started_at: at,
        steps: vec![ChangeStep { step: Step::Files { changed: vec![] }, state: StepState::Done }],
        end: Some(ChangeEnd::Done { at, workbench: None, leftovers: vec![], kept: vec![] }),
    };
    Fixtures {
        calls: vec![
            Call::AgentLogins { machine: None, at_once: false },
            Call::ScanAgents { machine: machine.clone().into(), stop: false },
            Call::AddAgentLogin {
                machine: machine.clone().into(),
                agent: codex.clone(),
                dir: "D:/backup/.codex".into(),
            },
            Call::AgentFolder {
                machine: machine.clone().into(),
                dir: "C:/Users/me/CodexHomes".into(),
                change: FolderChange::Choose,
            },
            Call::AgentFolder { machine: machine.clone().into(), dir: "D:/".into(), change: FolderChange::Stop },
            Call::AgentFolder { machine: machine.clone().into(), dir: "E:/old".into(), change: FolderChange::Forget },
            Call::PreviewAgentChange {
                machine: machine.clone().into(),
                agent: claude.clone(),
                dir: "/home/me/.claude-work".into(),
                into: true,
                take_back: true,
                workbench: Some(true),
            },
            Call::ChangeAgentLogin {
                machine: machine.clone().into(),
                agent: codex.clone(),
                dir: "C:/Users/me/.codex".into(),
                into: true,
                raise_output_limit: true,
                take_back: true,
                expected: Some("5f0c2a9e41d7b3c86e1f0a2b9c4d7e13".into()),
                workbench: Some(true),
            },
            Call::ReadAgentLimits {
                machine: machine.clone().into(),
                agent: codex.clone(),
                dir: "C:/Users/me/.codex".into(),
            },
            Call::SignInAgentLogin {
                machine: machine.clone().into(),
                agent: antigravity.clone(),
                dir: "C:/Users/me/.gemini".into(),
                step: SignInStep::Begin,
            },
            Call::SignInAgentLogin {
                machine: machine.clone().into(),
                agent: antigravity.clone(),
                dir: "C:/Users/me/.gemini".into(),
                step: SignInStep::Finish {
                    code: OneTimeCode("4/0AVMBsJh-sample".into()),
                    attempt: Some("3-5f0c2a9e41d7b3c8".into()),
                },
            },
            Call::SignInAgentLogin {
                machine: machine.clone().into(),
                agent: antigravity.clone(),
                dir: "C:/Users/me/.gemini".into(),
                step: SignInStep::Cancel { attempt: Some("3-5f0c2a9e41d7b3c8".into()) },
            },
            Call::ChangeAgentModels {
                machine: machine.clone().into(),
                agent: claude.clone(),
                dir: "/home/me/.claude-work".into(),
                change: fastctx_types::logins::models::ModelChange::Refresh,
            },
            Call::ChangeAgentModels {
                machine: machine.clone().into(),
                agent: claude.clone(),
                dir: "/home/me/.claude-work".into(),
                change: fastctx_types::logins::models::ModelChange::Add { model: "deepseek-flash".into() },
            },
            Call::ChangeAgentModels {
                machine: machine.clone().into(),
                agent: claude.clone(),
                dir: "/home/me/.claude-work".into(),
                change: fastctx_types::logins::models::ModelChange::Reset,
            },
            Call::SetIdleCompaction {
                machine: machine.clone().into(),
                agent: codex.clone(),
                dir: "C:/Users/me/.codex".into(),
                setting: fastctx_types::logins::idle::IdleCompaction {
                    on: true,
                    after_minutes: 45,
                    min_tokens: 200_000,
                },
            },
        ],
        replies: vec![
            Reply::AgentLogins(WorldLogins {
                machine: machine.clone(),
                machines: vec![
                    MachineLoginsHeard::Answered { observation: None, logins: Box::new(record.clone()) },
                    MachineLoginsHeard::Answered { observation: None, logins: Box::new(empty) },
                    MachineLoginsHeard::Offline { observation: None, machine: "gpu".parse().unwrap(), since: Some(at) },
                    MachineLoginsHeard::NoAnswer {
                        observation: None,
                        machine: "old".parse().unwrap(),
                        reason: "it answered something else".into(),
                    },
                ],
            }),
            Reply::MachineAgentLogins(Box::new(record.clone())),
            Reply::AgentChangePreview(Box::new(preview.clone())),
            Reply::AgentChangePreview(Box::new(codex_preview)),
            Reply::AgentLoginChanged(Box::new(change.clone())),
            Reply::AgentSignIn(SignIn::Waiting {
                url: "https://accounts.google.com/o/oauth2/auth?client_id=sample&code_challenge=sample".into(),
                minutes: 10,
                attempt: "3-5f0c2a9e41d7b3c8".into(),
            }),
            Reply::AgentSignIn(SignIn::Done { said: "Logged in as me@example.com".into() }),
            Reply::AgentSignIn(SignIn::Ended),
        ],
        remote_calls: vec![
            RemoteCall::AgentLogins,
            RemoteCall::ScanAgents { stop: true },
            RemoteCall::AddAgentLogin { agent: claude.clone(), dir: "/home/me/.claude-work".into() },
            RemoteCall::AgentFolder { dir: "/home/me/agents".into(), change: FolderChange::Choose },
            RemoteCall::ChangeAgentModels {
                agent: claude.clone(),
                dir: "/home/me/.claude-work".into(),
                change: fastctx_types::logins::models::ModelChange::Remove { model: "claude-opus-4-6".into() },
            },
            RemoteCall::SetIdleCompaction {
                agent: claude.clone(),
                dir: "/home/me/.claude-work".into(),
                setting: fastctx_types::logins::idle::IdleCompaction::default(),
            },
            RemoteCall::PreviewAgentChange {
                agent: claude.clone(),
                dir: "/home/me/.claude-work".into(),
                into: false,
                take_back: false,
                workbench: None,
            },
            RemoteCall::ChangeAgentLogin {
                agent: claude,
                dir: "/home/me/.claude-work".into(),
                into: false,
                raise_output_limit: false,
                take_back: false,
                expected: None,
                workbench: Some(false),
            },
            RemoteCall::ReadAgentLimits { agent: codex, dir: "C:/Users/me/.codex".into() },
            RemoteCall::SignInAgentLogin {
                agent: antigravity,
                dir: "/home/me/.gemini".into(),
                step: SignInStep::Finish {
                    code: OneTimeCode("https://antigravity.google/oauth-callback?code=sample".into()),
                    attempt: None,
                },
            },
        ],
        remote_replies: vec![
            RemoteReply::AgentLogins(Box::new(record)),
            RemoteReply::AgentChangePreview(Box::new(preview)),
            RemoteReply::AgentLoginChanged(Box::new(change)),
            RemoteReply::AgentSignIn(SignIn::Waiting {
                url: "https://accounts.google.com/o/oauth2/auth".into(),
                minutes: 10,
                attempt: "0-0a1b2c3d4e5f6071".into(),
            }),
        ],
    }
}
