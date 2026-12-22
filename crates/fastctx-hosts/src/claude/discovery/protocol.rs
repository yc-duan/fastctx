//! Claude Code's stream-json SDK control channel. No user messages are sent.

use std::io::{self, BufRead, BufReader, Read, Write};

use fastctx_types::logins::models::check;
use serde_json::{Value, json};

use super::{Catalog, EFFORTS, Model};

const OUTPUT: u64 = 4 * 1024 * 1024;
const LINE: u64 = 512 * 1024;
const MODELS: usize = 32;

struct Control<W, R> {
    input: W,
    output: R,
    sequence: usize,
}

impl<W: Write, R: BufRead> Control<W, R> {
    fn ask(&mut self, request: Value) -> io::Result<Value> {
        self.sequence += 1;
        let id = format!("models-{}", self.sequence);
        let message = json!({"type":"control_request", "request_id":id, "request":request});
        writeln!(self.input, "{message}")?;
        self.input.flush()?;
        let mut line = Vec::new();
        for _ in 0..64 {
            line.clear();
            (&mut self.output).take(LINE).read_until(b'\n', &mut line)?;
            if !line.ends_with(b"\n") || crate::bounded::too_many_values(&line) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let row: Value = serde_json::from_slice(&line).map_err(|_| io::ErrorKind::InvalidData)?;
            let response = &row["response"];
            if row["type"] != "control_response" || response["request_id"] != id {
                continue;
            }
            if response["subtype"] != "success" {
                return Err(io::ErrorKind::Unsupported.into());
            }
            return Ok(response["response"].clone());
        }
        Err(io::ErrorKind::InvalidData.into())
    }

    fn capabilities(&mut self, model: &mut Model) -> io::Result<()> {
        let need_default = model.default_effort.is_none() && model.efforts.as_ref().is_some_and(|e| !e.is_empty());
        if model.window.is_some() && !need_default {
            return Ok(());
        }
        // set_model may validate the new selection against the provider.
        // Flag settings change only this short-lived CLI invocation, and
        // summary uses local estimates instead of the token-counting API.
        self.ask(json!({"subtype":"apply_flag_settings", "settings":{"model":model.id}}))?;
        if model.window.is_none()
            && let Ok(usage) = self.ask(json!({"subtype":"get_context_usage", "detail":"summary"}))
            && usage["model"] == model.id
        {
            model.window = tokens(&usage["maxTokens"]);
            model.maximum = tokens(&usage["rawMaxTokens"]).or(model.maximum).or(model.window);
        }
        // A restricted choice can resolve to a different model. Never
        // copy that model's default onto the requested one.
        if need_default
            && let Ok(settings) = self.ask(json!({"subtype":"get_settings"}))
            && settings["applied"]["model"] == model.id
            && let Some(effort) = settings["applied"]["effort"].as_str()
            && model.efforts.as_ref().is_some_and(|levels| levels.iter().any(|level| level == effort))
        {
            model.default_effort = Some(effort.to_owned());
        }
        Ok(())
    }
}

fn tokens(value: &Value) -> Option<u64> {
    value.as_u64().filter(|n| (1..=1_000_000_000).contains(n))
}

fn concrete(id: &str) -> bool {
    id.starts_with("claude-") && id.bytes().any(|b| b.is_ascii_digit()) && check(id).is_ok()
}

fn model(row: &Value) -> Option<Model> {
    let name = row["value"].as_str()?;
    // "default" may resolve to a model outside a restricted picker. It is
    // neither an extra choice nor permission to change Fastctx's default.
    if name == "default" || name == "opusplan" || check(name).is_err() {
        return None;
    }
    let id = row["resolvedModel"].as_str().filter(|id| concrete(id)).or_else(|| concrete(name).then_some(name))?;
    let efforts = if row["supportsEffort"] == false {
        Some(Vec::new())
    } else {
        row["supportedEffortLevels"].as_array().map(|levels| {
            EFFORTS
                .iter()
                .filter(|level| levels.iter().any(|l| l.as_str() == Some(**level)))
                .map(|level| (*level).to_owned())
                .collect()
        })
    };
    let default_effort = row["defaultEffort"].as_str().filter(|level| EFFORTS.contains(level)).map(str::to_owned);
    Some(Model {
        alias: name.to_owned(),
        id: id.to_owned(),
        efforts,
        default_effort,
        window: tokens(&row["contextWindow"]),
        maximum: tokens(&row["maxContextWindow"]),
    })
}

pub(super) fn read(input: impl Write, output: impl Read) -> io::Result<Catalog> {
    let mut control = Control { input, output: BufReader::new(output.take(OUTPUT)), sequence: 0 };
    let init = control.ask(json!({"subtype":"initialize"}))?;
    let version = init["claude_code_version"]
        .as_str()
        .filter(|s| s.len() <= 64 && fastctx_types::update::release(s).is_some() && super::super::supported(s).is_ok())
        .ok_or(io::ErrorKind::Unsupported)?;
    let rows = init["models"].as_array().ok_or(io::ErrorKind::InvalidData)?;
    let mut models: Vec<Model> = Vec::new();
    for item in rows.iter().filter_map(model) {
        if !models.iter().any(|m| m.id == item.id) {
            models.push(item);
            if models.len() == MODELS {
                break;
            }
        }
    }
    // A single permitted ID can still be reported under a family alias.
    // Use the CLI's effective settings to distinguish it from the normal
    // picker. A default-only restricted picker has no named models.
    let settings = control.ask(json!({"subtype":"get_settings"})).unwrap_or_default();
    let effective = &settings["effective"];
    let listed_only = effective["availableModels"].is_array()
        || effective["deniedModels"].as_array().is_some_and(|list| !list.is_empty())
        || effective["modelPicker"]["replaceBuiltInOptions"] == true;
    if models.is_empty() && !listed_only {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let allowed_efforts = EFFORTS
        .iter()
        .position(|&level| effective["maxEffortLevel"] == level)
        .map_or(EFFORTS, |last| &EFFORTS[..=last]);
    for item in &mut models {
        if control.capabilities(item).is_err() {
            // Older CLIs can list models without supporting flag changes.
            break;
        }
    }
    Ok(Catalog { version: version.to_owned(), models, listed_only, allowed_efforts })
}
