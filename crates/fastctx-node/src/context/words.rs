//! Model-facing context wording, kept together for editorial changes.

use fastctx_types::ResidentId;

pub(super) fn changed(name: &str, by: &str) -> String {
    format!("{by} changed the {name} context; this replaces the previous version.")
}

pub(super) fn restored(name: &str) -> String {
    format!("The current {name} context replaces the version in your opening instructions.")
}

pub(super) fn removed(name: &str) -> String {
    format!("The {name} context is now empty; the earlier version no longer applies.")
}

pub(super) fn truncated(shown: usize, total: usize) -> String {
    format!("\n[Context truncated: the first {shown} of {total} UTF-8 bytes are shown.]")
}

pub(super) fn fork(id: &ResidentId) -> String {
    heading(
        "conversation",
        &format!(
            "This fork is Fastctx conversation {id}. Your final message goes to the user. Earlier conversation IDs and delivery instructions belong to the source conversation."
        ),
    )
}

pub(super) fn heading(name: &str, text: &str) -> String {
    format!("=== {name} ===\n{text}")
}

pub(super) const PLAN_UNAVAILABLE: &str = "The plan is unavailable.";

/// Why this turn has no plan file, when its working computer or the hub
/// cannot keep one, or it could not be prepared.
pub(super) const PLAN_OLD_COMPUTER: &str = "The computer this conversation works from runs an older Fastctx that cannot keep the plan file, so there is no plan file to edit until it is updated.";
pub(super) const PLAN_OLD_HUB: &str =
    "The account's hub runs an older Fastctx, so there is no plan file to edit until it is updated.";
pub(super) const PLAN_NOT_PREPARED: &str =
    "The plan file could not be prepared, so there is no plan file to edit this turn.";

/// How a conversation keeps its plan (`world-plan.md`, 交给模型的那段说明):
/// the Markdown file at `path` on `machine`. `asker` is the conversation
/// that asked a colleague, which reads the colleague's plan.
pub(super) fn plan_guide(
    path: &str,
    machine: &str,
    replicated: bool,
    asker: Option<&ResidentId>,
    history: bool,
) -> String {
    let kept = if replicated {
        "The user sees it beside the conversation and can edit it from any synced device."
    } else {
        "The user can read and edit it beside the conversation."
    };
    let handoff = asker.map_or_else(String::new, |asker| {
        format!(
            "\nFor the wider task, `fastctx plan {asker}` shows the plan of {asker}, the conversation that asked you."
        )
    });
    let lasting = if history { " Keep lasting project knowledge in the history." } else { "" };
    format!(
        r#"YOUR PLAN

Your plan is the Markdown file {path} on {machine}. {kept}{handoff}

For substantial work, write the plan before starting. Skip quick questions and small fixes. Read the file before editing. Use `edit` for changes or `write` to replace the version you last viewed. Each save creates a version.

Keep it in the user's language, ready to resume after a break or context compaction. Lead with the objective, current state and next step. Respect the requested order, otherwise put dependencies and risks first. For open work, include where to start and how to tell it is done. Keep decisions, evidence and results needed to continue.{lasting}

Revise in place when progress or a decision changes the plan. Command logs stay in the conversation. A job ID such as j-k3x9a2 shows live status in the panel.

Use Markdown headings, checklists and tables as needed. Optional fenced blocks:
- `flow`: A -> B -> C, A -> B: label, A --> B for a possible path.
- `timeline`: one event per line, 10-23 08:00 | event | detail.
- `tree`: indent children under parents, item | note.
- `ask`: a question for the user, then * recommended option and - other options on separate lines. Replace it with the decision when answered.
- `note warn`, `note info` or `note ok`: a short callout."#
    )
}

pub(super) const USER: &str = "The user";
pub(super) const UNKNOWN: &str = "unknown conversation";
pub(super) const UNAVAILABLE: &str = "the conversation is unavailable";
pub(super) const INVALID_NAME: &str = "invalid context block name";
pub(super) const TOO_MANY: &str = "a conversation can keep at most twelve context blocks";
pub(crate) const REVISION_EXHAUSTED: &str = "context revision exhausted";
pub(super) const EPOCH_EXHAUSTED: &str = "context epoch exhausted";
pub(crate) const CODEX_PENDING: &str = "Codex has not made this thread's persisted context available";
pub(crate) fn codex_read(error: impl std::fmt::Display) -> String {
    format!("reading Codex compactions: {error}")
}
