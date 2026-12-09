//! What a conversation's host asks the user before it goes on
//! (`SessionChange::Request`): leave to run a command or change files, a
//! plan to approve, a form or a link an MCP server asks for. Read here as
//! the interface shows it, with the decisions it offers, and what the
//! user gave written as the answer the host's contract takes
//! (`Control::Answer`). Codex's app-server and Claude Code's hooks each
//! take their own shapes.
//!
//! The rules are those of the graphical interface
//! (`gui/src/conversation/asks.ts`), so the same request is answered the
//! same way from either.

pub mod form;
mod words;

use serde_json::{Map, Value, json};

use crate::words::Words;
pub use form::{Field, FieldKind};

/// Whose shape an answer takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Codex,
    Claude,
}

/// One thing the user can decide.
#[derive(Clone, Debug)]
pub struct Decision {
    /// What goes back as the decision, as the host wrote or takes it.
    pub value: Value,
    pub label: String,
    /// What is said once it was taken.
    pub settled: String,
    /// Whether it lets the agent go on with what it asked for.
    pub yes: bool,
}

/// A request as the interface shows it.
#[derive(Clone, Debug)]
pub enum Ask {
    Command {
        command: Option<String>,
        cwd: Option<String>,
        reason: Option<String>,
        /// Input for a program already running, not a new command.
        stdin: bool,
        /// The host and protocol it asks to connect to.
        network: Option<(String, String)>,
        decisions: Vec<Decision>,
    },
    Files {
        /// The item of the conversation that holds the changes.
        item: Option<String>,
        reason: Option<String>,
        grant_root: Option<String>,
        paths: Vec<String>,
        decisions: Vec<Decision>,
    },
    /// A tool of Claude's asking leave to run, other than a command or a
    /// change: its name and what it was given.
    Tool {
        tool: String,
        input: String,
        decisions: Vec<Decision>,
    },
    /// Claude's plan, handed over for leave to leave plan mode; `check`
    /// where it was asked through the tool check, which answers allow or
    /// deny with a reason.
    Plan {
        plan: String,
        path: Option<String>,
        decisions: Vec<Decision>,
        check: bool,
    },
    /// A form an MCP server asks for; no fields where its schema is not
    /// one that can be shown.
    Form {
        server: String,
        message: String,
        fields: Option<Vec<Field>>,
        host: Host,
    },
    Link {
        server: String,
        message: String,
        url: String,
        host: Host,
    },
    /// Shown, with nothing to answer it by.
    Cannot {
        what: String,
        detail: Option<String>,
    },
    /// Not for a person to answer: the node itself answers these.
    Hidden,
}

/// Whether a request is one a person answers.
fn for_people(request: &str) -> bool {
    !matches!(
        request,
        "account/chatgptAuthTokens/refresh" | "attestation/generate" | "item/tool/call" | "currentTime/read"
    )
}

fn object(value: Option<&Value>) -> Map<String, Value> {
    value.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// A string that says something; none for one that is empty or not there.
fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string)
}

