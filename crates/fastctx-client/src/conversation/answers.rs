//! A host can report the end of a turn before it flushes its last message.
//! A one-pass reader cannot replace text it has already printed.

use fastctx_types::session::TurnEnd;
use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet};

type Fingerprint = [u8; 32];

fn fingerprint(text: &str) -> Fingerprint {
    Sha256::digest(text.trim().as_bytes()).into()
}

/// Match the end to messages after the last tool in that turn. Keep only
/// fingerprints across pages, never a second copy of the answer.
#[derive(Default)]
pub struct Answers {
    messages: HashMap<String, HashSet<Fingerprint>>,
    early: HashMap<String, Fingerprint>,
}

impl Answers {
    /// A tool separates a progress report from the eventual answer.
    pub fn tool(&mut self, turn: &str) {
        self.messages.remove(turn);
    }

    /// Whether to print a message. Only one occurrence can replace the
    /// words already printed from the turn's end.
    pub fn message(&mut self, turn: &str, text: &str) -> bool {
        let words = fingerprint(text);
        if self.early.get(turn) == Some(&words) {
            self.early.remove(turn);
            return false;
        }
        self.messages.entry(turn.to_owned()).or_default().insert(words);
        true
    }

    /// The answer if only the turn's end has delivered it so far.
    pub fn end<'a>(&mut self, turn: &str, end: &'a TurnEnd) -> Option<&'a str> {
        let seen = self.messages.remove(turn);
        let text = end.last_message.as_deref().filter(|text| !text.trim().is_empty())?;
        let words = fingerprint(text);
        if seen.is_some_and(|set| set.contains(&words)) || self.early.contains_key(turn) {
            return None;
        }
        self.early.insert(turn.to_owned(), words);
        Some(text)
    }
}
