//! Subscription quota equivalents. Rates are fixed on the receipt so an
//! update cannot change an old charge. Purchase credits and API invoices
//! have different rules and are not inferred from a subscription window.
mod catalog;

pub(super) use catalog::Prices;
use fastctx_types::usage::{KindsUsd, Tokens, Usd};
use fastctx_types::usage_calls::CodexRate;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Subscription {
    pub base: Usd,
    pub since: Timestamp,
}

fn undated(model: &str) -> &str {
    let Some(cut) = model.len().checked_sub(11) else { return model };
    let Some(date) = model.get(cut..) else { return model };
    if date.bytes().enumerate().all(|(i, c)| if matches!(i, 0 | 5 | 8) { c == b'-' } else { c.is_ascii_digit() }) {
        &model[..cut]
    } else {
        model
    }
}

fn speed(model: &str, tier: Option<&str>) -> u8 {
    match tier {
        Some("fast" | "priority") => match model {
            "gpt-6.1-terra" | "gpt-6.1-sol" | "gpt-6-astra" | "gpt-6-sol" | "gpt-6-luna" => 25,
            _ => 20,
        },
        Some("ultrafast") => match model {
            "gpt-6-astra" | "gpt-6.1-sol" => 80,
            _ => 60,
        },
        _ => 10,
    }
}

impl Prices {
    pub(super) fn quote(&self, model: &str, tier: Option<&str>) -> CodexRate {
        let base = undated(model);
        CodexRate {
            rates: self.rates(model, base),
            multiplier: if base == "gpt-6.3-astra" { 1 } else { 3 },
            speed_tenths: speed(base, tier),
        }
    }
}

/// Distribute a single rounding over the four disjoint token components.
/// Codex subscription cache writes carry the ordinary input rate.
pub(super) fn amount(rate: &CodexRate, tokens: &Tokens) -> Option<(Usd, KindsUsd)> {
    let [input, read, output] = rate.rates?;
    let factor = u128::from(rate.multiplier) * u128::from(rate.speed_tenths);
    let mut total = 0u128;
    let mut rounded = 0u64;
    let mut add = |n: u64, unit: u32| {
        total += u128::from(n) * u128::from(unit) * factor;
        let current = ((total + 5000) / 10000).min(u128::from(u64::MAX)) as u64;
        let part = current - rounded;
        rounded = current;
        Usd(part)
    };
    let kinds = KindsUsd {
        input: add(tokens.input, input),
        cache_read: add(tokens.cache_read, read),
        cache_write: add(tokens.cache_write, input),
        output: add(tokens.output.saturating_add(tokens.reasoning), output),
    };
    Some((Usd(rounded), kinds))
}
