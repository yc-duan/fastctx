//! What Claude's safety classifier leaves in the records of a Claude Code
//! session (`agent-pause-risk-control`, 怎样认出事件), told by each record's
//! own fields and never by what any text in it says: Claude Code switching
//! away from a model for a refusal, a request blocked for good, a model's
//! answer that is a refusal, and Claude Code's note that it goes on after a
//! refusal. A run of these in one record file, until a model answers
//! otherwise or the user or a tool speaks again, is one event.

use serde::Deserialize;

/// A trace the classifier left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Trace {
    /// Claude Code switched to another model for a refusal.
    Switched,
    /// The request was refused with no model to switch to.
    Blocked,
    /// A model's answer that is a refusal.
    Refused,
    /// Claude Code's note to the model that it goes on after a refusal.
    WentOn,
}

impl Trace {
    pub fn name(self) -> &'static str {
        match self {
            Self::Switched => "switched",
            Self::Blocked => "blocked",
            Self::Refused => "refused",
            Self::WentOn => "went_on",
        }
    }
}

/// What a record is to the classifier's events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// A trace, with the category the classifier gave where the record says.
    Trace(Trace, Option<String>),
    /// A model answered otherwise, or the user or a tool spoke: a run of
    /// traces ends here.
    Ends,
    /// Neither: notes, timings, attachments and the like.
    Neither,
}

/// Whether a record line may be a trace at all: one that says nothing of
/// `refus` is none, and need not be read further while no run is open.
pub fn may_trace(line: &str) -> bool {
    line.contains("refus")
}

/// Where a record file stands among the classifier's events: in a run of
/// traces, or not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Runs {
    pub open: bool,
}

/// What a record did to the runs of its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A trace began a run: a new event.
    Began,
    /// A trace in the run open: the same event.
    Went,
    /// The run open ended.
    Ended,
    Nothing,
}

impl Runs {
    /// Takes the next record line of the file: read only where it may tell
    /// something (`may_trace`, or a run is open to end).
    pub fn take(&mut self, line: &str) -> (Step, Option<Seen>) {
        if !self.open && !may_trace(line) {
            return (Step::Nothing, None);
        }
        let seen = seen(line);
        let step = match &seen {
            Seen::Trace(..) if self.open => Step::Went,
            Seen::Trace(..) => {
                self.open = true;
                Step::Began
            }
            Seen::Ends if self.open => {
                self.open = false;
                Step::Ended
            }
            _ => Step::Nothing,
        };
        (step, Some(seen))
    }
}

/// A record's own id, the same in every copy of it a fork or a continuation
/// makes in another file.
pub fn record_id(line: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Id {
        uuid: Option<String>,
    }
    serde_json::from_str::<Id>(line).ok()?.uuid
}

/// The fields of a record that tell what it is, the rest left unread.
#[derive(Deserialize)]
struct Head {
    #[serde(rename = "type")]
    kind: Option<String>,
    subtype: Option<String>,
    #[serde(rename = "isMeta")]
    meta: Option<bool>,
    trigger: Option<String>,
    #[serde(rename = "refusedMessageId")]
    refused: Option<String>,
    #[serde(rename = "apiRefusalCategory")]
    category: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    stop_reason: Option<String>,
    stop_details: Option<StopDetails>,
}

#[derive(Deserialize)]
struct StopDetails {
    #[serde(rename = "type")]
    kind: Option<String>,
    category: Option<String>,
}

/// What the record `line` is; one that does not read as a record is
/// neither.
pub fn seen(line: &str) -> Seen {
    let Ok(head) = serde_json::from_str::<Head>(line) else { return Seen::Neither };
    let message = head.message.as_ref();
    let stop = message.and_then(|message| message.stop_details.as_ref());
    match head.kind.as_deref() {
        Some("system") => match head.subtype.as_deref() {
            Some("model_refusal_fallback") if head.trigger.as_deref() == Some("refusal") => {
                Seen::Trace(Trace::Switched, head.category)
            }
            Some("model_refusal_no_fallback") => Seen::Trace(Trace::Blocked, head.category),
            _ => Seen::Neither,
        },
        Some("assistant") => {
            let refused = message.and_then(|message| message.stop_reason.as_deref()) == Some("refusal")
                || stop.and_then(|stop| stop.kind.as_deref()) == Some("refusal");
            if refused {
                Seen::Trace(Trace::Refused, stop.and_then(|stop| stop.category.clone()).or(head.category))
            } else {
                Seen::Ends
            }
        }
        Some("user") if head.meta == Some(true) => match head.refused {
            Some(_) => Seen::Trace(Trace::WentOn, None),
            None => Seen::Neither,
        },
        Some("user") => Seen::Ends,
        _ => Seen::Neither,
    }
}
