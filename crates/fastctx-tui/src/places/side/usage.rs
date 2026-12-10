//! What a conversation uses: how full its context is, its login's limits as
//! its host last read them, what it has cost, and the context of each
//! request its host made, the latest first: how large it was, how it
//! changed from the one before, how much of it was read from the cache,
//! and the tools that finished in between. A drop of more than a tenth is
//! a compaction.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::access::Written;
use fastctx_types::session::control::Usage;
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Of;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::bar::bar;
use crate::kit::scroll::Scroll;
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};
use crate::words::clock;

/// One request its host made, as the host counted it.
#[derive(Clone)]
pub struct Step {
    pub at: Timestamp,
    pub model: String,
    /// Input that was neither read from the cache nor written to it.
    pub fresh: u64,
    pub read: u64,
    pub write: u64,
    pub output: u64,
    /// The tools that finished since the request before it.
    pub tools: Vec<String>,
}

impl Step {
    /// Everything the request was given.
    pub fn context(&self) -> u64 {
        self.fresh + self.read + self.write
    }
}

/// What its node says of the conversation's usage now.
struct Came(Result<Option<Box<Usage>>, String>);

pub struct UsagePage {
    of: Of,
    /// Its requests, the earliest first.
    steps: Vec<Step>,
    /// How full its context is, as its events last told.
    context: Option<(u64, Option<u64>)>,
    usage: Option<Box<Usage>>,
    read: bool,
    scroll: Scroll,
}

/// A whole number with its thousands set apart.
fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

impl UsagePage {
    pub fn new(of: Of, steps: Vec<Step>, context: Option<(u64, Option<u64>)>) -> Self {
        Self { of, steps, context, usage: None, read: false, scroll: Scroll::default() }
    }

