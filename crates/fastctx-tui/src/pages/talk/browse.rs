//! Reading back through a conversation with a caret on one item: words
//! that went in, an answer, a tool. The up arrow leads here from the place
//! to type; the arrows move a line at a time through an item longer than
//! the view and on to the next where its end is in view; `[` and `]` go
//! from turn to turn. What can be done with the item under the caret is
//! said at the foot. Esc, or the down arrow past the last item, leads back
//! to the place to type.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::session::control::{Control, ControlKind};
use fastctx_types::session::{Content, Does};

use super::TalkPage;
use super::menu::Over;
use super::slash::After;
use crate::app::{Act, Ctx};
use crate::kit::panel::Confirm;
use crate::transcript::{Seen, commands};

impl TalkPage {
    /// The rows the item at `index` takes, its blank line aside: the first
    /// and the last, as the conversation was last drawn; none for an item
    /// that shows nothing.
    pub(super) fn rows(&self, index: usize) -> Option<(usize, usize)> {
        let (start, height, blank) = *self.laid.get(index)?;
        let lines = height - usize::from(blank);
        (lines > 0).then(|| (start + usize::from(blank), start + height - 1))
    }

    fn view_top(&self) -> usize {
        let bottom = self.last_total.saturating_sub(self.last_height);
        self.top.map_or(bottom, |top| top.min(bottom))
    }

    /// Shows from row `top`; at the end, the view follows what comes.
    fn view_from(&mut self, top: usize) {
        let bottom = self.last_total.saturating_sub(self.last_height);
        self.top = (top < bottom).then_some(top);
    }

    fn next_shown(&self, from: usize) -> Option<usize> {
        (from + 1..self.laid.len()).find(|index| self.rows(*index).is_some())
    }

    fn previous_shown(&self, from: usize) -> Option<usize> {
        (0..from).rev().find(|index| self.rows(*index).is_some())
    }

    /// The caret goes to the last item shown.
    pub(super) fn browse_from_end(&mut self) {
        self.cursor = self.previous_shown(self.laid.len());
    }

    /// Brings the item the caret is on into view: its first row at the
    /// view's top where `from_start`, else its last row at the foot; an
    /// item that fits is shown whole.
    pub(super) fn reveal(&mut self, from_start: bool) {
        let Some((first, last)) = self.cursor.and_then(|index| self.rows(index)) else { return };
        let (top, height) = (self.view_top(), self.last_height.max(1));
        if first >= top && last < top + height {
            return;
        }
        let fits = last - first < height;
        if fits || from_start {
            // Shown whole it keeps a line of what is above it in view.
            let lead = usize::from(fits && first > 0);
            self.view_from(if from_start || first < top { first - lead } else { (last + 1).saturating_sub(height) });
        } else {
            self.view_from((last + 1).saturating_sub(height));
        }
    }

    /// The first item of the turn before or after the caret's.
    fn turn_from(&self, from: usize, forward: bool) -> Option<usize> {
        let heard =
            |index: &usize| matches!(self.transcript.seen(*index), Seen::Heard { .. }) && self.rows(*index).is_some();
        if forward { (from + 1..self.laid.len()).find(heard) } else { (0..from).rev().find(heard) }
    }

    /// What the item under the caret says, to be copied.
    pub(super) fn copyable(&self, index: usize) -> Option<String> {
        match self.transcript.seen(index) {
            Seen::Heard { text, .. } | Seen::Message { text, .. } | Seen::Thinking { text } | Seen::Plan { text } => {
                (!text.trim().is_empty()).then(|| text.to_string())
            }
            Seen::Tool { tool, .. } => {
                // A command and what it printed; anything else, what it
                // gave back.
                let mut said = match &tool.does {
                    Does::Command { command, .. } => format!("$ {command}\n"),
                    _ => String::new(),
                };
                for part in &tool.output {
                    if let Content::Text { text } = part {
                        said.push_str(text);
                    }
                }
                (!said.trim().is_empty()).then_some(said)
            }
            Seen::Command { row, .. } => commands::said(row).map(str::to_string),
            Seen::Ended { .. } | Seen::Other => None,
        }
    }

    /// The turn the item under the caret belongs to, where the conversation
    /// can be forked through it (`fork`) or taken back to before it.
    fn turn_for(&self, index: usize, fork: bool) -> Option<String> {
        let offers = self.offers.as_ref()?;
        if !offers.controls.contains(&if fork { ControlKind::Fork } else { ControlKind::Rewind }) {
            return None;
        }
        let turn = match self.transcript.seen(index) {
            Seen::Heard { turn: Some(turn), sending: false, .. } => turn,
            Seen::Message { turn, .. } | Seen::Tool { turn, .. } | Seen::Ended { turn, .. } => turn,
            _ => return None,
        };
        // A host that keeps its own marks of where turns begin takes only
        // the turns it marked.
        let marked = offers.checkpoints.as_ref().is_none_or(|marks| {
            marks.iter().any(|mark| mark.turn == turn && if fork { mark.fork } else { mark.rewind })
        });
        marked.then(|| turn.to_string())
    }

    /// The words that began `turn`.
    fn words_of(&self, turn: &str) -> Option<String> {
        (0..self.transcript.len()).find_map(|index| match self.transcript.seen(index) {
            Seen::Heard { text, turn: Some(heard), .. } if heard == turn => Some(text.to_string()),
            _ => None,
        })
    }

