//! The readings a conversation's host gives of its requests, kept as its
//! events come: each request's input, by what was read from the cache,
//! written to it and neither, and its output; with the tools that finished,
//! to tell which came before which request. Shown on the usage page
//! (`places::side::usage`), and a turn's own facts where its end is asked.

use fastctx_types::session::{Happened, SessionChange, SessionEvent, What};
use jiff::Timestamp;

use super::TalkPage;
use super::menu::Over;
use crate::app::{Act, Ctx};
use crate::kit::panel::{Item, Menu};
use crate::pages::Page;
use crate::places::side::usage::{Step, UsagePage};
use crate::transcript::{Seen, ended};

#[derive(Default)]
pub(super) struct Steps {
    /// Each request by what tells it apart, in the order they were made.
    rows: Vec<(String, Step)>,
    /// When each tool finished, and its name.
    tools: Vec<(Timestamp, String)>,
    /// The model its host last said it answered with.
    model: Option<String>,
}

impl Steps {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Takes what `event` tells of a request or of a tool.
    pub(super) fn event(&mut self, event: &SessionEvent) {
        match &event.happened {
            // A row of Claude's record: told again as it is completed, the
            // later telling stands.
            Happened::Changed {
                change: SessionChange::MessageUsage { response, model, api_error: false, usage, .. },
                ..
            } => {
                let count = |key: &str| usage.get(key).and_then(|count| count.as_u64()).unwrap_or(0);
                let step = Step {
                    at: event.at,
                    model: model.clone(),
                    fresh: count("input_tokens"),
                    read: count("cache_read_input_tokens"),
                    write: count("cache_creation_input_tokens"),
                    output: count("output_tokens"),
                    tools: Vec::new(),
                };
                let key = response.clone().unwrap_or_else(|| event.at.to_string());
                match self.rows.iter_mut().find(|(known, _)| *known == key) {
                    Some((_, known)) => *known = Step { at: known.at, ..step },
                    None => self.rows.push((key, step)),
                }
            }
            // Codex's running total with its last request: one total, one
            // request, its input counting what was cached.
            Happened::Changed { change: SessionChange::Usage { usage }, .. } => {
                let Some(last) = usage.get("last") else { return };
                let total = usage.pointer("/total/totalTokens").and_then(|total| total.as_u64()).unwrap_or(0);
                let key = format!("total:{total}");
                if self.rows.iter().any(|(known, _)| *known == key) {
                    return;
                }
                let count = |key: &str| last.get(key).and_then(|count| count.as_u64()).unwrap_or(0);
                let (input, read, write) =
                    (count("inputTokens"), count("cachedInputTokens"), count("cacheWriteInputTokens"));
                let step = Step {
                    at: event.at,
                    model: self.model.clone().unwrap_or_default(),
                    fresh: input.saturating_sub(read + write),
                    read,
                    write,
                    output: count("outputTokens"),
                    tools: Vec::new(),
                };
                self.rows.push((key, step));
            }
            Happened::Changed { change: SessionChange::ModelResponse { usage: Some(usage), .. }, .. } => {
                self.model = Some(usage.model.clone());
            }
            Happened::Finished { item, .. } => {
                if let What::Tool(tool) = &item.what {
                    self.tools.push((event.at, tool.name.clone()));
                }
            }
            _ => {}
        }
    }

    /// The requests, the earliest first, each with the tools that finished
    /// since the one before it.
    pub(super) fn steps(&self) -> Vec<Step> {
        let mut before: Option<Timestamp> = None;
        self.rows
            .iter()
            .map(|(_, step)| {
                let tools = self
                    .tools
                    .iter()
                    .filter(|(at, _)| before.is_none_or(|before| *at > before) && *at <= step.at)
                    .map(|(_, name)| name.clone())
                    .collect();
                before = Some(step.at);
                Step { tools, ..step.clone() }
            })
            .collect()
    }
}

impl TalkPage {
    /// The page of what the conversation uses.
    pub(super) fn open_usage(&self, ctx: &Ctx) -> Act {
        let page = UsagePage::new(self.beside(ctx), self.steps.steps(), self.transcript.context());
        Act::Push(Page::View(Box::new(page)))
    }

    /// Everything its host reported of the turn whose end the caret is on.
    pub(super) fn open_turn(&mut self, ctx: &Ctx, index: usize) {
        let Seen::Ended { end, .. } = self.transcript.seen(index) else { return };
        let told = ended::told(ctx, end);
        if told.is_empty() {
            return;
        }
        let close = vec![Item::new(ctx.words.kit_close(), ())];
        self.over = Some(Over::Told(Menu::new(ctx.words.turn_info(), close).saying(told)));
    }
}