/// Reads a request as it is shown.
pub fn read(request: &str, params: &Value, words: &Words) -> Ask {
    if !for_people(request) {
        return Ask::Hidden;
    }
    let p = object(Some(params));
    match request {
        "item/commandExecution/requestApproval" => {
            let network = object(p.get("networkApprovalContext"));
            Ask::Command {
                command: text(p.get("command")),
                cwd: text(p.get("cwd")),
                reason: text(p.get("reason")),
                stdin: p.get("kind").and_then(Value::as_str) == Some("writeStdin"),
                network: network
                    .get("host")
                    .and_then(Value::as_str)
                    .map(|host| (host.to_string(), text(network.get("protocol")).unwrap_or_default())),
                decisions: command_decisions(&p, words),
            }
        }
        "item/fileChange/requestApproval" => Ask::Files {
            item: text(p.get("itemId")),
            reason: text(p.get("reason")),
            grant_root: text(p.get("grantRoot")),
            paths: Vec::new(),
            decisions: ["accept", "acceptForSession", "decline", "cancel"]
                .iter()
                .filter_map(|value| simple(value, words))
                .collect(),
        },
        "execCommandApproval" => {
            let argv: Vec<&str> =
                p.get("command").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
            Ask::Command {
                command: Some(argv.join(" ")).filter(|command| !command.is_empty()),
                cwd: text(p.get("cwd")),
                reason: text(p.get("reason")),
                stdin: false,
                network: None,
                decisions: legacy_decisions(words),
            }
        }
        "applyPatchApproval" => Ask::Files {
            item: None,
            reason: text(p.get("reason")),
            grant_root: text(p.get("grantRoot")),
            paths: object(p.get("fileChanges")).keys().cloned().collect(),
            decisions: legacy_decisions(words),
        },
        "classic.PermissionRequest" => claude_permission(&p, words),
        "tool.check" => claude_check(&p, words),
        "Elicitation" => {
            let server = text(p.get("mcp_server_name")).unwrap_or_default();
            let message = text(p.get("message")).unwrap_or_default();
            if p.get("mode").and_then(Value::as_str) == Some("url") {
                Ask::Link { server, message, url: text(p.get("url")).unwrap_or_default(), host: Host::Claude }
            } else {
                Ask::Form { server, message, fields: form::fields(p.get("requested_schema")), host: Host::Claude }
            }
        }
        "mcpServer/elicitation/request" => {
            let server = text(p.get("serverName")).unwrap_or_default();
            let message = text(p.get("message")).unwrap_or_default();
            match p.get("mode").and_then(Value::as_str) {
                Some("form" | "openai/form" | "openaiForm") => {
                    Ask::Form { server, message, fields: form::fields(p.get("requestedSchema")), host: Host::Codex }
                }
                Some("url") => {
                    Ask::Link { server, message, url: text(p.get("url")).unwrap_or_default(), host: Host::Codex }
                }
                Some("openai/userVerification") => Ask::Cannot {
                    what: words.ask_verification().to_string(),
                    detail: text(p.get("description")).or_else(|| text(p.get("title"))),
                },
                _ => Ask::Cannot { what: words.ask_cannot(request), detail: None },
            }
        }
        "item/permissions/requestApproval" => {
            Ask::Cannot { what: words.ask_permissions().to_string(), detail: text(p.get("reason")) }
        }
        _ => Ask::Cannot { what: words.ask_cannot(request), detail: None },
    }
}

/// Whether a tool of Claude's changes the file its input names.
fn changes_file(tool: &str) -> bool {
    matches!(tool, "Edit" | "MultiEdit" | "Write" | "NotebookEdit")
}

/// Claude asking leave for a tool, as its hook asked before the tool check
/// did: beside allowing once, the permissions Claude itself proposes to
/// keep are offered, each said with where it would be kept.
fn claude_permission(p: &Map<String, Value>, words: &Words) -> Ask {
    let tool = text(p.get("tool_name")).unwrap_or_default();
    let input = object(p.get("tool_input"));
    let suggestions = p.get("permission_suggestions").and_then(Value::as_array).cloned().unwrap_or_default();
    if tool == "ExitPlanMode" {
        return claude_plan(&input, &suggestions, words);
    }
    let mut decisions = vec![Decision {
        value: json!({"behavior": "allow"}),
        label: words.ask_accept().to_string(),
        settled: words.ask_settled_accept().to_string(),
        yes: true,
    }];
    for suggestion in &suggestions {
        if let Some(label) = kept_as(suggestion, words) {
            decisions.push(Decision {
                value: json!({"behavior": "allow", "updatedPermissions": [suggestion]}),
                label,
                settled: words.ask_settled_rule().to_string(),
                yes: true,
            });
        }
    }
    decisions.push(Decision {
        value: json!({"behavior": "deny"}),
        label: words.ask_decline().to_string(),
        settled: words.ask_settled_decline().to_string(),
        yes: false,
    });
    decisions.push(Decision {
        value: json!({"behavior": "deny", "interrupt": true}),
        label: words.ask_cancel().to_string(),
        settled: words.ask_settled_cancel().to_string(),
        yes: false,
    });
    if tool == "Bash" {
        return Ask::Command {
            command: text(input.get("command")),
            cwd: text(p.get("cwd")),
            reason: text(input.get("description")),
            stdin: false,
            network: None,
            decisions,
        };
    }
    match text(input.get("file_path")).or_else(|| text(input.get("notebook_path"))) {
        Some(path) if changes_file(&tool) => {
            Ask::Files { item: None, reason: None, grant_root: None, paths: vec![path], decisions }
        }
        _ => Ask::Tool { tool, input: pretty(&input), decisions },
    }
}

