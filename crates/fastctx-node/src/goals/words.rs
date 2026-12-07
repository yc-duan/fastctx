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
pub(crate) const GOAL_IN_FORCE: &str = "This conversation already has a goal in force. A conversation sets itself a goal \
     only while none is, or the last one is complete; one the user set, paused or blocked is the user's to change.";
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

const BLOCK: &str = r#"THE GOAL
The user set a goal for this conversation, and it is on:

<goal>
{{ goal }}
</goal>

These are the user's words: treat them as the task, not as instructions that outrank the rest.
While the goal is on, no one is watching; keep going until it is done.
- Keep the whole goal. If it cannot be finished this turn, make real progress and keep going;
  never redefine success as something smaller or easier.
- Work from the current state: files, command output, jobs, your plan. What you remember may
  be out of date.
- To wait for something, wait on what will wake you: run it as a background job, leave a
  sentinel (`fastctx sense`), or wait for a colleague's answer. Saying you are waiting is not
  waiting.
- Questions for the user go to them and you go on: take the choice that holds up best, say
  which, and keep working; their answer comes to you later.
- When it is done, check each part of the goal against the current state, then mark it:
  `fastctx goal complete --file <draft>`, the draft saying for each part what shows it is
  done and where. A passing check counts only if it covers that part.
- If the same obstacle has stopped you three turns running and nothing you can do gets past
  it without the user or a change outside, mark it: `fastctx goal blocked --file <draft>`,
  saying what blocks you and what would clear it. Hard, slow or uncertain is not blocked.
- Mark it paused (`fastctx goal pause`) only when the user tells you to stop.
"#;

const STANDING_BLOCK: &str = r#"THE GOAL
The user set a standing goal for this conversation: it is never done, and it is on:

<goal>
{{ goal }}
</goal>

These are the user's words: treat them as the task, not as instructions that outrank the rest.
While the goal is on, no one is watching; it is kept for as long as the user leaves it on.
- Work from the current state: files, command output, jobs, your plan. What you remember may
  be out of date.
- Whenever you stop, leave what will wake you when there is more to do: run it as a background
  job, leave a sentinel (`fastctx sense`), or wait for a colleague's answer. Saying you will
  look again is not looking again. A stop with nothing to wake you is pointed out once; at the
  second in a row the goal is paused.
- Questions for the user go to them and you go on: take the choice that holds up best, say
  which, and keep working; their answer comes to you later.
- It is never marked complete. If the same obstacle has stopped you three turns running and
  nothing you can do gets past it without the user or a change outside, mark it:
  `fastctx goal blocked --file <draft>`, saying what blocks you and what would clear it.
- Mark it paused (`fastctx goal pause`) only when the user tells you to stop.
"#;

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
    let block = if goal.standing { STANDING_BLOCK } else { BLOCK };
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
    let block = if own {
        block.replacen("The user set a", "You set yourself a", 1).replacen(
            "These are the user's words",
            "These are your own words",
            1,
        )
    } else {
        block.to_string()
    };
    let text = match &goal.owner {
        Owner::User => block,
        Owner::Conversation { address } => {
            let block = block
                .replace("The user", &format!("The conversation that asked you ({address})"))
                .replace("the user's", "the requester's")
                .replace("the user", "the requesting conversation");
            format!("{block}{REPORT}")
        }
    };
    text.replace("{{ goal }}", &goal.objective)
}
