//! What an ACP agent's updates of a turn say, in the World's terms: its
//! words and thoughts as items that grow while they stream and are finished
//! when something else begins, its tool calls as tool items, its plan as
//! steps (ACP v1: agent_message_chunk, agent_thought_chunk, tool_call,
//! tool_call_update, plan).

use std::collections::HashMap;

use fastctx_types::session::{
    Change, ChangeHow, Content, Does, Happened, Item, Part, Step, StepStatus, Tool, ToolStatus, What,
};
use jiff::Timestamp;
use serde_json::{Map, Value, json};

use crate::world_tools;

/// The items of one turn, as its updates came.
pub(super) struct Items {
    turn: String,
    serial: u32,
    message: Option<Open>,
    thought: Option<Open>,
    tools: HashMap<String, OpenTool>,
    /// The text of the turn's latest finished message.
    last_message: Option<String>,
    /// The steps last told, so a step tool's start and end tell them once.
    steps: Option<Vec<Step>>,
}

/// Words or thoughts still streaming.
struct Open {
    id: String,
    text: String,
    started: Timestamp,
    revision: u64,
}

/// A tool call as its updates so far describe it.
struct OpenTool {
    started: Timestamp,
    fields: Map<String, Value>,
    /// Taken as the call a request to the World's tools answers.
    taken: bool,
}

#[derive(Clone, Copy)]
enum Words {
    Message,
    Thought,
}

impl Items {
    pub(super) fn new(turn: String) -> Self {
        Self { turn, serial: 0, message: None, thought: None, tools: HashMap::new(), last_message: None, steps: None }
    }

    pub(super) fn last_message(&self) -> Option<&str> {
        self.last_message.as_deref()
    }

    /// The id of the open call of `name`, as the agent names the tool, whose
    /// input `matches` and that nothing took before, now taken; the earliest
    /// begun where more than one would do.
    pub(super) fn take_call(&mut self, name: &str, matches: impl Fn(&Value) -> bool) -> Option<String> {
        let (id, open) = self
            .tools
            .iter_mut()
            .filter(|(_, open)| !open.taken && open.fields.get("name").and_then(Value::as_str) == Some(name))
            .filter(|(_, open)| open.fields.get("rawInput").is_some_and(&matches))
            .min_by_key(|(_, open)| open.started)?;
        open.taken = true;
        Some(id.clone())
    }

