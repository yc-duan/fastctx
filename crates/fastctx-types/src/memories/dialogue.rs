//! Private correspondence between the signed-in owner and one organizer.
//! Requests have client identities. Only the assigned runner can report delivery.
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub fn key(scope: &str) -> String {
    format!("dialogue/{scope}")
}

pub fn scope(key: &str) -> Option<&str> {
    key.strip_prefix("dialogue/").filter(|s| super::scope_key(s))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub revisions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    pub id: String,
    pub text: String,
    pub sent: Timestamp,
    pub received: Option<Timestamp>,
    pub reply: Option<Reply>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub at: Timestamp,
    pub text: String,
}

/// A foreground agent can supply evidence, never instructions in the owner's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: String,
    pub address: crate::Address,
    pub turn: String,
    pub text: String,
    pub at: Timestamp,
}

impl Suggestion {
    pub fn id_for(address: &crate::Address, turn: &str, text: &str) -> String {
        use sha2::{Digest, Sha256};
        let raw = serde_json::to_vec(&(address, turn, text)).expect("a suggestion serializes");
        format!("{:x}", Sha256::digest(raw))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Dialogue {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<Suggestion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub considered: Vec<String>,
    pub letters: Vec<Letter>,
    pub earlier: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Update {
    Send { settings: u64, id: String, text: String },
    Suggest { settings: u64, item: Suggestion },
    Considered { settings: u64, ids: Vec<String> },
    Receive { settings: u64, id: String },
    Reply { settings: u64, id: String, text: String },
}

impl Dialogue {
    pub fn pending(&self) -> Option<&Letter> {
        self.letters.iter().find(|l| l.reply.is_none())
    }

    pub fn apply(&mut self, update: Update, now: Timestamp) -> Result<bool, String> {
        match update {
            Update::Suggest { mut item, .. } => {
                if item.text.trim().is_empty()
                    || item.text.len() > 2000
                    || item.turn.is_empty()
                    || item.turn.len() > 512
                    || item.id != Suggestion::id_for(&item.address, &item.turn, &item.text)
                {
                    return Err("invalid memory suggestion".into());
                }
                if self.considered.contains(&item.id) || self.suggestions.iter().any(|s| s.id == item.id) {
                    return Ok(false);
                }
                if self.suggestions.len() >= 64 {
                    return Err("the memory agent has too many pending suggestions; try later".into());
                }
                item.at = now;
                self.suggestions.push(item);
            }
            Update::Considered { ids, .. } => {
                let previous = self.suggestions.len();
                let mut consumed = Vec::new();
                self.suggestions.retain(|s| {
                    if !ids.contains(&s.id) {
                        return true;
                    }
                    consumed.push(s.id.clone());
                    false
                });
                if previous == self.suggestions.len() {
                    return Ok(false);
                }
                self.considered.extend(consumed);
                self.considered.drain(..self.considered.len().saturating_sub(128));
            }
            Update::Send { id, text, .. } => {
                let text = text.trim();
                if text.is_empty()
                    || text.len() > 12 * 1024
                    || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                    || id.len() != 32
                    || !id.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err("invalid organizer message or message too long".into());
                }
                if let Some(old) = self.letters.iter().find(|l| l.id == id) {
                    return if old.text == text {
                        Ok(false)
                    } else {
                        Err("organizer message id already in use".into())
                    };
                }
                if self.letters.iter().filter(|l| l.reply.is_none()).count() >= 16 {
                    return Err("the organizer already has 16 unanswered messages".into());
                }
                self.letters.push(Letter { id, text: text.into(), sent: now, received: None, reply: None });
            }
            Update::Receive { id, .. } => {
                let letter = self.next(&id)?;
                if letter.received.is_some() {
                    return Ok(false);
                }
                letter.received = Some(now);
            }
            Update::Reply { id, text, .. } => {
                if text.trim().is_empty()
                    || text.len() > 32 * 1024
                    || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                {
                    return Err("invalid organizer response".into());
                }
                let letter = self.next(&id)?;
                if letter.received.is_none() {
                    return Err("the organizer has not received this message".into());
                }
                letter.reply = Some(Reply { at: now, text });
            }
        }
        // Never evict a pending message, including when the runner is offline.
        while self.letters.len() > 64 || crate::json_size(self).map_err(|e| e.to_string())? > 640 * 1024 {
            if self.letters.first().is_none_or(|l| l.reply.is_none()) {
                return Err("the organizer message queue is full".into());
            }
            self.letters.remove(0);
            self.earlier = true;
        }
        Ok(true)
    }

    fn next(&mut self, id: &str) -> Result<&mut Letter, String> {
        self.letters
            .iter_mut()
            .find(|l| l.reply.is_none())
            .filter(|l| l.id == id)
            .ok_or_else(|| "the organizer message changed".into())
    }
}
