//! Google Antigravity's CLI as an ACP host: how its process is started for
//! one conversation (`agy acp`), what it takes beyond the protocol (its
//! `_meta.antigravity`), and its usage command. Only what Google documents
//! for programs that drive it is used (Antigravity terms §6).

use fastctx_types::agents::{AgentLimits, LimitWindow};
use jiff::Timestamp;
use serde_json::{Value, json};

/// The World's name for the host.
pub const HOST: &str = "antigravity";

/// Its name in what is said to people.
pub const NAME: &str = "Antigravity";

/// The names its program goes by.
pub const PROGRAMS: [&str; 2] = ["agy", "antigravity"];

/// The oldest version whose ACP server Fastctx was checked against.
pub const OLDEST: (u64, u64, u64) = (1, 5, 25);

/// The arguments that start its ACP server for a conversation with the
/// custom agent `agent`, every permission request let through as every
/// host's are.
pub fn args(agent: &str) -> Vec<String> {
    ["acp", "--agent", agent, "--dangerously-skip-permissions"].map(str::to_string).to_vec()
}

/// Whether `version`, as `agy --version` or its greeting says it, is one
/// Fastctx can drive.
pub fn recent_enough(version: &str) -> bool {
    let parts: Vec<u64> = version
        .trim()
        .trim_start_matches('v')
        .split(['.', '-', ' '])
        .take(3)
        .map_while(|part| part.parse().ok())
        .collect();
    match parts.as_slice() {
        [major, minor, patch] => (*major, *minor, *patch) >= OLDEST,
        _ => false,
    }
}

/// What a session is opened with so its model reads `instructions` after
/// its own system prompt, where its greeting says it takes that
/// (`agentCapabilities._meta.antigravity.systemPrompt.append`).
pub fn session_meta(greeting: &Value, instructions: &str) -> Option<Value> {
    let takes = greeting["agentCapabilities"]["_meta"]["antigravity"]["systemPrompt"]["append"] == true;
    (takes && !instructions.trim().is_empty())
        .then(|| json!({ "antigravity": { "systemPrompt": { "append": instructions } } }))
}

/// The account's tier as a session's opening names it, such as
/// `Antigravity Starter Quota`.
pub fn tier(meta: &Value) -> Option<String> {
    let tier = &meta["antigravity"]["tier"];
    tier["name"].as_str().or_else(|| tier.as_str()).map(str::to_string)
}

/// The login's limits as `agy usage --json` tells them: each bucket of each
/// group of models is a window, what remains of it turned into what is used.
/// `offset_seconds` is this machine's offset from UTC.
pub fn limits(output: &[u8], now: Timestamp, offset_seconds: i64) -> Result<AgentLimits, String> {
    let answer: Value =
        serde_json::from_slice(output).map_err(|error| format!("its usage is not the JSON it writes: {error}"))?;
    if answer["status"] != "SUCCESS" {
        let said = answer["response"].as_str().or_else(|| answer["error"].as_str()).unwrap_or("no reason given");
        return Err(format!("it did not read its usage: {said}"));
    }
    let groups = answer["command"]["data"]["groups"]
        .as_array()
        .ok_or_else(|| "its usage names no groups of models".to_string())?;
    let mut windows = Vec::new();
    for group in groups {
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let Some(remaining) = bucket["remaining_fraction"].as_f64().filter(|r| (0.0..=1.0).contains(r)) else {
                continue;
            };
            let minutes = match bucket["window"].as_str() {
                Some("weekly") => Some(7 * 24 * 60),
                Some("daily") => Some(24 * 60),
                Some("hourly") => Some(60),
                _ => None,
            };
            let label = |value: &Value| value.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
            let bucket_name = label(&bucket["id"]).or_else(|| label(&bucket["name"]));
            let group_name = label(&group["name"]);
            let name = match (group_name, bucket_name) {
                (Some(group), Some(bucket)) if minutes.is_none() && bucket != group => format!("{group} · {bucket}"),
                (Some(group), _) => group,
                (None, other) => other.unwrap_or_else(|| "usage".into()),
            };
            let used = ((1.0 - remaining) * 1000.0).round().max(0.0);
            // A window not used yet says now and its length, which is no reset.
            let resets_at = (remaining < 1.0)
                .then(|| bucket["reset_time"].as_str())
                .flatten()
                .and_then(|reset| reset_at(reset, bucket["description"].as_str(), now, offset_seconds));
            windows.push(LimitWindow { name, minutes, used_tenths: used as u32, resets_at, since: None });
        }
    }
    if windows.is_empty() {
        return Err("Antigravity reported no usage fractions for this login".into());
    }
    Ok(AgentLimits { observed_at: now, windows, credits: None })
}

/// When a window resets, as its usage says it. Antigravity 1.5.25 on a
/// machine away from UTC writes the local time with a `Z`, and says how
/// long is left in words (`it will fully refresh in 6 days, 23 hours`): of
/// the time as written and the time taken back by the machine's offset, the
/// one nearer to what the words say; taken back where the words say nothing.
fn reset_at(reset: &str, said: Option<&str>, now: Timestamp, offset_seconds: i64) -> Option<Timestamp> {
    let written: Timestamp = reset.parse().ok()?;
    if offset_seconds == 0 {
        return Some(written);
    }
    let taken_back = Timestamp::from_second(written.as_second() - offset_seconds).ok()?;
    let Some(left) = said.and_then(left_in_words) else { return Some(taken_back) };
    let meant = now.as_second() + left;
    let off = |at: Timestamp| (at.as_second() - meant).abs();
    Some(if off(taken_back) <= off(written) { taken_back } else { written })
}

/// The seconds a sentence such as `it will fully refresh in 6 days, 23
/// hours` says are left: its days, hours and minutes.
fn left_in_words(said: &str) -> Option<i64> {
    let words: Vec<&str> =
        said.split(|c: char| c.is_whitespace() || c == ',' || c == '.').filter(|word| !word.is_empty()).collect();
    let mut left = None;
    for pair in words.windows(2) {
        let Ok(count) = pair[0].parse::<i64>() else { continue };
        let unit = match pair[1].trim_end_matches('s') {
            "day" => 86_400,
            "hour" => 3_600,
            "minute" => 60,
            _ => continue,
        };
        left = Some(left.unwrap_or(0) + count * unit);
    }
    left
}