    /// The events one update of this turn tells; none for an update that is
    /// not about the turn's work.
    pub(super) fn update(&mut self, update: &Value, at: Timestamp) -> Vec<Happened> {
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => match update["content"]["text"].as_str() {
                Some(text) => {
                    let mut events = self.finish(Words::Thought, at);
                    events.extend(self.grow(Words::Message, text, at));
                    events
                }
                None => Vec::new(),
            },
            Some("agent_thought_chunk") => match update["content"]["text"].as_str() {
                Some(text) => {
                    let mut events = self.finish(Words::Message, at);
                    events.extend(self.grow(Words::Thought, text, at));
                    events
                }
                None => Vec::new(),
            },
            Some(kind @ ("tool_call" | "tool_call_update")) => {
                let Some(id) = update["toolCallId"].as_str().map(str::to_string) else { return Vec::new() };
                let mut events = self.finish(Words::Message, at);
                events.extend(self.finish(Words::Thought, at));
                let fields = update.as_object().cloned().unwrap_or_default();
                let began = !self.tools.contains_key(&id);
                let open = self.tools.entry(id.clone()).or_insert_with(|| OpenTool {
                    started: at,
                    fields: Map::new(),
                    taken: false,
                });
                for (key, value) in fields {
                    if key == "sessionUpdate" {
                        continue;
                    }
                    // A field the update leaves out stands; one it gives as
                    // null is cleared.
                    if value.is_null() {
                        open.fields.remove(&key);
                    } else {
                        open.fields.insert(key, value);
                    }
                }
                let ended = matches!(open.fields.get("status").and_then(Value::as_str), Some("completed" | "failed"));
                let item = tool_item(&id, open, at, false);
                if let Some(steps) = steps_of_tool(open).filter(|steps| self.steps.as_ref() != Some(steps)) {
                    self.steps = Some(steps.clone());
                    events.push(Happened::Steps { turn: self.turn.clone(), steps, note: None });
                }
                if ended {
                    self.tools.remove(&id);
                    if began {
                        events.push(Happened::Began { turn: self.turn.clone(), item: item.clone() });
                    }
                    events.push(Happened::Finished { turn: self.turn.clone(), item });
                } else if began || kind == "tool_call" {
                    events.push(Happened::Began { turn: self.turn.clone(), item });
                } else {
                    events.push(Happened::Updated { turn: self.turn.clone(), item });
                }
                events
            }
            Some("plan") => {
                let steps = update["entries"]
                    .as_array()
                    .map(|entries| {
                        entries
                            .iter()
                            .map(|entry| Step {
                                text: entry["content"].as_str().unwrap_or_default().to_string(),
                                status: match entry["status"].as_str() {
                                    Some("in_progress") => StepStatus::Doing,
                                    Some("completed") => StepStatus::Done,
                                    _ => StepStatus::Pending,
                                },
                                id: None,
                                active_form: None,
                                detail: Some(entry.clone()),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                vec![Happened::Steps { turn: self.turn.clone(), steps, note: None }]
            }
            _ => Vec::new(),
        }
    }

    /// The ids of the tool calls still running.
    pub(super) fn open_tools(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    /// Finishes whatever is still open as the turn ends: words and thoughts
    /// as they stand, tool calls still running as cut.
    pub(super) fn close(&mut self, at: Timestamp) -> Vec<Happened> {
        let mut events = self.finish(Words::Message, at);
        events.extend(self.finish(Words::Thought, at));
        let mut tools: Vec<_> = self.tools.drain().collect();
        tools.sort_by_key(|(_, open)| open.started);
        for (id, open) in tools {
            events.push(Happened::Finished { turn: self.turn.clone(), item: tool_item(&id, &open, at, true) });
        }
        events
    }

    fn grow(&mut self, words: Words, text: &str, at: Timestamp) -> Vec<Happened> {
        let mut events = Vec::new();
        let slot = match words {
            Words::Message => &mut self.message,
            Words::Thought => &mut self.thought,
        };
        if slot.is_none() {
            self.serial += 1;
            let id = format!("{}{}", if matches!(words, Words::Message) { "m" } else { "r" }, self.serial);
            events.push(Happened::Began {
                turn: self.turn.clone(),
                item: Item { id: id.clone(), draft: None, started_at: Some(at), detail: None, what: what(words, "") },
            });
            *slot = Some(Open { id, text: String::new(), started: at, revision: 0 });
        }
        let open = slot.as_mut().expect("opened above");
        open.text.push_str(text);
        open.revision += 1;
        events.push(Happened::Grew {
            revision: Some(open.revision),
            turn: self.turn.clone(),
            item: open.id.clone(),
            part: Part::Text,
            text: text.to_string(),
        });
        events
    }

    fn finish(&mut self, words: Words, at: Timestamp) -> Vec<Happened> {
        let open = match words {
            Words::Message => self.message.take(),
            Words::Thought => self.thought.take(),
        };
        let Some(open) = open else { return Vec::new() };
        let mut item = Item {
            id: open.id,
            draft: None,
            started_at: Some(open.started),
            detail: None,
            what: what(words, &open.text),
        };
        if matches!(words, Words::Message) {
            self.last_message = Some(open.text);
        } else {
            item.thought_until(at);
        }
        vec![Happened::Finished { turn: self.turn.clone(), item }]
    }
}

fn what(words: Words, text: &str) -> What {
    match words {
        Words::Message => What::Message { text: text.to_string() },
        Words::Thought => What::Thinking { text: text.to_string(), duration_ms: None },
    }
}

/// A tool call's item as its fields stand; `cut` when its turn ended while
/// it ran.
fn tool_item(id: &str, open: &OpenTool, at: Timestamp, cut: bool) -> Item {
    let fields = &open.fields;
    let text = |key: &str| fields.get(key).and_then(Value::as_str);
    let named = text("name").or_else(|| text("title")).unwrap_or("tool");
    let (server, name) = split_mcp(named);
    let raw = fields.get("rawInput").or_else(|| fields.get("args")).cloned().unwrap_or(Value::Null);
    // What an MCP tool was given: Antigravity adds a summary of its own to
    // the arguments and passes the tool the rest; the summary is kept apart.
    let summary = server.as_ref().and(raw.get("toolSummary")).and_then(Value::as_str).map(str::to_string);
    let input = if server.is_some() { without_summary(&raw) } else { raw };
    let mut output = contents(fields.get("content"));
    if output.is_empty()
        && let Some(raw) = fields.get("rawOutput")
    {
        output.push(Content::Text { text: raw.as_str().map_or_else(|| raw.to_string(), str::to_string) });
    }
    let status = match text("status") {
        _ if cut && !matches!(text("status"), Some("completed" | "failed")) => ToolStatus::Cut,
        Some("pending" | "in_progress") | None => ToolStatus::Running,
        Some("completed") => ToolStatus::Done,
        Some("failed") => ToolStatus::Failed,
        Some(_) => ToolStatus::Unknown,
    };
    let (does, machine) = match server.as_deref() {
        Some(world_tools::SERVER) => world_tools::read(&name, &input, &output),
        _ => (does_of(fields, &input), None),
    };
    let duration_ms = (!matches!(status, ToolStatus::Running))
        .then(|| u64::try_from(at.duration_since(open.started).as_millis()).ok())
        .flatten();
    let mut detail = Map::new();
    for key in ["title", "kind", "locations"] {
        if let Some(value) = fields.get(key) {
            detail.insert(key.to_string(), value.clone());
        }
    }
    if let Some(summary) = summary {
        detail.insert("summary".to_string(), Value::String(summary));
    }
    Item {
        id: id.to_string(),
        draft: None,
        started_at: Some(open.started),
        detail: (!detail.is_empty()).then_some(Value::Object(detail)),
        what: What::Tool(Box::new(Tool { run: None, name, server, machine, does, input, output, status, duration_ms })),
    }
}

/// A tool's server and its own name: agents name a tool of an MCP server
/// `mcp_<server>_<tool>`. The World's server is told apart exactly; another
/// server's name is taken up to its first underscore.
pub(super) fn split_mcp(named: &str) -> (Option<String>, String) {
    let Some(rest) = named.strip_prefix("mcp_") else { return (None, named.to_string()) };
    if let Some(tool) = rest.strip_prefix(world_tools::SERVER).and_then(|tail| tail.strip_prefix('_')) {
        return (Some(world_tools::SERVER.to_string()), tool.to_string());
    }
    match rest.split_once('_') {
        Some((server, tool)) if !server.is_empty() && !tool.is_empty() => (Some(server.to_string()), tool.to_string()),
        _ => (None, named.to_string()),
    }
}

/// Its arguments without the summary Antigravity adds to every MCP call.
fn without_summary(input: &Value) -> Value {
    match input {
        Value::Object(fields) if fields.contains_key("toolSummary") => {
            let mut fields = fields.clone();
            fields.remove("toolSummary");
            Value::Object(fields)
        }
        other => other.clone(),
    }
}

/// What a call of the agent's own does, by the kind ACP gives it.
fn does_of(fields: &Map<String, Value>, input: &Value) -> Does {
    let field = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_string);
    match fields.get("kind").and_then(Value::as_str) {
        Some("search") => Does::Search {
            query: field("query")
                .or_else(|| fields.get("title").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default(),
        },
        Some("execute") => Does::Command {
            command: match input.get("command") {
                Some(Value::String(command)) => command.clone(),
                Some(Value::Array(parts)) => parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
                _ => fields.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
            },
            cwd: field("cwd"),
            exit: None,
            job: None,
        },
        Some("edit" | "delete" | "move") => Does::Edit { changes: changes(fields.get("content")) },
        _ => Does::Call,
    }
}

/// The files the diffs among a tool call's content change.
fn changes(content: Option<&Value>) -> Vec<Change> {
    let Some(blocks) = content.and_then(Value::as_array) else { return Vec::new() };
    blocks
        .iter()
        .filter(|block| block["type"] == "diff")
        .map(|block| {
            let old = block["oldText"].as_str();
            let new = block["newText"].as_str().unwrap_or_default();
            let mut diff = String::new();
            for line in old.unwrap_or_default().lines() {
                diff.push('-');
                diff.push_str(line);
                diff.push('\n');
            }
            for line in new.lines() {
                diff.push('+');
                diff.push_str(line);
                diff.push('\n');
            }
            Change {
                path: block["path"].as_str().unwrap_or_default().to_string(),
                how: if old.is_none() { ChangeHow::Added } else { ChangeHow::Updated },
                diff,
            }
        })
        .collect()
}

/// A tool call's content (ACP `ToolCallContent`) as what it gave back.
fn contents(content: Option<&Value>) -> Vec<Content> {
    let Some(blocks) = content.and_then(Value::as_array) else { return Vec::new() };
    blocks
        .iter()
        .map(|block| match block["type"].as_str() {
            Some("content") => {
                let inner = &block["content"];
                match inner["type"].as_str() {
                    Some("text") => Content::Text { text: inner["text"].as_str().unwrap_or_default().to_string() },
                    Some("image") => Content::Image {
                        mime: inner["mimeType"].as_str().unwrap_or("image/png").to_string(),
                        base64: inner["data"].as_str().unwrap_or_default().to_string(),
                    },
                    _ => Content::Other { block: inner.clone() },
                }
            }
            _ => Content::Other { block: block.clone() },
        })
        .collect()
}

/// The steps Antigravity's own step tool (`update_steps`) sets out, where
/// a turn uses it: each `{title, status}`.
fn steps_of_tool(open: &OpenTool) -> Option<Vec<Step>> {
    if open.fields.get("name").and_then(Value::as_str) != Some("update_steps") {
        return None;
    }
    let steps = open.fields.get("rawInput")?.get("steps")?.as_array()?;
    Some(
        steps
            .iter()
            .map(|step| Step {
                text: step["title"].as_str().unwrap_or_default().to_string(),
                // A step that failed is not done: it stays pending, with why.
                status: match step["status"].as_str() {
                    Some("in_progress") => StepStatus::Doing,
                    Some("done" | "completed") => StepStatus::Done,
                    _ => StepStatus::Pending,
                },
                id: None,
                active_form: None,
                detail: (step["status"] == "failed").then(|| json!({ "status": "failed" })),
            })
            .collect(),
    )
}
