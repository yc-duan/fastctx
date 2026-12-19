//! Decode notices already in an older inbox without reviving their producer.
use crate::{MachineName, SentinelId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentinelNotice {
    pub sentinel: SentinelId,
    pub generation: u64,
    pub machine: MachineName,
    pub at: Timestamp,
    pub due: Timestamp,
    pub condition: String,
    pub tell: String,
    pub event: Event,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Alarm { index: usize },
    Satisfied { reason: String, evidence: Vec<Observation> },
    Unable { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub id: String,
    pub at: i64,
    pub source: String,
    pub text: String,
    pub full_path: Option<String>,
}

/// The event remains stable on disk; lateness is calculated when it is read.
pub fn notification(observation: &SentinelNotice, now: jiff::Timestamp) -> String {
    let (what, reason, evidence) = match &observation.event {
        Event::Alarm { .. } => ("alarm time reached", "", &[][..]),
        Event::Satisfied { reason, evidence } => ("condition satisfied", reason.as_str(), evidence.as_slice()),
        Event::Unable { reason } => ("unable to watch", reason.as_str(), &[][..]),
    };
    let late = now.as_millisecond().saturating_sub(observation.due.as_millisecond()).max(0) / 1000;
    let mut text = format!(
        "=== sentinel {} on {}: {what} at {}; {late}s late ===\n",
        observation.sentinel, observation.machine, observation.at
    );
    if !observation.condition.is_empty() {
        text.push_str(&format!("Watching: {}\n", observation.condition));
    }
    if !observation.tell.is_empty() {
        text.push_str(&format!("Your note: {}\n", observation.tell));
    }
    if !reason.is_empty() {
        text.push_str(reason);
        text.push('\n');
    }
    for seen in evidence {
        let at = jiff::Timestamp::from_millisecond(seen.at).map_or_else(|_| seen.at.to_string(), |at| at.to_string());
        text.push_str(&format!("{} at {at}: {}\n", seen.source, seen.text.chars().take(2048).collect::<String>()));
        if let Some(path) = &seen.full_path {
            text.push_str(&format!("Full observation on {}: {path}\n", observation.machine));
        }
    }
    text
}
