//! When the host reports a turn's end before flushing its last row,
//! show the answer in place until that row gives it a permanent identity.
use super::{Item, Laid, Prose, Timestamp, Transcript, TurnEnd, TurnHow, Use};

const FROM_END: &str = "\0last-words";

impl Transcript {
    pub(super) fn ended(&mut self, turn: String, end: TurnEnd, at: Timestamp) {
        if self.items.iter().rev().any(|item| matches!(item, Item::Ended { turn: own, .. } if *own == turn)) {
            return;
        }
        let words = end.last_message.as_deref().filter(|s| !s.trim().is_empty());
        let mut answered = false;
        for item in &mut self.items {
            match item {
                Item::Tool { turn: own, ended, .. } if *own == turn => {
                    answered = false;
                    ended.get_or_insert((at, Use::Cut));
                }
                Item::Prose { turn: own, kind, text, writing, laid, .. } if *own == turn => {
                    if let Some(last) = words
                        && matches!(kind, Prose::Message)
                    {
                        if *writing && !text.is_empty() && last.starts_with(text.as_str()) && last.len() > text.len() {
                            *text = last.to_owned();
                            laid.changed();
                        }
                        answered |= last.trim() == text.trim();
                    }
                    *writing = false;
                }
                _ => {}
            }
        }
        self.changed();
        if let Some(words) = words
            && !answered
        {
            self.push(Item::Prose {
                at,
                item: FROM_END.into(),
                turn: turn.clone(),
                kind: Prose::Message,
                text: words.to_owned(),
                writing: false,
                laid: Laid::default(),
                took: None,
            });
        }
        // Replace a matching live warning with the final diagnostic.
        if end.how == TurnHow::Failed
            && let Some(Item::Health { health, failed_turn: Some(own) }) = self.items.last()
            && own == &turn
            && end.reason.as_ref() == Some(&health.text)
        {
            self.items.pop();
        }
        self.push(Item::Ended { turn, end });
    }

    /// A named message takes the placeholder's place. An unnamed one
    /// already shown from the end needs no further processing.
    pub(super) fn replaces_end(&mut self, turn: &str, id: &str, text: &str) -> bool {
        let Some(i) = self.position(turn, FROM_END) else { return false };
        if !matches!(&self.items[i], Item::Prose { text: shown, .. } if shown.trim() == text.trim()) {
            return false;
        }
        if !id.is_empty() && id != FROM_END {
            self.renamed(turn, FROM_END, id);
        }
        true
    }
}