/// Claude asking leave for a tool through the tool check: allow or deny,
/// with the reason Claude Code's own check gave. It offers no rule to
/// keep, as that check answers only for this call.
fn claude_check(p: &Map<String, Value>, words: &Words) -> Ask {
    let tool = text(p.get("tool")).unwrap_or_default();
    let input = object(p.get("input"));
    let why = text(object(p.get("verdict")).get("reason"));
    if tool == "ExitPlanMode" {
        return Ask::Plan {
            plan: text(input.get("plan")).unwrap_or_default(),
            path: text(input.get("planFilePath")),
            check: true,
            decisions: vec![
                Decision {
                    value: json!("allow"),
                    label: words.ask_plan_go().to_string(),
                    settled: words.ask_settled_plan_go().to_string(),
                    yes: true,
                },
                Decision {
                    value: json!("deny"),
                    label: words.ask_plan_keep().to_string(),
                    settled: words.ask_plan_keep().to_string(),
                    yes: false,
                },
            ],
        };
    }
    let decisions = vec![
        Decision {
            value: json!("allow"),
            label: words.ask_accept().to_string(),
            settled: words.ask_settled_accept().to_string(),
            yes: true,
        },
        Decision {
            value: json!("deny"),
            label: words.ask_decline().to_string(),
            settled: words.ask_settled_decline().to_string(),
            yes: false,
        },
    ];
    if tool == "Bash" {
        return Ask::Command {
            command: text(input.get("command")),
            cwd: None,
            reason: text(input.get("description")).or(why),
            stdin: false,
            network: None,
            decisions,
        };
    }
    match text(input.get("file_path")).or_else(|| text(input.get("notebook_path"))) {
        Some(path) if changes_file(&tool) => {
            Ask::Files { item: None, reason: why, grant_root: None, paths: vec![path], decisions }
        }
        _ => Ask::Tool { tool, input: pretty(&input), decisions },
    }
}

/// Claude's plan, asking leave to leave plan mode through its hook.
/// Allowing hands the tool's input back unchanged, as tools that wait on
/// the user take it; the modes Claude proposes for afterwards are offered
/// as it proposes them.
fn claude_plan(input: &Map<String, Value>, suggestions: &[Value], words: &Words) -> Ask {
    let mut decisions = vec![Decision {
        value: json!({"behavior": "allow", "updatedInput": input}),
        label: words.ask_plan_go().to_string(),
        settled: words.ask_settled_plan_go().to_string(),
        yes: true,
    }];
    for suggestion in suggestions {
        if let Some(kept) = kept_as(suggestion, words) {
            decisions.push(Decision {
                value: json!({"behavior": "allow", "updatedInput": input, "updatedPermissions": [suggestion]}),
                label: words.ask_plan_go_with(&kept),
                settled: words.ask_settled_plan_go().to_string(),
                yes: true,
            });
        }
    }
    decisions.push(Decision {
        value: json!({"behavior": "deny"}),
        label: words.ask_plan_keep().to_string(),
        settled: words.ask_plan_keep().to_string(),
        yes: false,
    });
    decisions.push(Decision {
        value: json!({"behavior": "deny", "interrupt": true}),
        label: words.ask_cancel().to_string(),
        settled: words.ask_settled_cancel().to_string(),
        yes: false,
    });
    Ask::Plan {
        plan: text(input.get("plan")).unwrap_or_default(),
        path: text(input.get("planFilePath")),
        decisions,
        check: false,
    }
}

