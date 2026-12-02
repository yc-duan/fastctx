//! What Claude's safety classifier leaves in the records of a Claude Code
//! session (`agent-pause-risk-control`, 怎样认出事件), told by each record's
//! own fields and never by what any text in it says: Claude Code switching
//! away from a model for a refusal, a request blocked for good, a model's
//! answer that is a refusal, and Claude Code's note that it goes on after a
//! refusal. A run of these in one record file, until a model answers
//! otherwise or the user or a tool speaks again, is one event.

use serde_json::Value;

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
    /// A line that may tell and does not read as a record: what it held is
    /// not known.
    Unreadable,
}

/// A record line as the classifier reads it: what it is, and its own id and
/// time where it says them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub seen: Seen,
    /// The record's own id, the same in every copy of it a fork or a
    /// continuation makes in another file.
    pub uuid: Option<String>,
    /// When the record says it was written.
    pub written: Option<String>,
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
    pub fn take(&mut self, line: &str) -> (Step, Option<Record>) {
        if !self.open && !may_trace(line) {
            return (Step::Nothing, None);
        }
        let record = read(line);
        let step = match &record.seen {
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
        (step, Some(record))
    }
}

/// Reads the record `line`, each field by itself, so that a field of no
/// concern here of an unexpected shape takes nothing away.
pub fn read(line: &str) -> Record {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Record { seen: Seen::Unreadable, uuid: None, written: None };
    };
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    // An empty id is none: it would name every record without one alike.
    let uuid = text(&value, "uuid").filter(|uuid| !uuid.is_empty());
    Record { seen: seen(&value), uuid, written: text(&value, "timestamp") }
}

/// What the record `value` is.
fn seen(value: &Value) -> Seen {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let category = text(value, "apiRefusalCategory");
    match value.get("type").and_then(Value::as_str) {
        Some("system") => match value.get("subtype").and_then(Value::as_str) {
            // Switching models for a refusal retries the request; a record of
            // another direction is no such switch, and one whose direction is
            // not a word is not known.
            Some("model_refusal_fallback") if text(value, "trigger").as_deref() == Some("refusal") => {
                match value.get("direction") {
                    None | Some(Value::Null) => Seen::Trace(Trace::Switched, category),
                    Some(Value::String(direction)) if direction == "retry" => Seen::Trace(Trace::Switched, category),
                    Some(Value::String(_)) => Seen::Neither,
                    Some(_) => Seen::Unreadable,
                }
            }
            Some("model_refusal_no_fallback") => Seen::Trace(Trace::Blocked, category),
            _ => Seen::Neither,
        },
        Some("assistant") => {
            let message = value.get("message");
            let stop = message.and_then(|message| message.get("stop_details"));
            let refused = message.and_then(|message| text(message, "stop_reason")).as_deref() == Some("refusal")
                || stop.and_then(|stop| text(stop, "type")).as_deref() == Some("refusal");
            if refused {
                Seen::Trace(Trace::Refused, stop.and_then(|stop| text(stop, "category")).or(category))
            } else {
                Seen::Ends
            }
        }
        Some("user") if value.get("isMeta").and_then(Value::as_bool) == Some(true) => {
            match text(value, "refusedMessageId").filter(|refused| !refused.is_empty()) {
                Some(_) => Seen::Trace(Trace::WentOn, None),
                None => Seen::Neither,
            }
        }
        Some("user") => Seen::Ends,
        _ => Seen::Neither,
    }
}
