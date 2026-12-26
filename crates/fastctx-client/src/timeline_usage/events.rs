//! Read metering fields and a short display label. Never retain the tool
//! body, media, transcript, or raw host detail in the index.

use super::codex::Counter;
use super::labels::{Label, Labels, Names};
use fastctx_content::v2::{EVENT, OVERSIZED};
use fastctx_types::session::{Content, Happened, SessionEvent, ToolStatus, TurnTokens, What};
use fastctx_types::timeline_usage::Tokens;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug)]
pub(super) enum Origin {
    Codex(Counter),
    Claude(Option<Arc<str>>),
    Step(u64),
    Turn,
    Fallback { claude: bool },
}

#[derive(Debug)]
pub(super) struct Request {
    pub turn: Option<Arc<str>>,
    pub tokens: Tokens,
    pub origin: Origin,
}

#[derive(Debug)]
pub(super) struct Tool {
    pub name: Arc<str>,
    pub subject: Option<Label>,
    pub machine: Option<Arc<str>>,
    pub status: ToolStatus,
    pub duration_ms: Option<u64>,
    pub text_bytes: Option<u64>,
}

#[derive(Debug)]
pub(super) enum WhatCounted {
    Request(Request),
    Tool(Tool),
    Compaction,
    Missing,
}

#[derive(Debug)]
pub(super) struct Fact {
    pub at: i64,
    pub kind: WhatCounted,
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    slim: Option<Event<'a>>,
    text_bytes: Option<u64>,
}

#[derive(Deserialize)]
struct Event<'a> {
    at: Timestamp,
    event: String,
    turn: Option<Box<str>>,
    change: Option<Change>,
    #[serde(borrow)]
    item: Option<Item<'a>>,
    end: Option<End>,
}

#[derive(Deserialize)]
struct Change {
    kind: String,
    usage: Option<Value>,
    response: Option<Box<str>>,
    step: Option<u64>,
    #[serde(default)]
    api_error: bool,
}

#[derive(Deserialize)]
struct End {
    facts: Option<EndFacts>,
}

#[derive(Deserialize)]
struct EndFacts {
    tokens: Option<TurnTokens>,
}

#[derive(Deserialize)]
struct Item<'a> {
    #[serde(default)]
    kind: String,
    name: Option<String>,
    server: Option<String>,
    machine: Option<String>,
    status: Option<ToolStatus>,
    started_at: Option<Timestamp>,
    duration_ms: Option<u64>,
    #[serde(borrow)]
    input: Option<&'a serde_json::value::RawValue>,
    does: Option<Action>,
    run: Option<Run>,
    #[serde(borrow)]
    output: Option<Vec<Part<'a>>>,
}

#[derive(Deserialize)]
struct Run {
    state: fastctx_types::run::RunState,
}

impl Item<'_> {
    fn outcome(&self) -> ToolStatus {
        use fastctx_types::run::{ExitStatus, RunState};
        let status = self.status.unwrap_or(ToolStatus::Unknown);
        if !matches!(status, ToolStatus::Done | ToolStatus::Unknown) {
            return status;
        }
        // The MCP call can succeed even if the command failed or was
        // stopped after the tool returned a background job.
        match self.run.as_ref().map(|run| &run.state) {
            Some(RunState::Stopped | RunState::Interrupted { .. }) => ToolStatus::Cut,
            Some(RunState::Running) => ToolStatus::Running,
            Some(
                RunState::Ended { status: ExitStatus::Code(0) } | RunState::Exited { status: ExitStatus::Code(0), .. },
            ) => ToolStatus::Done,
            Some(_) => ToolStatus::Failed,
            None if self.does.as_ref().and_then(|a| a.exit).is_some_and(|code| code != 0) => ToolStatus::Failed,
            None => status,
        }
    }
}

#[derive(Deserialize)]
struct Media {
    machine: Option<String>,
    path: Option<String>,
    attachment_id: Option<String>,
    action: Option<String>,
}

