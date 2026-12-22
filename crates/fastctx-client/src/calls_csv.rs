//! Export exactly the financial rows visible to this reader. A cursor,
//! unlike a page number, stays anchored while newer calls are appended.

use crate::{Error, World};
use fastctx_platform::{Staged, task::blocking};
use fastctx_types::{
    AgentName,
    access::Written,
    usage_calls::{CALLS_MOST, CallCursor, UsageCall, UsageCallsQuery},
};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub struct Part {
    pub csv: String,
    pub count: usize,
    pub next: Option<CallCursor>,
    pub total: Option<u64>,
}

const HEADER: &str = "\u{feff}ended_at,started_at,first_at,approximate,hub,account,model,effort,fast_billing,source,purpose,agent,conversation,turn,input,cache_read,cache_write,output,reasoning,usd_micros,outcome,phase,cursor_at,cursor_key,codex_quota_micros,codex_model_factor,codex_speed_factor\r\n";

fn field(out: &mut String, text: &str) {
    // Spreadsheet applications can evaluate a formula even in quotes.
    out.push('"');
    if text.trim_start().starts_with(['=', '+', '-', '@']) || text.starts_with(['\r', '\n', '\t']) {
        out.push('\'');
    }
    for c in text.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
}

fn name(value: &impl Serialize) -> String {
    serde_json::to_value(value).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

fn row(out: &mut String, call: &UsageCall) {
    let timing = &call.timing;
    let tokens = call.tokens.as_ref();
    let number = |value: Option<u64>| value.map(|n| n.to_string()).unwrap_or_default();
    let values = [
        timing.ended_at.to_string(),
        timing.started_at.map(|at| at.to_string()).unwrap_or_default(),
        timing.first_at.map(|at| at.to_string()).unwrap_or_default(),
        timing.approximate.to_string(),
        call.who.as_ref().map(|who| who.hub.to_string()).unwrap_or_default(),
        call.who.as_ref().map(|who| who.account.to_string()).unwrap_or_default(),
        call.model.clone().unwrap_or_default(),
        call.effort.clone().unwrap_or_default(),
        name(&call.fast),
        name(&call.source),
        call.purpose.clone().unwrap_or_default(),
        call.agent.clone().unwrap_or_default(),
        call.conversation.as_ref().map(ToString::to_string).unwrap_or_default(),
        call.turn.clone().unwrap_or_default(),
        number(tokens.map(|t| t.input)),
        number(tokens.map(|t| t.cache_read)),
        number(tokens.map(|t| t.cache_write)),
        number(tokens.map(|t| t.output)),
        number(tokens.map(|t| t.reasoning)),
        number(call.usd.filter(|_| call.codex_rate.is_none()).map(|usd| usd.0)),
        name(&call.outcome),
        name(&call.phase),
        call.cursor.at.to_string(),
        call.cursor.key.clone(),
        number(call.usd.filter(|_| call.codex_rate.is_some()).map(|usd| usd.0)),
        number(call.codex_rate.as_ref().map(|rate| u64::from(rate.multiplier))),
        call.codex_rate.as_ref().map(|rate| (f32::from(rate.speed_tenths) / 10.0).to_string()).unwrap_or_default(),
    ];
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        field(out, value);
    }
    out.push_str("\r\n");
}

/// Request a count once, then read strictly older rows at each step.
pub async fn part(
    world: &World,
    machine: Written,
    agent: AgentName,
    dir: PathBuf,
    mut query: UsageCallsQuery,
) -> Result<Part, Error> {
    let cursor = query.before.clone();
    query.page = cursor.is_none().then_some(0);
    query.size = Some(CALLS_MOST);
    let page = world.agent_calls(machine, agent, dir, query).await?;
    let mut csv = if cursor.is_none() { HEADER.to_owned() } else { String::new() };
    let mut prior = cursor.as_ref();
    for call in &page.rows {
        if prior.is_some_and(|before| call.cursor >= *before) {
            return Err(Error::Other("the ledger did not advance past the last exported call".into()));
        }
        row(&mut csv, call);
        prior = Some(&call.cursor);
    }
    if page.next.is_some() && (page.rows.is_empty() || page.next.as_ref() != prior) {
        return Err(Error::Other("the ledger returned an inconsistent page boundary".into()));
    }
    Ok(Part { csv, count: page.rows.len(), next: page.next, total: page.total })
}

/// Publish a complete export to a new local path, or leave it untouched.
pub async fn save(
    world: &World,
    machine: Written,
    agent: AgentName,
    dir: PathBuf,
    mut query: UsageCallsQuery,
    path: &Path,
) -> Result<u64, Error> {
    let path = path.to_owned();
    let mut staging = blocking(move || Staged::create(&path, Some(0o600))).await?;
    query.before = None;
    let mut count = 0u64;
    let mut total = None;
    loop {
        let chunk = part(world, machine.clone(), agent.clone(), dir.clone(), query.clone()).await?;
        if count == 0 {
            total = chunk.total;
        }
        count += chunk.count as u64;
        staging = blocking(move || {
            staging.write_all(chunk.csv.as_bytes())?;
            Ok::<_, std::io::Error>(staging)
        })
        .await?;
        let Some(next) = chunk.next else { break };
        query.before = Some(next);
    }
    if total.is_some_and(|n| n != count) {
        return Err(Error::Other("the selected ledger rows changed during export; try again".into()));
    }
    blocking(move || staging.commit_new()).await?;
    Ok(count)
}