/// A permission Claude proposes keeping, as the user reads it; none for a
/// kind that cannot be said plainly, which is then not offered.
fn kept_as(suggestion: &Value, words: &Words) -> Option<String> {
    let s = object(Some(suggestion));
    let place = words.ask_kept(&text(s.get("destination"))?)?;
    let rules: Vec<String> = s
        .get("rules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|rule| {
            let rule = object(Some(rule));
            let tool = text(rule.get("toolName")).unwrap_or_default();
            match text(rule.get("ruleContent")) {
                Some(content) => format!("{tool}({content})"),
                None => tool,
            }
        })
        .collect();
    let rules = rules.join(", ");
    let directories: Vec<&str> =
        s.get("directories").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let directories = directories.join(", ");
    match s.get("type").and_then(Value::as_str)? {
        "addRules" | "replaceRules" => {
            let behavior = s.get("behavior").and_then(Value::as_str)?;
            matches!(behavior, "allow" | "deny" | "ask").then(|| words.ask_rule(behavior, &rules, place))
        }
        "removeRules" => Some(words.ask_unrule(&rules, place)),
        "setMode" => text(s.get("mode")).map(|mode| words.ask_mode(&mode, place)),
        kind @ ("addDirectories" | "removeDirectories") => {
            (!directories.is_empty()).then(|| words.ask_directories(kind == "addDirectories", &directories, place))
        }
        _ => None,
    }
}

fn simple(value: &str, words: &Words) -> Option<Decision> {
    let (label, settled, yes) = match value {
        "accept" => (words.ask_accept(), words.ask_settled_accept(), true),
        "acceptForSession" => (words.ask_accept_session(), words.ask_settled_session(), true),
        "decline" => (words.ask_decline(), words.ask_settled_decline(), false),
        "cancel" => (words.ask_cancel(), words.ask_settled_cancel(), false),
        _ => return None,
    };
    Some(Decision { value: json!(value), label: label.to_string(), settled: settled.to_string(), yes })
}

/// The decisions a command approval offers: those the host lists, in its
/// order; where it lists none, those it accepts for that kind of request,
/// by the rule the node checks answers by.
fn command_decisions(p: &Map<String, Value>, words: &Words) -> Vec<Decision> {
    let listed = match p.get("availableDecisions").and_then(Value::as_array) {
        Some(listed) => listed.clone(),
        None => fallback_decisions(p),
    };
    listed
        .into_iter()
        .filter_map(|value| {
            if let Some(simple) = value.as_str().and_then(|value| simple(value, words)) {
                return Some(simple);
            }
            let shape = object(Some(&value));
            let execpolicy = object(shape.get("acceptWithExecpolicyAmendment"));
            if let Some(prefix) = execpolicy.get("execpolicy_amendment").and_then(Value::as_array) {
                let prefix: Vec<&str> = prefix.iter().filter_map(Value::as_str).collect();
                return Some(Decision {
                    value,
                    label: words.ask_accept_prefix(&prefix.join(" ")),
                    settled: words.ask_settled_rule().to_string(),
                    yes: true,
                });
            }
            let network = object(object(shape.get("applyNetworkPolicyAmendment")).get("network_policy_amendment"));
            let host = network.get("host").and_then(Value::as_str)?.to_string();
            let allow = network.get("action").and_then(Value::as_str) == Some("allow");
            Some(Decision {
                value,
                label: words.ask_network_rule(allow, &host),
                settled: words.ask_settled_rule().to_string(),
                yes: allow,
            })
        })
        .collect()
}

fn fallback_decisions(p: &Map<String, Value>) -> Vec<Value> {
    let there = |name: &str| p.get(name).is_some_and(|value| !value.is_null());
    let mut decisions = vec![json!("accept")];
    if there("networkApprovalContext") {
        decisions.push(json!("acceptForSession"));
        let allow = p
            .get("proposedNetworkPolicyAmendments")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|amendment| amendment.get("action").and_then(Value::as_str) == Some("allow"));
        if let Some(allow) = allow {
            decisions.push(json!({"applyNetworkPolicyAmendment": {"network_policy_amendment": allow}}));
        }
    } else if !there("additionalPermissions") && there("proposedExecpolicyAmendment") {
        decisions.push(json!({
            "acceptWithExecpolicyAmendment": {"execpolicy_amendment": p["proposedExecpolicyAmendment"]}
        }));
    }
    decisions.push(json!("cancel"));
    decisions
}

