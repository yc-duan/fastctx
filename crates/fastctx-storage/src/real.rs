//! Each row the writer changes, as the lab's record of what truly happened
//! tells it (`fastctx_platform::real_order`): its table, what was done to
//! it, and its columns as they stand after the change, or stood before it
//! where the row is deleted. Read from SQLite as the row changes, so that
//! the record owes nothing to the code that made the change.

use fastctx_platform::real_order;
use rusqlite::types::ValueRef;
use std::fmt::Write as _;

use crate::guard::{Action, Change};

/// A column is told whole up to this many bytes; of a longer one, its
/// length and what little a checker looks for in it.
const WHOLE: usize = 200;
/// How many columns of a row are told.
const COLUMNS: usize = 16;

pub(crate) fn changing(change: &Change<'_>) {
    let action = match change.action() {
        Action::Insert => "insert",
        Action::Update => "update",
        Action::Delete => "delete",
    };
    let mut line = format!("{{\"t\":{},\"a\":\"{action}\",\"c\":[", real_order::text(change.table()));
    for column in 0..COLUMNS {
        let value = if change.action() == Action::Delete { change.before(column) } else { change.after(column) };
        let Ok(value) = value else { break };
        if column > 0 {
            line.push(',');
        }
        match value {
            ValueRef::Null => line.push_str("null"),
            ValueRef::Integer(number) => {
                let _ = write!(line, "{number}");
            }
            ValueRef::Real(number) => {
                let _ = write!(line, "{}", real_order::text(&number.to_string()));
            }
            ValueRef::Text(bytes) | ValueRef::Blob(bytes) => match std::str::from_utf8(bytes) {
                Ok(text) if text.len() <= WHOLE => line.push_str(&real_order::text(text)),
                Ok(text) => line.push_str(&brief(text)),
                Err(_) => {
                    let _ = write!(line, "{{\"len\":{}}}", bytes.len());
                }
            },
        }
    }
    line.push_str("]}");
    real_order::changing(line);
}

/// Of a long value: its length, the `state` and `turn` it names where it is
/// a record that names them, whether the World began it of itself, what a
/// composer's state says of its queue (`composer`), and the marks a drill
/// put in its words.
fn brief(text: &str) -> String {
    let mut out = format!("{{\"len\":{}", text.len());
    for name in ["state", "turn", "id"] {
        let opening = format!("\"{name}\":\"");
        if let Some(at) = text.find(&opening) {
            let rest = &text[at + opening.len()..];
            if let Some(end) = rest.find('"').filter(|end| *end <= 120) {
                let _ = write!(out, ",\"{name}\":{}", real_order::text(&rest[..end]));
            }
        }
    }
    if text.contains("\"automatic\":true") {
        out.push_str(",\"automatic\":true");
    }
    composer(text, &mut out);
    let mut marks = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("#w") {
        let digits: String = rest[at + 2..].chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && !marks.contains(&digits) && marks.len() < 8 {
            marks.push(digits.clone());
        }
        rest = &rest[at + 2..];
    }
    if !marks.is_empty() {
        let listed: Vec<String> = marks.iter().map(|mark| format!("\"#w{mark}\"")).collect();
        let _ = write!(out, ",\"marks\":[{}]", listed.join(","));
    }
    out.push('}');
    out
}

/// Of a composer's state as it is kept (`fastctx-node`'s
/// `composer::state::Stored`): the ids of its queue in order, a command's
/// marked with a leading `!`, and whether the automatic release of its words
/// is held. Read by scanning the JSON: a quote inside a string is always
/// escaped, so only keys match what is looked for.
fn composer(text: &str, out: &mut String) {
    const QUEUE: &str = "\"queue\":[";
    const HELD: &str = "\"held\":";
    let (Some(queue), Some(held)) = (text.find(QUEUE), text.find(HELD)) else { return };
    let bytes = text.as_bytes();
    let mut entries = Vec::new();
    let mut at = queue + QUEUE.len();
    while entries.len() < 16 {
        while bytes.get(at).is_some_and(|byte| matches!(byte, b' ' | b',' | b'\n')) {
            at += 1;
        }
        if bytes.get(at) != Some(&b'{') {
            break;
        }
        let Some(end) = closing(bytes, at) else { return };
        let entry = &text[at..end];
        if let Some(id) = entry.strip_prefix("{\"id\":\"").and_then(|rest| rest.split('"').next()) {
            let command = if entry.contains("\"command\":true") { "!" } else { "" };
            entries.push(real_order::text(&format!("{command}{id}")));
        }
        at = end;
    }
    let held = !text[held + HELD.len()..].starts_with("null");
    let _ = write!(out, ",\"queue\":[{}],\"held\":{held}", entries.join(","));
}

/// Just past the brace or bracket that closes the one opening at `open`.
fn closing(bytes: &[u8], open: usize) -> Option<usize> {
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for (offset, &byte) in bytes[open..].iter().enumerate() {
        if quoted {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(open + offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}