    /// A key while the caret is on an item.
    pub(super) fn browse_key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let Some(at) = self.cursor else { return Act::Stay };
        // The item may have gone, or show nothing now: the nearest that
        // does takes the caret.
        let at = if self.rows(at).is_some() {
            at
        } else {
            match self.previous_shown(at.min(self.laid.len())).or_else(|| self.next_shown(0)) {
                Some(near) => near,
                None => {
                    self.cursor = None;
                    return Act::Stay;
                }
            }
        };
        self.cursor = Some(at);
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        let (first, last) = self.rows(at).unwrap_or((0, 0));
        let (top, height) = (self.view_top(), self.last_height.max(1));
        match key.code {
            KeyCode::Esc | KeyCode::Char('i') => {
                self.cursor = None;
                self.top = None;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if last >= top + height {
                    self.view_from(top + 1);
                } else if let Some(next) = self.next_shown(at) {
                    self.cursor = Some(next);
                    self.reveal(true);
                } else {
                    // Past the last item is the place to type.
                    self.cursor = None;
                    self.top = None;
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if first < top {
                    self.view_from(top - 1);
                } else if let Some(previous) = self.previous_shown(at) {
                    self.cursor = Some(previous);
                    self.reveal(false);
                }
            }
            KeyCode::PageDown | KeyCode::PageUp => {
                let down = key.code == KeyCode::PageDown;
                self.scroll_by(if down { 1 } else { -1 });
                // The caret stays where it is still in view, else takes
                // the first item in view.
                let top = self.view_top();
                if !(first < top + height && last >= top) {
                    let seen = (0..self.laid.len()).find(|index| {
                        self.rows(*index).is_some_and(|(first, last)| last >= top && first < top + height)
                    });
                    self.cursor = seen.or(self.cursor);
                }
            }
            KeyCode::Home => {
                let first = if self.rows(0).is_some() { Some(0) } else { self.next_shown(0) };
                self.cursor = first.or(self.cursor);
                self.view_from(0);
            }
            KeyCode::End => {
                self.browse_from_end();
                self.top = None;
            }
            KeyCode::Char(']') => {
                if let Some(next) = self.turn_from(at, true) {
                    self.cursor = Some(next);
                    self.reveal(true);
                }
            }
            KeyCode::Char('[') => {
                if let Some(previous) = self.turn_from(at, false) {
                    self.cursor = Some(previous);
                    self.reveal(true);
                }
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Left | KeyCode::Char(' ') => {
                let opens = match self.transcript.seen(at) {
                    Seen::Tool { .. } => true,
                    Seen::Command { row, .. } => commands::opens(row),
                    _ => false,
                };
                if opens {
                    self.transcript.toggle_open(at);
                } else if matches!(self.transcript.seen(at), Seen::Ended { .. }) {
                    self.open_turn(ctx, at);
                }
            }
            // A fork takes nothing away: it is made at once, and opens.
            KeyCode::Char('f') => {
                if let Some(turn) = self.turn_for(at, true) {
                    return self.control(Control::Fork { through: Some(turn), side: false }, After::Nothing);
                }
            }
            // Saying the words again, changed or as they were, takes the
            // turn and those after it away: asked first.
            KeyCode::Char('e') | KeyCode::Char('g') => {
                let again = key.code == KeyCode::Char('g');
                let heard = matches!(self.transcript.seen(at), Seen::Heard { .. });
                if again != heard
                    && let Some(turn) = self.turn_for(at, false)
                {
                    let said = self.words_of(&turn);
                    let (ask, go, after) = match (again, said) {
                        (true, Some(said)) => (words.rewind_again_ask(), words.rewind_again_go(), After::Resay(said)),
                        (true, None) => return Act::Stay,
                        (false, Some(said)) => (words.rewind_ask(), words.rewind_go(), After::Edit(said)),
                        (false, None) => (words.rewind_ask(), words.rewind_go(), After::Nothing),
                    };
                    self.over = Some(Over::Rewind(Confirm::new(go, ask, go), turn, Some(after)));
                }
            }
            KeyCode::Char('y') => {
                if let Some(text) = self.copyable(at) {
                    self.copied(ctx, &text);
                }
            }
            KeyCode::Char('.') => self.open_menu(ctx),
            KeyCode::Char('/') => self.find_open(),
            KeyCode::Char('n') => self.find_go(ctx, true),
            KeyCode::Char('N') => self.find_go(ctx, false),
            _ => {}
        }
        Act::Stay
    }

    /// The keys said at the foot while the caret is on an item.
    pub(super) fn browse_keys<'a>(&self, ctx: &'a Ctx) -> Vec<(&'a str, &'a str)> {
        let words = &ctx.words;
        let mut keys = Vec::new();
        if let Some(at) = self.cursor {
            match self.transcript.seen(at) {
                Seen::Tool { open, .. } => {
                    keys.push(("Enter", if open { words.key_fold_tool() } else { words.key_unfold_tool() }));
                }
                Seen::Command { row, open } if commands::opens(row) => {
                    keys.push(("Enter", if open { words.key_fold_tool() } else { words.key_unfold_tool() }));
                }
                Seen::Ended { .. } => keys.push(("Enter", words.turn_key_info())),
                _ => {}
            }
            if self.copyable(at).is_some() {
                keys.push(("y", words.key_copy()));
            }
            if self.turn_for(at, false).is_some() {
                if matches!(self.transcript.seen(at), Seen::Heard { .. }) {
                    keys.push(("e", words.key_say_again()));
                } else {
                    keys.push(("g", words.key_answer_again()));
                }
            }
            if self.turn_for(at, true).is_some() {
                keys.push(("f", words.key_fork_here()));
            }
        }
        keys.push(("/", words.viewer_find()));
        if self.found_before() {
            keys.push(("n N", words.find_key_next()));
        }
        keys.push(("[ ]", words.key_turns()));
        keys.push((".", words.key_menu()));
        keys.push(("Esc", words.key_back_to_typing()));
        keys
    }
}
