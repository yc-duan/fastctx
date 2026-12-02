//! Replays the structure of real records around Claude's safety classifier
//! through the classifier's rules (`fastctx_hosts::claude::classifier`) and
//! holds what they make of each case against how the case was labelled by
//! hand: one event, and one more for each refusal recorded later in it; the
//! record that tells the event (the one labelled as it, or for a retry the
//! continuation after the notice labelled as it) a trace of the first event;
//! every trace written before it of that same event, as a refused answer
//! written before Claude Code's switch is; each later refusal a trace of an
//! event of its own; and records that must make none, alone or inside a run
//! of traces.
//!
//!     cargo run -p fastctx-hosts --example classifier_replay -- classifier-shapes.json

use fastctx_hosts::claude::classifier::{self, Runs, Seen, Step, Trace};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Events, each with the line it began at and the traces in it.
type Events = Vec<(usize, BTreeSet<&'static str>)>;

/// The events `lines` make, and the event each line's trace is of.
fn events(lines: &[String]) -> (Events, Vec<Option<usize>>) {
    let (mut runs, mut events) = (Runs::default(), Events::new());
    let mut of = vec![None; lines.len()];
    for (at, line) in lines.iter().enumerate() {
        let (step, record) = runs.take(line);
        if step == Step::Began {
            events.push((at, BTreeSet::new()));
        }
        if let (Some(Seen::Trace(trace, _)), Some((_, event))) = (record.map(|record| record.seen), events.last_mut())
            && matches!(step, Step::Began | Step::Went)
        {
            event.insert(trace.name());
            of[at] = Some(events.len() - 1);
        }
    }
    (events, of)
}

/// The records under `keys` of a case, by the line each was written at.
fn items(case: &Value, keys: &[&str]) -> Vec<(u64, Value)> {
    let mut found: Vec<(u64, Value)> = Vec::new();
    for key in keys {
        let listed = match &case[*key] {
            Value::Array(items) => items.clone(),
            Value::Object(_) => vec![case[*key].clone()],
            _ => Vec::new(),
        };
        for item in listed {
            if let Some(line) = item["line"].as_u64()
                && !found.iter().any(|(at, _)| *at == line)
            {
                found.push((line, item));
            }
        }
    }
    found.sort_by_key(|(line, _)| *line);
    found
}

const ALL: [&str; 8] = [
    "initial_request",
    "before",
    "event",
    "continuation",
    "turn_records",
    "after",
    "subsequent_models",
    "subsequent_system_refusals",
];

fn main() {
    let path = std::env::args().nth(1).expect("the path of the shapes");
    let shapes: Value = serde_json::from_slice(&std::fs::read(&path).expect("the shapes")).expect("JSON");
    let (mut passed, mut failed) = (0, 0);
    let mut report = |ok: bool, what: String| {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        if ok { passed += 1 } else { failed += 1 }
    };
    for case in shapes["cases"].as_array().expect("cases") {
        let name = case["case"].as_str().unwrap_or("?");
        let all = items(case, &ALL);
        let lines: Vec<String> = all.iter().map(|(_, item)| item.to_string()).collect();
        let at = |line: u64| all.iter().position(|(at, _)| *at == line);
        let later: Vec<u64> = items(case, &["subsequent_system_refusals"]).into_iter().map(|(line, _)| line).collect();
        let (made, of) = events(&lines);
        // The case's own trace, by how it was labelled.
        let retry = !matches!(case["kind"].as_str(), Some("fallback" | "refusal"));
        let first = match case["kind"].as_str() {
            Some("fallback") => Trace::Switched.name(),
            Some("refusal") => Trace::Refused.name(),
            _ => Trace::WentOn.name(),
        };
        report(
            made.len() == 1 + later.len() && made.first().is_some_and(|(_, event)| event.contains(first)),
            format!("{name}: {} events, expected {}; first {:?}", made.len(), 1 + later.len(), made.first()),
        );
        // The record that tells the event is a trace of the first event, and
        // every trace written before it is of that event too.
        let telling = if retry { &case["continuation"] } else { &case["event"] };
        let told = telling["line"].as_u64().and_then(at);
        report(
            told.is_some_and(|index| of[index] == Some(0)),
            format!("{name}: the record that tells the event is a trace of the first event ({told:?})"),
        );
        let earlier: Vec<u64> = all
            .iter()
            .enumerate()
            .filter(|(index, _)| told.is_some_and(|told| *index < told) && of[*index].is_some_and(|event| event != 0))
            .map(|(_, (line, _))| *line)
            .collect();
        report(earlier.is_empty(), format!("{name}: no trace before it of another event ({earlier:?})"));
        // Each refusal recorded later is a trace of an event of its own.
        let later_events: Vec<Option<usize>> = later.iter().map(|line| at(*line).and_then(|index| of[index])).collect();
        let distinct: BTreeSet<usize> = later_events.iter().flatten().copied().collect();
        report(
            later_events.iter().all(|event| event.is_some_and(|event| event > 0)) && distinct.len() == later.len(),
            format!("{name}: each later refusal is of an event of its own ({later_events:?})"),
        );
        // The notice a retry is labelled by tells nothing by its own fields.
        if retry {
            let notice = classifier::read(&case["event"].to_string()).seen;
            report(notice == Seen::Neither, format!("{name}: the retry's notice is no trace ({notice:?})"));
        }
    }
    // Records that make no event, however they read, alone and inside a run.
    let opening = json!({"type": "system", "subtype": "model_refusal_no_fallback", "apiRefusalCategory": "lab"});
    let none = [
        json!({"type": "system", "subtype": "informational", "content": "a note"}),
        json!({"type": "assistant", "isApiErrorMessage": true, "message": {"model": "<synthetic>", "stop_reason": "stop_sequence"}}),
        json!({"type": "user", "isMeta": true, "message": {"role": "user", "content": "a local command's caveat"}}),
        json!({"type": "user", "isMeta": true, "refusedMessageId": "", "message": {"role": "user", "content": "empty"}}),
        json!({"type": "user", "message": {"role": "user", "content": "model_refusal_fallback refusedMessageId stop_reason refusal"}}),
        json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "content": "{\"type\":\"system\",\"subtype\":\"model_refusal_no_fallback\"}"}]}}),
        json!({"type": "assistant", "message": {"stop_reason": "end_turn", "content": [{"type": "text", "text": "\"stop_reason\":\"refusal\""}]}}),
        json!({"type": "system", "subtype": "model_refusal_fallback", "trigger": "overloaded", "direction": "retry"}),
        json!({"type": "system", "subtype": "model_refusal_fallback", "trigger": "refusal", "direction": "back"}),
        json!({"type": "permission-mode", "permissionMode": "plan"}),
        json!({"type": "system", "subtype": "local_command", "content": "/model claude-opus-4-8"}),
    ];
    for record in &none {
        let (alone, _) = events(&[record.to_string()]);
        let (inside, _) = events(&[opening.to_string(), record.to_string()]);
        report(
            alone.is_empty() && inside.len() == 1,
            format!("no event of {}", record.to_string().chars().take(90).collect::<String>()),
        );
    }
    // A request blocked for good with nothing before it is one event; a line
    // that may tell and does not read is no trace, and is known as unread.
    let (blocked, _) = events(&[opening.to_string()]);
    report(
        blocked.len() == 1 && blocked[0].1.contains(Trace::Blocked.name()),
        format!("a request blocked alone is one event: {blocked:?}"),
    );
    let unread = classifier::read("{\"type\":\"system\",\"subtype\":\"model_refusal_no_fallback\"");
    report(unread.seen == Seen::Unreadable, format!("a line cut short reads as unread: {:?}", unread.seen));
    println!("classifier replay: {passed} passed, {failed} failed");
    std::process::exit(if failed == 0 { 0 } else { 1 });
}