    fn rows(&self, ctx: &Ctx, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut rows = Vec::new();
        let cells = (width / 3).clamp(10, 40);
        let muted = look.text(Role::Muted);
        // The context: from its node's answer, else as its events told.
        let context = self
            .usage
            .as_ref()
            .and_then(|usage| usage.context.as_ref())
            .map(|context| (context.used, context.window))
            .or(self.context);
        if let Some((used, window)) = context {
            paint::open_section(&mut rows, paint::section(words.usage_context(), look));
            let mut line = Vec::new();
            match window.filter(|window| *window > 0) {
                Some(window) => {
                    line.extend(bar(ctx, used as f64 / window as f64, cells));
                    line.push(Span::styled(format!("  {}%", used * 100 / window), look.text(Role::Text)));
                    line.push(Span::styled(format!("   {} / {}", grouped(used), grouped(window)), muted));
                }
                None => line.push(Span::styled(format!("{} token", grouped(used)), look.text(Role::Text))),
            }
            rows.push(Row::new(Line::from(line)));
        }
        if let Some(usage) = &self.usage {
            if !usage.limits.is_empty() {
                let read = usage.limits_at.map(|at| words.usage_read(&words.ago(at, ctx.now))).unwrap_or_default();
                let title = paint::section(words.usage_limits(), look);
                paint::open_section(&mut rows, title.right(Line::from(Span::styled(read, look.text(Role::Faint)))));
            }
            for limit in &usage.limits {
                let percent = limit.used_percent.as_ref().and_then(|number| number.as_f64());
                // Past its reset, what was read of the window no longer holds.
                let reset = limit.resets_at.filter(|at| *at <= ctx.now).is_some();
                let mut line = vec![Span::styled(format!("{:<8}", words.window(&limit.name, None)), muted)];
                match percent.filter(|_| !reset) {
                    Some(percent) => {
                        line.extend(bar(ctx, percent / 100.0, cells));
                        line.push(Span::styled(format!("  {}%", percent.round()), look.text(Role::Text)));
                    }
                    None if reset => line.push(Span::styled(words.limit_reset(), look.text(Role::Faint))),
                    None => {}
                }
                let resets = limit
                    .resets_at
                    .filter(|at| *at > ctx.now)
                    .map(|at| words.usage_resets(&clock(at, ctx.now)))
                    .unwrap_or_default();
                rows.push(Row::new(Line::from(line)).right(Line::from(Span::styled(resets, look.text(Role::Faint)))));
            }
            if let Some(cost) = usage.cost_usd.as_ref().and_then(|cost| cost.as_f64()) {
                paint::open_section(&mut rows, paint::section(words.usage_cost(), look));
                let micro = (cost * 1_000_000.0).round().max(0.0) as u64;
                rows.push(Row::new(Span::styled(words.cost(micro), look.text(Role::Text))));
            }
        }
        // Each request, the latest first.
        paint::open_section(&mut rows, paint::section(words.usage_steps(), look));
        if self.steps.is_empty() {
            rows.push(Row::new(Span::styled(words.usage_steps_none(), look.text(Role::Faint))));
            return rows;
        }
        let column = |said: &str, cells: usize| {
            let room = cells.saturating_sub(text::width(said));
            format!("{}{said}", " ".repeat(room))
        };
        let head = format!(
            "{:<8}{}{}{}{}   {}",
            words.usage_col_time(),
            column(words.usage_col_context(), 11),
            column(words.usage_col_change(), 11),
            column(words.usage_col_hit(), 10),
            column(words.usage_col_output(), 9),
            words.usage_col_tools(),
        );
        rows.push(Row::new(Span::styled(head, look.text(Role::Faint))));
        for (index, step) in self.steps.iter().enumerate().rev() {
            let context = step.context();
            let before = index.checked_sub(1).map(|before| self.steps[before].context());
            let (change, compacted) = match before {
                Some(before) if context >= before => (format!("+{}", grouped(context - before)), false),
                // Down by more than a tenth, the context was compacted.
                Some(before) => (format!("−{}", grouped(before - context)), (before - context) * 10 > before),
                None => (String::new(), false),
            };
            let hit = if context > 0 { format!("{}%", step.read * 100 / context) } else { String::new() };
            let mut line = vec![
                Span::styled(format!("{:<8}", clock(step.at, ctx.now)), muted),
                Span::styled(column(&grouped(context), 11), look.text(Role::Text)),
                Span::styled(column(&change, 11), look.text(if compacted { Role::Caution } else { Role::Muted })),
                Span::styled(column(&hit, 10), muted),
                Span::styled(column(&grouped(step.output), 9), muted),
                Span::raw("   "),
            ];
            if compacted {
                line.push(Span::styled(format!("{}  ", words.usage_compacted()), look.text(Role::Caution)));
            }
            // The tools that finished before it, each named once.
            let mut named: Vec<(String, usize)> = Vec::new();
            for tool in &step.tools {
                match named.iter_mut().find(|(name, _)| name == tool) {
                    Some((_, count)) => *count += 1,
                    None => named.push((tool.clone(), 1)),
                }
            }
            let tools: Vec<String> = named
                .into_iter()
                .map(|(name, count)| if count > 1 { format!("{name} ×{count}") } else { name })
                .collect();
            line.push(Span::styled(tools.join("  "), look.text(Role::Faint)));
            rows.push(Row::new(paint::fit_line(&Line::from(line), width)));
        }
        rows
    }
}

impl View for UsagePage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        let resident = self.of.address.resident.clone();
        let machine = Written::from(&self.of.address.machine);
        vec![Ask::new(move |world| async move {
            Came(match world.offers(resident, Some(machine)).await {
                Ok((_, offers)) => Ok(offers.usage.map(Box::new)),
                Err(error) => Err(error.to_string()),
            })
        })]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        self.read = true;
        if let Ok(usage) = came.0 {
            self.usage = usage;
        }
        Act::Stay
    }

    fn key(&mut self, _ctx: &Ctx, key: KeyEvent) -> Act {
        if self.scroll.key(&key) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(words.usage_title().to_string());
        let rows = self.rows(ctx, parts.body.width as usize);
        let buffer = frame.buffer_mut();
        let right = if self.read {
            Line::default()
        } else {
            Line::from(Span::styled(words.lines_reading(), look.text(Role::Faint)))
        };
        paint::header(buffer, parts.header, look, &crumbs, &right);
        let body = Rect { height: parts.body.height + 1, ..parts.body };
        self.scroll.draw(ctx, buffer, body, &rows);
        paint::footer(buffer, parts.footer, look, &[("↑↓", words.key_scroll()), ("Esc", words.kit_back())]);
    }
}
