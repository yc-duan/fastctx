//! The account-editable collaboration guidance and fixed World tool text.

pub const GOAL_RUNTIME_REQUIRED: &str = "The colleague goal runtime is not connected.";
/// Why a computer in no network asks for no colleague: where goals are
/// offered, a colleague works toward one, kept with an account on its hub.
pub fn needs_network(goals: bool) -> &'static str {
    if goals {
        "Colleagues need this computer to be in a network, where their goals are kept."
    } else {
        "Colleagues need this computer to be in a network."
    }
}
pub const NOT_YOUR_COLLEAGUE: &str = "A conversation stops only colleagues it asked for.";
pub const NO_NESTING: &str = "Colleagues do not ask for colleagues.";
pub const TREE_HUB_OLD: &str = "Update the hub to read collaboration trees.";
pub const STOP_HELP: &str = "Stop a job or a colleague's current turn.";
pub const STOP_IDS: &str = "Job or colleague ids from `fastctx w`; append @machine to select its machine.";

pub fn stopped(address: &crate::Address, stopped: bool) -> String {
    let how = if stopped { "stopped" } else { "already idle" };
    format!("=== stop {} on {} ({how}) ===", address.resident, address.machine)
}

pub const DEFAULT_PROMPT: &str = r#"A colleague is GPT, run by Codex. Use this preset for review, research, isolated experiments or a separate draft. Give it the question, relevant constraints and the evidence you need. Design, changes to shared work and final verification stay with you."#;

/// What asking is, whatever the callee is asked for: what each one does is
/// said under its name (`crate::collab_presets`). `agents` run the callees
/// below, as the node names each; where one is not Codex, the opening names
/// those among them and each callee says which runs it (`runs_it`).
pub fn ask_description(agents: &[Option<&str>]) -> String {
    if !any_host(agents) {
        return format!("{ASK_OPENING}{ASK_DESCRIPTION}");
    }
    let named: Vec<&str> = RUNNERS
        .iter()
        .filter(|(agent, _)| agents.iter().any(|one| one.unwrap_or("codex") == *agent))
        .map(|(_, named)| *named)
        .collect();
    let named = match named.split_last() {
        Some((last, [])) => format!(", {last}"),
        Some((last, rest)) => format!(", {} or {last}", rest.join(", ")),
        None => String::new(),
    };
    format!(
        "Ask a colleague to take a piece of work: an agent that does it on its own while you carry on{named}, as each callee below says.{ASK_DESCRIPTION}"
    )
}

/// Whether a callee is run by an agent other than Codex: a callee from a
/// node that names none is Codex's.
pub fn any_host(agents: &[Option<&str>]) -> bool {
    agents.iter().any(|agent| agent.is_some_and(|agent| agent != "codex"))
}

/// The agents that run callees, in the order the opening names them.
const RUNNERS: [(&str, &str); 3] = [
    ("codex", "GPT run by Codex"),
    ("claude", "Claude run by Claude Code"),
    ("antigravity", "Gemini run by Antigravity"),
];

/// How the description begins where every callee is Codex's.
pub const ASK_OPENING: &str =
    "Ask a colleague to take a piece of work: a GPT agent, run by Codex, that does it on its own while you carry on.";

/// The rest of the description, after its opening.
pub const ASK_DESCRIPTION: &str = r#" The call returns a conversation ID. Include the task, machines, paths and expected result. The new conversation has no copy of this chat. Leave credentials out of the request.

Work continues across turns. Reports and the final answer arrive automatically and can wake this conversation. Use `message_colleague` for follow-ups, `fastctx w ID` for status, `fastctx plan ID` for the plan and `fastctx stop ID` to stop its current turn."#;

/// The line `ASK_DESCRIPTION` gains when a callee below has a limit, or all
/// of them together do.
pub const ASK_LIMITS: &str = "- At capacity the request queues and the call says so.";

/// What `ASK_LIMITS` goes on to say of the callees together.
pub fn ask_limit_in_all(most: u32) -> String {
    format!(" All of them together work on at most {most} of your requests at once.")
}

/// A colleague's message_colleague: to the agent that asked it.
pub const MESSAGE_ASKER_DESCRIPTION: &str = "Send a time-sensitive question or correction to the requesting conversation. This wakes it immediately. Its reply arrives at a tool boundary. The final answer is delivered automatically.";

