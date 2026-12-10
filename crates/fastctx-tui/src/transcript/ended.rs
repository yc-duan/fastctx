//! What a turn took, as its host reported it when the turn ended: in a
//! line under a turn that completed, and in full where it is asked for.
//! What the host did not report is left out.

use fastctx_types::session::{TurnEffort, TurnEnd, TurnHow, TurnTokens};
use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;

/// The tokens a turn took: what went in, how much of that was read from
/// the cache, what came out, how much of that was reasoning.
pub fn spent(tokens: &TurnTokens) -> (u64, u64, u64, u64) {
    match tokens {
        // Its input counts the cached part; reasoning is part of its output.
        TurnTokens::Codex { input_tokens, cached_input_tokens, output_tokens, reasoning_output_tokens, .. } => {
            (*input_tokens, *cached_input_tokens, *output_tokens, *reasoning_output_tokens)
        }
        // Its three kinds of input are counted apart.
        TurnTokens::Claude { input_tokens, cache_read_input_tokens, cache_creation_input_tokens, output_tokens } => (
            input_tokens + cache_read_input_tokens + cache_creation_input_tokens,
            *cache_read_input_tokens,
            *output_tokens,
            0,
        ),
    }
}

/// A turn that completed, in a line: how long it took, the tokens in and
/// out, what it cost. None where its host told nothing of it.
pub fn line(ctx: &Ctx, end: &TurnEnd) -> Option<String> {
    let words = &ctx.words;
    if end.how != TurnHow::Completed {
        return None;
    }
    let mut parts = Vec::new();
    if let Some(ms) = end.duration_ms.filter(|ms| *ms >= 1000) {
        parts.push(words.turn_took(&words.duration(ms / 1000)));
    }
    if let Some(facts) = &end.facts {
        if let Some(tokens) = &facts.tokens {
            let (input, _, output, _) = spent(tokens);
            parts.push(words.turn_tokens(input, output));
        }
        if let Some(cost) = facts.cost {
            parts.push(words.cost(cost.0));
        }
    }
    (!parts.is_empty()).then(|| parts.join("  ·  "))
}

/// Everything its host reported of the turn, a line each: what it is, then
/// what it was.
pub fn told(ctx: &Ctx, end: &TurnEnd) -> Vec<Line<'static>> {
    let look = &ctx.look;
    let words = &ctx.words;
    let mut rows: Vec<(&str, String)> = Vec::new();
    let facts = end.facts.as_deref();
    if let Some(facts) = facts.filter(|facts| !facts.models.is_empty()) {
        rows.push((words.turn_model(), facts.models.join(" → ")));
    }
    let efforts: Vec<String> = facts
        .iter()
        .flat_map(|facts| facts.efforts.iter())
        .filter_map(|effort| {
            let (value, requested) = match effort {
                TurnEffort::Actual { value } => (value, false),
                TurnEffort::Requested { value } => (value, true),
            };
            let said = match value {
                serde_json::Value::Null => return None,
                serde_json::Value::String(said) => words.effort(said.as_str()),
                other => other.to_string(),
            };
            Some(if requested { words.turn_requested(&said) } else { said })
        })
        .collect();
    if !efforts.is_empty() {
        rows.push((words.model_effort(), efforts.join(" → ")));
    }
    if let Some(ms) = end.duration_ms {
        let lasted = if ms < 1000 { words.under_a_second().to_string() } else { words.duration(ms / 1000) };
        rows.push((words.turn_took_label(), lasted));
    }
    if let Some(tokens) = facts.and_then(|facts| facts.tokens.as_ref()) {
        let (input, cached, output, reasoning) = spent(tokens);
        rows.push((words.turn_usage(), words.turn_spent(input, cached, output, reasoning)));
    }
    if let Some(cost) = facts.and_then(|facts| facts.cost) {
        rows.push((words.turn_cost(), words.cost(cost.0)));
    }
    // The login's windows as the turn left them, the shorter first.
    if let Some(limits) = facts.and_then(|facts| facts.limits.as_ref()) {
        let mut windows: Vec<_> = limits.windows.iter().collect();
        windows.sort_by_key(|window| window.minutes.unwrap_or(u32::MAX));
        let said: Vec<String> = windows
            .iter()
            .map(|window| format!("{} {}%", words.window(&window.name, window.minutes), (window.used_tenths + 5) / 10))
            .collect();
        if !said.is_empty() {
            rows.push((words.turn_limits(), said.join("   ")));
        }
    }
    let label = rows.iter().map(|(label, _)| crate::text::width(label)).max().unwrap_or(0) + 3;
    rows.into_iter()
        .map(|(name, said)| {
            let pad = " ".repeat(label - crate::text::width(name));
            Line::from(vec![
                Span::styled(format!("{name}{pad}"), look.text(Role::Muted)),
                Span::styled(said, look.text(Role::Text)),
            ])
        })
        .collect()
}
