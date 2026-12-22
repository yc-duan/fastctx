//! Host-calculated per-thread deltas, including child and ephemeral title threads.
use super::ledger::Entry;
use crate::Node;
use fastctx_types::ResidentId;
use fastctx_types::residents::About;
use fastctx_types::session::{Happened, SessionChange, SessionEvent, TurnTokens};
use fastctx_types::usage_calls::{CallOutcome, CallPhase, CallSource, CallTiming};
use serde::Deserialize;
use std::io;
use std::path::Path;

#[derive(Deserialize)]
struct Counted {
    thread: String,
    model: Option<String>,
    service_tier: Option<String>,
    #[serde(default)]
    effort: Option<String>,
    tokens: Option<TurnTokens>,
    #[serde(default)]
    turn: Option<String>,
    #[serde(default)]
    background: bool,
    #[serde(default)]
    request: Option<Request>,
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    sequence: Option<u64>,
    timing: CallTiming,
    outcome: CallOutcome,
    phase: CallPhase,
}

pub(super) fn measured(
    node: &Node,
    path: &Path,
    id: &ResidentId,
    about: &About,
    event: &SessionEvent,
) -> io::Result<bool> {
    if let Happened::TurnEnded { turn, .. } = &event.happened {
        let mut pending = node.usage.unpriced.lock();
        if pending.get(id) == Some(turn) {
            pending.remove(id);
        }
        return Ok(false);
    }
    let mut happened = &event.happened;
    let mut agent = None;
    while let Happened::Changed { change: SessionChange::AgentEvent { agent_id: child, happened: inner, .. }, .. } =
        happened
    {
        agent = Some(child.clone());
        happened = inner;
    }
    let Happened::Changed { turn, change: SessionChange::Usage { usage } } = happened else {
        return Ok(false);
    };
    let Some(counted) = usage.get("counted") else {
        return Ok(false);
    };
    let counted: Counted = serde_json::from_value(counted.clone()).map_err(io::Error::other)?;
    let tokens = counted.tokens.as_ref().map(super::tokens_of).unwrap_or_default();
    if tokens.total() == 0 && counted.request.is_none() {
        return Ok(false);
    }
    let key = match counted.request.as_ref().and_then(|r| r.sequence) {
        Some(sequence) => format!("{}:{}:{sequence}", counted.thread, event.at),
        None => format!("{}:{}", counted.thread, event.at),
    };
    let mut unpriced = false;
    let changed = super::with_book(node, path, |book| {
        if book.keys.contains_key(&key) {
            return Ok(false);
        }
        let model = counted.model.or_else(|| about.model.clone()).unwrap_or_default();
        let codex_rate = book
            .subscription
            .as_ref()
            .filter(|_| counted.tokens.is_some())
            .map(|_| node.usage.prices.quote(&model, counted.service_tier.as_deref()));
        unpriced =
            !counted.background && tokens.total() > 0 && codex_rate.as_ref().is_some_and(|rate| rate.rates.is_none());
        book.commit(
            path,
            Entry::Tokens {
                at: event.at,
                who: super::who(about),
                with: super::with(about),
                model,
                tokens,
                key: Some(key),
                call: Some(super::calls::Detail {
                    conversation: Some(id.clone()),
                    acting: about.acting.clone(),
                    turn: counted.turn.or_else(|| turn.clone()),
                    source: if counted.background {
                        CallSource::Background
                    } else if agent.is_some() {
                        CallSource::Agent
                    } else {
                        CallSource::Main
                    },
                    agent,
                    effort: counted.effort,
                    timing: counted.request.as_ref().map(|r| r.timing.clone()).unwrap_or(CallTiming {
                        started_at: None,
                        first_at: None,
                        ended_at: event.at,
                        approximate: true,
                    }),
                    outcome: counted.request.as_ref().map_or(CallOutcome::Completed, |r| r.outcome),
                    phase: counted.request.as_ref().map_or(CallPhase::Finished, |r| r.phase),
                    observed: counted.tokens.is_some(),
                    codex_rate,
                    purpose: None,
                }),
            },
        )?;
        Ok(true)
    })?;
    if unpriced && let Some(active) = node.residents.now(id).and_then(|now| now.turn) {
        node.usage.unpriced.lock().insert(id.clone(), active);
    }
    Ok(changed)
}