/// A colleague names someone else in message_colleague.
pub fn only_asker(asker: &crate::ResidentId) -> String {
    format!("A colleague messages only the agent that asked it, {asker}.")
}

/// What a colleague's message_colleague answers once its words are kept for
/// the agent that asked it.
pub fn told_asker(asker: &crate::ResidentId) -> String {
    format!(
        "=== message to {asker} (sent) ===\nIt reaches it now; an answer, if one comes, reaches you at your next tool call."
    )
}

/// message_colleague's description.
pub const MESSAGE_DESCRIPTION: &str = "Send a follow-up to a conversation by ID. It arrives at a tool boundary or starts a new turn. If the machine is offline it waits for reconnection. The reply comes back automatically.";

/// What the asker is told of a colleague it started: where it lives, when
/// that is not where the asker does, and how many wait ahead of it when it
/// waits for room.
pub fn started(id: &crate::ResidentId, elsewhere: Option<&crate::MachineName>, waiting: Option<u32>) -> String {
    let on = elsewhere.map(|machine| format!(" on {machine}")).unwrap_or_default();
    match waiting {
        None => {
            format!("=== colleague {id}{on} (started) ===\nThe answer returns automatically. Status: fastctx w {id}")
        }
        Some(ahead) => format!(
            "=== colleague {id}{on} (waiting, {ahead} ahead) ===\nIt starts when a slot opens. Status: fastctx w {id}"
        ),
    }
}

pub const TREE_ACCOUNT: &str = "no account may read this conversation's collaboration tree";
pub const TREE_CAPABILITIES: &str = "the conversation's machine did not return its capabilities";
pub const TREE_MACHINE_OLD: &str = "update the conversation's machine to read its collaboration tree";
/// A node, or a conversation's machine, from before collaboration watches:
/// whoever asked reads the tree again a moment after each read instead.
pub const WATCH_NODE_OLD: &str = "this node cannot follow a collaboration";
pub const WATCH_MACHINE_OLD: &str = "the conversation's machine cannot follow its collaboration";
pub const WATCH_ENDED: &str = "the watch of the collaboration ended";
pub const TREE_UNANSWERED: &str = "the conversation's machine did not return its collaboration tree";
pub const TREE_INVISIBLE: &str = "the conversation is not visible to this account";
pub const TREE_DEADLINE: &str = "the collaboration query deadline was reached";
pub const GOAL_DEADLINE: &str = "the goal state was not read before the query deadline";
pub const NATIVE_CYCLE: &str = "the host reported a cycle in agent parents";
pub const NATIVE_DEADLINE: &str = "reading native agents exceeded the query deadline";
pub const NATIVE_HISTORY_DEADLINE: &str = "its history was not read before the query deadline";
pub const STOP_IDENTIFY: &str = "the colleague's machine did not identify it";
pub const STOP_UNANSWERED: &str = "the colleague's machine did not answer the stop";

pub fn recorded_colleague(error: impl std::fmt::Display) -> String {
    format!("invalid recorded colleague: {error}")
}

/// A machine of an earlier release would start a colleague without a goal.
pub fn colleague_host_old(machine: impl std::fmt::Display) -> String {
    format!("update {machine} to ask a colleague there")
}

/// A machine of an earlier release would start the callee `name`, a scout,
/// an account's own preset or one in a Claude Code login, as a reviewer in
/// Codex.
pub fn preset_host_old(machine: impl std::fmt::Display, name: &str) -> String {
    format!("update {machine} to ask {name} there: the Fastctx on it starts every colleague as a reviewer, in Codex")
}

/// Which agent runs a callee, under its name where a callee is not Codex's;
/// nothing for an agent this release does not know.
pub fn runs_it(agent: Option<&str>) -> &'static str {
    match agent {
        None | Some("codex") => "It is GPT, run by Codex. ",
        Some("claude") => "It is Claude, run by Claude Code. ",
        Some("antigravity") => "It is Gemini, run by Antigravity. ",
        Some(_) => "",
    }
}

pub fn goal_failed(id: &crate::ResidentId, failure: impl std::fmt::Display) -> String {
    format!("colleague {id} was created, but its goal could not be opened: {failure}")
}

pub fn first_request_failed(id: &crate::ResidentId, error: impl std::fmt::Display) -> String {
    format!("colleague {id} exists, but keeping its first request failed: {error}")
}
