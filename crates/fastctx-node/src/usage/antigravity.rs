//! An Antigravity turn's tokens as the answers to its prompts counted them,
//! taken into the login's ledger as its turn ends; its own numbers alone,
//! priced at nothing.

use std::io;
use std::path::Path;

use fastctx_types::ResidentId;
use fastctx_types::residents::About;
use fastctx_types::session::{Happened, SessionEvent, TurnEffort, TurnHow};
use fastctx_types::usage_calls::{CallOutcome, CallPhase, CallSource, CallTiming};

use super::ledger::Entry;
use crate::Node;

pub(super) fn measured(
    node: &Node,
    path: &Path,
    id: &ResidentId,
    about: &About,
    event: &SessionEvent,
) -> io::Result<bool> {
    let Happened::TurnEnded { turn, end } = &event.happened else { return Ok(false) };
    let Some(facts) = end.facts.as_deref() else { return Ok(false) };
    let Some(counted) = facts.tokens.as_ref() else { return Ok(false) };
    let tokens = super::tokens_of(counted);
    if tokens.total() == 0 {
        return Ok(false);
    }
    let key = format!("{}:{turn}", about.session.as_deref().unwrap_or_default());
    let started_at = end
        .duration_ms
        .and_then(|ms| i64::try_from(ms).ok())
        .and_then(|ms| event.at.checked_sub(jiff::SignedDuration::from_millis(ms)).ok());
    let effort = facts.efforts.iter().find_map(|effort| match effort {
        TurnEffort::Actual { value } | TurnEffort::Requested { value } => value.as_str().map(str::to_string),
    });
    super::with_book(node, path, |book| {
        if book.keys.contains_key(&key) {
            return Ok(false);
        }
        book.commit(
            path,
            Entry::Tokens {
                at: event.at,
                who: super::who(about),
                with: super::with(about),
                model: facts.models.last().cloned().or_else(|| about.model.clone()).unwrap_or_default(),
                tokens,
                key: Some(key),
                call: Some(super::calls::Detail {
                    conversation: Some(id.clone()),
                    acting: about.acting.clone(),
                    turn: Some(turn.clone()),
                    source: CallSource::Main,
                    agent: None,
                    effort,
                    timing: CallTiming { started_at, first_at: None, ended_at: event.at, approximate: true },
                    outcome: match end.how {
                        TurnHow::Completed => CallOutcome::Completed,
                        TurnHow::Interrupted => CallOutcome::Interrupted,
                        TurnHow::Failed => CallOutcome::Failed,
                        TurnHow::Other(_) => CallOutcome::Unknown,
                    },
                    phase: CallPhase::Finished,
                    observed: true,
                    codex_rate: None,
                    purpose: None,
                }),
            },
        )?;
        Ok(true)
    })
}
