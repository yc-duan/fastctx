//! A Claude subagent as the Markdown file it is written as under
//! `~/.fastctx/agents/` (`design-3`, 2): its fields in the front matter, the
//! fields a subagent may have here (`CLAUDE_SUBAGENT_FIELDS`), and its prompt
//! after it, as Claude Code writes its own. The file's name is the
//! subagent's name. A file is read leniently: a field a subagent may not
//! have, or one not written as one may, is left out and said, and tools may
//! be written as a list or as names separated by commas.

use super::{CLAUDE_SUBAGENT_FIELDS, validate_subagent};
use serde_json::{Map, Value};
use serde_yaml_ng::Value as Yaml;

/// Whether `name` can name a subagent, and so its file.
pub fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// The fields a subagent may have that a file may leave out.
const OPTIONAL: [&str; 9] =
    ["tools", "disallowedTools", "model", "effort", "maxTurns", "initialPrompt", "background", "omitClaudeMd", "color"];

/// `agent` written as its file.
pub fn text_of(agent: &Map<String, Value>) -> String {
    let mut text = String::from("---\n");
    for key in CLAUDE_SUBAGENT_FIELDS.iter().copied().filter(|key| *key != "prompt") {
        let Some(value) = agent.get(key) else { continue };
        let said = match value {
            Value::String(string) => scalar(key, string),
            Value::Array(items) => {
                let names: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
                if names.len() == items.len() && names.iter().all(|name| !name.contains(',') && name.trim() == *name) {
                    scalar(key, &names.join(", "))
                } else {
                    serde_json::to_string(value).unwrap_or_default()
                }
            }
            other => serde_json::to_string(other).unwrap_or_default(),
        };
        text.push_str(&format!("{key}: {said}\n"));
    }
    text.push_str("---\n\n");
    text.push_str(agent.get("prompt").and_then(Value::as_str).unwrap_or_default().trim_end());
    text.push('\n');
    text
}

/// `value`, the string `key` holds, written as YAML reads it back: as it is
/// where it reads back the same, else quoted.
fn scalar(key: &str, value: &str) -> String {
    let plain = !value.is_empty()
        && serde_yaml_ng::from_str::<serde_yaml_ng::Mapping>(&format!("{key}: {value}\n"))
            .ok()
            .and_then(|mapping| mapping.get(key).and_then(Yaml::as_str).map(|read| read == value))
            .unwrap_or(false);
    if plain { value.to_string() } else { serde_json::to_string(value).unwrap_or_default() }
}

/// The subagent the file `name` holds, as `text` writes it, and what of it
/// was left out and why. Refused where it cannot be a subagent: no
/// description, or a name a subagent cannot have.
pub fn agent_of(name: &str, text: &str) -> Result<(Map<String, Value>, Vec<String>), String> {
    if !name_ok(name) {
        return Err(
            "a subagent's file is named for it: 1–64 ASCII letters, digits, underscores or hyphens, not starting with a hyphen"
                .into(),
        );
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (header, body) = front_matter(text)?;
    let mut agent = Map::new();
    let mut left = Vec::new();
    for (key, value) in header {
        let Some(key) = key.as_str() else { continue };
        // The file's name is the subagent's.
        if key == "name" {
            continue;
        }
        if key == "prompt" || !CLAUDE_SUBAGENT_FIELDS.contains(&key) {
            left.push(format!("{key} is not a field a subagent may have here"));
            continue;
        }
        match json_of(key, value) {
            Some(value) => {
                agent.insert(key.to_string(), value);
            }
            None => left.push(format!("{key} is not written as a value of its kind")),
        }
    }
    agent.insert("name".into(), Value::String(name.to_string()));
    agent.insert("prompt".into(), Value::String(body.trim_start_matches(['\r', '\n']).trim_end().to_string()));
    // Each field written as it may not be is left out, the rest kept.
    for key in OPTIONAL {
        let Some(value) = agent.get(key).cloned() else { continue };
        let mut alone = Map::new();
        alone.insert("name".into(), Value::String(name.to_string()));
        alone.insert("description".into(), Value::String("-".into()));
        alone.insert("prompt".into(), Value::String(String::new()));
        alone.insert(key.to_string(), value);
        if let Err(error) = validate_subagent(&alone) {
            agent.remove(key);
            left.push(error);
        }
    }
    validate_subagent(&agent)?;
    Ok((agent, left))
}

/// A YAML value of the field `key` as the record keeps it; none where it is
/// not of a kind the field takes.
fn json_of(key: &str, value: Yaml) -> Option<Value> {
    match (key, value) {
        ("tools" | "disallowedTools", Yaml::String(names)) => Some(Value::Array(
            names
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(|name| Value::String(name.into()))
                .collect(),
        )),
        (_, Yaml::Sequence(items)) => items
            .into_iter()
            .map(|item| item.as_str().map(|name| Value::String(name.to_string())))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        (_, Yaml::String(string)) => Some(Value::String(string)),
        (_, Yaml::Bool(flag)) => Some(Value::Bool(flag)),
        (_, Yaml::Number(number)) => number
            .as_u64()
            .map(Value::from)
            .or_else(|| number.as_i64().map(Value::from))
            .or_else(|| number.as_f64().and_then(serde_json::Number::from_f64).map(Value::Number)),
        _ => None,
    }
}

/// The front matter of `text` and what follows it; none where it begins
/// with none. Front matter that is not a mapping is refused.
fn front_matter(text: &str) -> Result<(serde_yaml_ng::Mapping, &str), String> {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|first| first.trim_end() == "---") else {
        return Ok((serde_yaml_ng::Mapping::new(), text));
    };
    let mut end = first.len();
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            let header = &text[first.len()..end];
            let mapping = if header.trim().is_empty() {
                serde_yaml_ng::Mapping::new()
            } else {
                serde_yaml_ng::from_str::<serde_yaml_ng::Mapping>(header)
                    .map_err(|error| format!("the front matter cannot be read: {error}"))?
            };
            return Ok((mapping, &text[end + line.len()..]));
        }
        end += line.len();
    }
    Ok((serde_yaml_ng::Mapping::new(), text))
}
