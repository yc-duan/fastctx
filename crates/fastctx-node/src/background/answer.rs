//! Per-request receipts stay with the login. The private organizer
//! receives the host's answer and the counters it displays, not thread IDs.
use fastctx_hosts::codex::background::{self, Charge};
use fastctx_types::session::TurnTokens;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
pub(crate) struct Answer {
    pub model: String,
    pub result: Result<(), String>,
    pub text: String,
    pub requests: u32,
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    #[serde(skip)]
    pub charges: Vec<Arc<Charge>>,
}

impl From<background::Answer> for Answer {
    fn from(raw: background::Answer) -> Self {
        let mut answer = Answer {
            model: raw.model,
            result: raw.result,
            text: raw.text,
            requests: raw.charges.len().try_into().unwrap_or(u32::MAX),
            input: 0,
            cached: 0,
            output: 0,
            charges: raw.charges,
        };
        for charge in &answer.charges {
            if let Some(TurnTokens::Codex { input_tokens, output_tokens, cached_input_tokens, .. }) = &charge.tokens {
                answer.input = answer.input.saturating_add(*input_tokens);
                answer.cached = answer.cached.saturating_add(*cached_input_tokens);
                answer.output = answer.output.saturating_add(*output_tokens);
            }
        }
        answer
    }
}