#[derive(Deserialize)]
struct Action {
    exit: Option<i64>,
    command: Option<String>,
    changes: Option<Vec<Edited>>,
    path: Option<String>,
    query: Option<String>,
    task: Option<String>,
}

#[derive(Deserialize)]
struct Edited {
    path: String,
}

impl Action {
    fn label(&self) -> Option<Box<str>> {
        let subject = if let Some(command) = self.command.as_deref() {
            command
                .lines()
                .map(str::trim)
                .find(|line| {
                    !(line.is_empty()
                        || line.starts_with('#')
                        || line.starts_with("set -")
                        || line.starts_with("on ") && line.contains("<<"))
                })?
                .to_string()
        } else if let Some(path) = self.changes.as_ref().and_then(|c| c.first()).map(|c| &c.path).or(self.path.as_ref())
        {
            crate::shown::short_path(path)
        } else {
            self.query.as_deref().or(self.task.as_deref())?.lines().next()?.to_string()
        };
        Some(subject.chars().take(100).collect())
    }
}

#[derive(Deserialize)]
struct Part<'a> {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    #[serde(borrow)]
    block: Option<&'a serde_json::value::RawValue>,
}

impl Part<'_> {
    fn bytes(&self) -> u64 {
        let annotated;
        let value = match self.kind.as_str() {
            "text" => self.text.as_deref(),
            "other" => {
                annotated = self.block.and_then(|raw| serde_json::from_str::<Part<'_>>(raw.get()).ok());
                annotated.as_ref().filter(|part| part.kind == "text").and_then(|part| part.text.as_deref())
            }
            _ => None,
        };
        value.map_or(0, |text| text.len() as u64)
    }
}

/// Preserve just the text length when a new oversized result is stored.
/// Older previews may have been shortened, so their length stays unknown.
pub fn text_bytes(event: &SessionEvent) -> Option<u64> {
    let Happened::Finished { item, .. } = &event.happened else { return None };
    let What::Tool(tool) = &item.what else { return None };
    Some(
        tool.output
            .iter()
            .filter_map(|part| match part {
                Content::Text { text } => Some(text.len() as u64),
                Content::Other { block } if block["type"] == "text" => block["text"].as_str().map(|s| s.len() as u64),
                _ => None,
            })
            .sum(),
    )
}

