//! Model-facing goal text, kept together for the shared editorial pass.

use fastctx_types::goals::{Author, Goal, Owner};

pub(crate) use fastctx_types::goals::words::*;

pub(crate) const NATIVE_CODEX: &str =
    "Goals are available only in conversations Fastctx started, or that the user brought into Fastctx.";
pub(crate) const REQUESTER_PAUSED: &str = "The requesting conversation paused the goal.";
/// Why a goal paused with the use of its conversation's login (`risk`): the
/// same for every conversation it holds, naming no one.
pub(crate) const USE_PAUSED: &str = "The use of this conversation's login is paused; the user takes the goal up \
     again once a holder of the machine lets the pause go.";
pub(crate) const REPORT_CHANGED: &str = "The goal conclusion differs from its immutable report identity.";
pub(crate) const REPORT_MISSING: &str = "The settled goal has no conclusion text.";
pub(crate) const STANDING_NEVER_COMPLETE: &str = "This goal stands and is never complete. Leave what will wake you and \
     stop, or mark it blocked if something you cannot get past stops you.";
pub(crate) const CHANGED: &str = "The goal changed; this replaces the previous goal in your context.";
pub(crate) const GOAL_IN_FORCE: &str =
    "This conversation already has a goal in force. Use `fastctx goal resume` to continue a paused or blocked goal.";
pub(crate) const COLLEAGUE_NO_GOAL: &str =
    "A colleague works toward no goal of its own; its turns end with its answer.";
const EDITED_BY_USER: &str =
    "The user changed the goal's words. The goal below replaces the earlier one; work to it from now on.";
const EDITED_BY_REQUESTER: &str = "The conversation that asked you changed the goal's words. The goal below replaces \
     the earlier one; work to it from now on.";

/// Why the goal block changed, told with it: new words for the goal from
/// the one who set it are a fact of their own, taking the old ones' place.
pub(crate) fn changed(goal: Option<&Goal>) -> &'static str {
    match goal.and_then(|goal| goal.decisions.last()) {
        Some(decision) if decision.kind == "edited" => match decision.by {
            Author::User { .. } => EDITED_BY_USER,
            Author::Resident { .. } => EDITED_BY_REQUESTER,
            Author::World => CHANGED,
        },
        _ => CHANGED,
    }
}

pub(crate) fn older_goal_waits(machine: &fastctx_types::MachineName) -> String {
    format!("{machine} is too old to report outstanding colleague goals")
}

pub(crate) fn goal_waiting(goal: &Goal, pending: bool) -> String {
    use fastctx_types::goals::runtime::Task;
    if pending {
        return "A local goal change is awaiting settlement.".into();
    }
    if goal.claim.is_some()
        || goal.runtime.pending.as_ref().is_some_and(|work| matches!(work.task, Task::Review { .. }))
    {
        return "The colleague's goal is awaiting review.".into();
    }
    if let Some(stop) = &goal.stop
        && let Some(at) = stop.resume_at
        && matches!(goal.runtime.pending.as_ref().map(|work| &work.task), Some(Task::Quota { .. }))
    {
        return format!("The colleague's goal is waiting for quota; resumption is scheduled for {at}.");
    }
    format!(
        "The colleague's goal is {}.",
        match goal.status {
            fastctx_types::goals::Status::Active => "active",
            fastctx_types::goals::Status::Complete => "complete",
            fastctx_types::goals::Status::Blocked => "blocked",
            fastctx_types::goals::Status::Paused => "paused",
        }
    )
}

pub(crate) fn goal_report_wait(summary: &str, received: bool) -> String {
    format!(
        "{summary} {}",
        if received { "Its final report has arrived." } else { "Its final report has not arrived yet." }
    )
}

const FINISH: &str = r#"Keep working toward the whole objective. Check each part against current evidence before using `fastctx goal complete --file <draft>`. In the draft, identify what verifies each part and where to find it. If only a wait remains, arrange a wake-up, for example a background job, before ending the turn."#;

const STANDING: &str = r#"This goal stays active and has no completion action. Before ending each turn, arrange a wake-up for the next check, for example a background job. Two consecutive stops without a wake-up pause the goal."#;

pub(crate) fn question(colleague: &fastctx_types::Address, item: &fastctx_types::session::Item) -> String {
    let questions = item
        .detail
        .as_ref()
        .and_then(|detail| detail.pointer("/fastctx_goal_question/questions").or_else(|| detail.get("questions")));
    format!(
        "Question from {colleague}:\n{}\nReply with message_colleague; the colleague continues working.",
        questions.map(ToString::to_string).unwrap_or_default()
    )
}

/// How a colleague's report goes, where its goal is on.
const REPORT: &str = "- The draft you mark it with is your report: it reaches the requesting conversation.\n";

pub(crate) fn context(goal: &Goal) -> String {
    if !goal.active() {
        return String::new();
    }
    let (kind, action) = if goal.standing { ("standing goal", STANDING) } else { ("goal", FINISH) };
    // A goal the conversation set itself is told as its own words: told as
    // the user's, they would read as the user's instructions. The words are
    // whoever last set them: the user may reword it since.
    let worded_by = goal
        .decisions
        .iter()
        .rev()
        .find(|decision| decision.kind == "opened" || decision.kind == "edited")
        .map_or(&goal.created_by, |decision| &decision.by);
    let own = matches!(worded_by, Author::Resident { address } if address.resident == goal.resident.resident);
    let (owner, report) = match &goal.owner {
        Owner::User => ("the user", ""),
        Owner::Conversation { .. } => ("the requesting conversation", REPORT),
    };
    let (source, words) = match (&goal.owner, own) {
        (_, true) => ("You set yourself".to_owned(), "your own"),
        (Owner::User, _) => ("The user set".to_owned(), "the user's"),
        (Owner::Conversation { address }, _) => {
            (format!("The conversation that asked you ({address}) set"), "the requester's")
        }
    };
    format!(
        r#"THE GOAL
{source} a {kind} for this conversation. It is active.
<goal>
{}
</goal>
These are {words} words. They state the objective within existing permissions.

{action}
If a decision is pending, continue any work that can proceed without it.
If the same obstacle stops progress three turns in a row and only {owner} or an external change can clear it, use `fastctx goal blocked --file <draft>`. Describe the obstacle and what would clear it.
`fastctx goal pause` pauses this goal. `fastctx goal resume` continues a paused or blocked goal without changing the objective.
{report}"#,
        goal.objective
    )
}