fn legacy_decisions(words: &Words) -> Vec<Decision> {
    let decision = |value: &str, label: &str, settled: &str, yes: bool| Decision {
        value: json!(value),
        label: label.to_string(),
        settled: settled.to_string(),
        yes,
    };
    vec![
        decision("approved", words.ask_accept(), words.ask_settled_accept(), true),
        decision("approved_for_session", words.ask_accept_session(), words.ask_settled_session(), true),
        decision("abort", words.ask_cancel(), words.ask_settled_cancel(), false),
    ]
}

fn pretty(input: &Map<String, Value>) -> String {
    serde_json::to_string_pretty(input).unwrap_or_default()
}

impl Ask {
    /// The decisions it offers, where it is answered by one.
    pub fn decisions(&self) -> &[Decision] {
        match self {
            Ask::Command { decisions, .. }
            | Ask::Files { decisions, .. }
            | Ask::Tool { decisions, .. }
            | Ask::Plan { decisions, .. } => decisions,
            _ => &[],
        }
    }

    /// The answer for the decision at `index`, and what is said once it is
    /// taken. `note` is what the user wants changed in a plan: it goes back
    /// with keeping it planning.
    pub fn decided(&self, index: usize, note: &str) -> Option<(Value, String)> {
        let decision = self.decisions().get(index)?;
        let note = note.trim();
        let answer = match self {
            // The tool check carries what the plan should change as its
            // reason.
            Ask::Plan { check: true, .. } if decision.value == "deny" && !note.is_empty() => {
                json!({"decision": "deny", "reason": note})
            }
            Ask::Plan { check: false, .. } => {
                let mut value = object(Some(&decision.value));
                let keeps =
                    value.get("behavior").and_then(Value::as_str) == Some("deny") && !value.contains_key("interrupt");
                if keeps && !note.is_empty() {
                    value.insert("message".into(), json!(note));
                }
                json!({"decision": value})
            }
            _ => json!({"decision": decision.value}),
        };
        Some((answer, decision.settled.clone()))
    }

    /// Whether the decision at `index` keeps a plan planning, which a note
    /// may go with.
    pub fn takes_note(&self, index: usize) -> bool {
        let Some(decision) = self.decisions().get(index) else { return false };
        match self {
            Ask::Plan { check: true, .. } => decision.value == "deny",
            Ask::Plan { check: false, .. } => {
                decision.value.get("behavior").and_then(Value::as_str) == Some("deny")
                    && decision.value.get("interrupt").is_none()
            }
            _ => false,
        }
    }
}

/// A form filled in, as its host takes it.
pub fn submitted(host: Host, content: Map<String, Value>, words: &Words) -> (Value, String) {
    let answer = match host {
        Host::Claude => json!({"action": "accept", "content": content}),
        Host::Codex => json!({"action": "accept", "content": content, "_meta": null}),
    };
    (answer, words.ask_settled_submitted().to_string())
}

/// A link opened, as its host takes it.
pub fn opened(host: Host, words: &Words) -> (Value, String) {
    let answer = match host {
        Host::Claude => json!({"action": "accept"}),
        Host::Codex => json!({"action": "accept", "content": null, "_meta": null}),
    };
    (answer, words.ask_settled_opened().to_string())
}

/// A form or a link turned down (`dismiss`: put aside without an answer).
pub fn refused(host: Host, dismiss: bool, words: &Words) -> (Value, String) {
    let action = if dismiss { "cancel" } else { "decline" };
    let answer = match host {
        Host::Claude => json!({"action": action}),
        Host::Codex => json!({"action": action, "content": null, "_meta": null}),
    };
    let settled = if dismiss { words.ask_settled_dismissed() } else { words.ask_settled_refused() };
    (answer, settled.to_string())
}
