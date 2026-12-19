//! Apply display fields only when the terminal settles the running turn.
//! A late replay can still add readers but cannot replace a newer answer.

use fastctx_types::residents::{LAST_SAID_CHARS, LastEnd, Now, Trouble};
use fastctx_types::session::{TurnEnd, TurnHow};
use jiff::Timestamp;

pub(crate) struct Outcome {
    ended: LastEnd,
    said: Option<String>,
    trouble: Option<Trouble>,
    heard_user: bool,
}

impl Outcome {
    pub(crate) fn new(at: Timestamp, end: &TurnEnd, trouble: Option<Trouble>, heard_user: bool) -> Self {
        let preview = |text: &str| crate::turns::opening(text, LAST_SAID_CHARS);
        let how = match &end.how {
            TurnHow::Other(name) => TurnHow::Other(preview(name)),
            how => how.clone(),
        };
        let reason = end.reason.as_deref().map(preview).filter(|line| !line.is_empty());
        Self {
            ended: LastEnd { at, how, reason, compacted: false },
            said: end.last_message.as_deref().map(preview).filter(|line| !line.is_empty()),
            trouble,
            heard_user,
        }
    }

    pub(super) fn publish(mut self, turn: &str, now: &mut Now) {
        now.last_turn = Some(turn.to_string());
        now.last_heard_user = Some(self.heard_user);
        if now.asked.as_ref().is_some_and(|asked| asked.waits) {
            now.asked = None;
        }
        now.last_said = self.said;
        now.last_compacted &= now.last_said.is_none();
        self.ended.compacted = now.last_compacted;
        now.last_end = Some(Box::new(self.ended));
        now.trouble = self.trouble;
    }
}
