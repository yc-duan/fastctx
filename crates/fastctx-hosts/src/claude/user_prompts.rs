//! Committed user prompts, including prompts absorbed by a running
//! turn. Keep the host's message projection and checkpoint count intact.

use super::{EARLIER_FRAME, as_said, transcript::Transcript};

impl Transcript {
    /// User input represented by the current context, one delivery at a time.
    pub fn user_prompts(&self) -> impl Iterator<Item = &str> {
        self.context_messages
            .iter()
            .filter(|message| message["role"] == "user")
            .filter_map(|message| message["text"].as_str())
            .chain(self.delivered_prompts.iter().map(String::as_str))
            .flat_map(words)
    }
}

fn words(prompt: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = prompt;
    while let Some(body) = rest.strip_prefix(EARLIER_FRAME).and_then(|s| s.strip_prefix('\n')) {
        let Some((first, following)) = body.split_once("\n\nThe user then sent this message:\n") else {
            break;
        };
        words.extend(first.split("\n\nThe user also sent this message, before the one that follows:\n"));
        rest = following;
    }
    words.push(if words.is_empty() { as_said(rest) } else { rest });
    words
}