pub(super) fn project(body: &[u8], turn_totals: bool, names: &mut Names, labels: &mut Labels) -> Option<Fact> {
    let missing = || Some(Fact { at: 0, kind: WhatCounted::Missing });
    let (event, preview, bytes) = match body.split_first() {
        Some((&EVENT, json)) => {
            let Ok(event) = serde_json::from_slice::<Event<'_>>(json) else { return missing() };
            (event, false, None)
        }
        Some((&OVERSIZED, json)) => {
            let Ok(Envelope { slim: Some(event), text_bytes }) = serde_json::from_slice(json) else { return missing() };
            (event, true, text_bytes)
        }
        _ => return missing(),
    };
    let at = event.at.as_millisecond();
    let kind = match event.event.as_str() {
        "changed" => {
            let change = event.change?;
            let (tokens, origin) = usage(change, turn_totals, names)?;
            WhatCounted::Request(Request { turn: event.turn.as_deref().map(|s| names.use_name(s)), tokens, origin })
        }
        "turn_ended" => {
            let report = event.end?.facts?.tokens?;
            let claude = matches!(report, TurnTokens::Claude { .. });
            let tokens = match report {
                TurnTokens::Codex {
                    input_tokens,
                    cached_input_tokens,
                    cache_write_input_tokens,
                    output_tokens,
                    ..
                } => inclusive(
                    input_tokens,
                    cached_input_tokens,
                    cache_write_input_tokens.unwrap_or_default(),
                    output_tokens,
                ),
                TurnTokens::Claude {
                    input_tokens,
                    cache_read_input_tokens,
                    cache_creation_input_tokens,
                    output_tokens,
                } => Tokens {
                    fresh: input_tokens,
                    read: cache_read_input_tokens,
                    write: cache_creation_input_tokens,
                    output: output_tokens,
                },
            };
            WhatCounted::Request(Request {
                turn: event.turn.as_deref().map(|s| names.use_name(s)),
                tokens,
                origin: Origin::Fallback { claude },
            })
        }
        "finished" => {
            let item = event.item?;
            match item.kind.as_str() {
                "compaction" => WhatCounted::Compaction,
                "tool" => {
                    let name = item.name.as_deref().unwrap_or("tool");
                    let name = match item.server.as_deref() {
                        None | Some("fastctx" | "mcp__fastctx" | "") => name.to_owned(),
                        Some(server) => format!("{server}/{name}"),
                    };
                    let status = item.outcome();
                    let duration_ms = item
                        .duration_ms
                        .or_else(|| u64::try_from(at.checked_sub(item.started_at?.as_millisecond())?).ok());
                    let text_bytes =
                        if preview { bytes } else { item.output.map(|parts| parts.iter().map(Part::bytes).sum()) };
                    let mut subject = item.does.as_ref().and_then(Action::label);
                    let mut machine = item.machine;
                    if matches!(name.as_str(), "read_media" | "prepare_media" | "computer_use")
                        && let Some(input) = item.input.as_ref()
                        && let Ok(media) = serde_json::from_str::<Media>(input.get())
                    {
                        machine = machine.or(media.machine);
                        subject = media
                            .path
                            .as_deref()
                            .map(crate::shown::short_path)
                            .or(media.attachment_id)
                            .or(media.action)
                            .map(|s| s.chars().take(100).collect());
                    }
                    WhatCounted::Tool(Tool {
                        name: names.use_name(&name.chars().take(128).collect::<String>()),
                        subject: subject.map(|s| labels.push(&s)),
                        machine: machine.map(|s| names.use_name(&s.chars().take(128).collect::<String>())),
                        status,
                        duration_ms,
                        text_bytes,
                    })
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Fact { at, kind })
}

fn inclusive(input: u64, cached: u64, created: u64, output: u64) -> Tokens {
    let read = cached.min(input);
    let write = created.min(input - read);
    Tokens { fresh: input - read - write, read, write, output }
}

fn usage(change: Change, turn_totals: bool, names: &mut Names) -> Option<(Tokens, Origin)> {
    let usage = change.usage?;
    match change.kind.as_str() {
        "usage" => {
            let total = &usage["total"];
            let count = total["totalTokens"].as_u64()?;
            let last = &usage["last"];
            let input = last["inputTokens"].as_u64()?;
            let output = last["outputTokens"].as_u64().unwrap_or(0);
            let whole_turn = turn_totals || usage["turnTotal"] == true;
            let counter = Counter::read(total, count);
            if count == 0 || (input == 0 && output == 0 && (whole_turn || !counter.complete())) {
                return None;
            }
            let tokens = inclusive(
                input,
                last["cachedInputTokens"].as_u64()?,
                last["cacheWriteInputTokens"].as_u64().unwrap_or(0),
                output,
            );
            // A minimal Codex total is not evidence of ACP. The host of
            // the conversation determines whether this is an aggregate.
            let origin = if whole_turn { Origin::Turn } else { Origin::Codex(counter) };
            Some((tokens, origin))
        }
        "model_response" | "message_usage" if !change.api_error => Some((
            Tokens {
                fresh: usage["input_tokens"].as_u64()?,
                read: usage["cache_read_input_tokens"].as_u64().unwrap_or(0),
                write: usage["cache_creation_input_tokens"].as_u64().unwrap_or(0),
                output: usage["output_tokens"].as_u64().unwrap_or(0),
            },
            if change.kind == "model_response" {
                Origin::Step(change.step?)
            } else {
                Origin::Claude(change.response.filter(|s| !s.is_empty()).map(|s| names.use_name(&s)))
            },
        )),
        _ => None,
    }
}
