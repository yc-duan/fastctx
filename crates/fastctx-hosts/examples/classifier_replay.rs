//! Replays the structure of real records around Claude's safety classifier
//! through the classifier's rules (`fastctx_hosts::claude::classifier`) and
//! holds what they make of each case against how the case was labelled by
//! hand: one event, and one more for each refusal recorded later in it; and
//! records that must make none.
//!
//!     cargo run -p fastctx-hosts --example classifier_replay -- classifier-shapes.json

use fastctx_hosts::claude::classifier::{Runs, Seen, Step, Trace};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// The events `lines` make, each with the traces in it.
fn events(lines: &[String]) -> Vec<BTreeSet<&'static str>> {
    let (mut runs, mut events) = (Runs::default(), Vec::<BTreeSet<&'static str>>::new());
    for line in lines {
        let (step, seen) = runs.take(line);
        if step == Step::Began {
            events.push(BTreeSet::new());
        }
        if let (Some(Seen::Trace(trace, _)), Some(event)) = (seen, events.last_mut())
            && matches!(step, Step::Began | Step::Went)
        {
            event.insert(trace.name());
        }
    }
    events
}

/// A case's records in the order they were written.
fn records(case: &Value) -> Vec<String> {
    let mut found: Vec<(u64, String)> = Vec::new();
    for key in [
        "initial_request",
        "before",
        "event",
        "continuation",
        "turn_records",
        "after",
        "subsequent_models",
        "subsequent_system_refusals",
    ] {
        let items = match &case[key] {
            Value::Array(items) => items.clone(),
            Value::Object(_) => vec![case[key].clone()],
            _ => Vec::new(),
        };
        for item in items {
            if let Some(line) = item["line"].as_u64()
                && !found.iter().any(|(at, _)| *at == line)
            {
                found.push((line, item.to_string()));
            }
        }
    }
    found.sort();
    found.into_iter().map(|(_, record)| record).collect()
}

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
        let later = case["subsequent_system_refusals"].as_array().map_or(0, Vec::len);
        let made = events(&records(case));
        // The case's own trace, by how it was labelled.
        let first = match case["kind"].as_str() {
            Some("fallback") => Trace::Switched.name(),
            Some("refusal") => Trace::Refused.name(),
            _ => Trace::WentOn.name(),
        };
        report(
            made.len() == 1 + later && made.first().is_some_and(|event| event.contains(first)),
            format!("{name}: {} events, expected {}; first {:?}", made.len(), 1 + later, made.first()),
        );
    }
    // Records that make no event, however they read.
    let none = [
        json!({"type": "system", "subtype": "informational", "content": "a note"}),
        json!({"type": "assistant", "isApiErrorMessage": true, "message": {"model": "<synthetic>", "stop_reason": "stop_sequence"}}),
        json!({"type": "user", "isMeta": true, "message": {"role": "user", "content": "a local command's caveat"}}),
        json!({"type": "user", "message": {"role": "user", "content": "model_refusal_fallback refusedMessageId stop_reason refusal"}}),
        json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "content": "{\"type\":\"system\",\"subtype\":\"model_refusal_no_fallback\"}"}]}}),
        json!({"type": "assistant", "message": {"stop_reason": "end_turn", "content": [{"type": "text", "text": "\"stop_reason\":\"refusal\""}]}}),
        json!({"type": "system", "subtype": "model_refusal_fallback", "trigger": "overloaded", "direction": "retry"}),
        json!({"type": "permission-mode", "permissionMode": "plan"}),
        json!({"type": "system", "subtype": "local_command", "content": "/model claude-opus-4-8"}),
    ];
    for record in none {
        let made = events(&[record.to_string()]);
        report(made.is_empty(), format!("no event of {}", record.to_string().chars().take(90).collect::<String>()));
    }
    println!("classifier replay: {passed} passed, {failed} failed");
    std::process::exit(if failed == 0 { 0 } else { 1 });
}
