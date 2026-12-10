//! Words looked for in a conversation: typed after `/` while it is read
//! back, the caret goes to the next item that holds them, and `n` and `N`
//! lead to the one after and the one before. A tool that holds them is
//! shown with its details, where the words are.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::text::{Line, Span};

use super::TalkPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::editor::Editor;
use crate::pages::quiet;
use crate::text;
use crate::transcript::Seen;

#[derive(Default)]
pub(super) struct Finding {
    /// The words as they are typed, while they are.
    typing: Option<Editor>,
    /// What was last looked for.
    words: String,
}

impl TalkPage {
    /// Begins looking, from the item the caret is on or from the end.
    pub(super) fn find_open(&mut self) {
        if self.cursor.is_none() {
            self.browse_from_end();
        }
        self.find.typing = Some(Editor::single().with(&self.find.words));
    }

    /// Whether the keys go to the words looked for.
    pub(super) fn finding(&self) -> bool {
        self.find.typing.is_some()
    }

    /// Whether there are words to look for again.
    pub(super) fn found_before(&self) -> bool {
        !self.find.words.is_empty()
    }

    pub(super) fn find_paste(&mut self, pasted: &str) {
        if let Some(typing) = &mut self.find.typing {
            typing.insert(&text::first_line(pasted));
        }
    }

    pub(super) fn find_key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let Some(typing) = &mut self.find.typing else { return Act::Stay };
        match key.code {
            KeyCode::Esc => self.find.typing = None,
            KeyCode::Enter => {
                self.find.words = typing.text().trim().to_string();
                self.find.typing = None;
                self.find_go(ctx, true);
            }
            _ => {
                typing.key(key);
            }
        }
        Act::Stay
    }

    /// Takes the caret to the next item that holds the words, or the one
    /// before; round the ends where there is none further.
    pub(super) fn find_go(&mut self, ctx: &Ctx, forward: bool) {
        let needle = self.find.words.to_lowercase();
        if needle.is_empty() {
            return;
        }
        // An item holds the words where what it shows does, or what it
        // says in full: a tool folded holds what its details would show.
        let shown = self.transcript.blocks(ctx, self.last_width.max(1));
        let holds: Vec<usize> = (0..self.transcript.len())
            .filter(|index| self.rows(*index).is_some())
            .filter(|index| {
                let drawn = shown.get(*index).is_some_and(|block| {
                    block.lines.iter().any(|line| {
                        let line: String = line.spans.iter().map(|span| span.content.as_ref()).collect();
                        line.to_lowercase().contains(&needle)
                    })
                });
                drawn || self.copyable(*index).is_some_and(|said| said.to_lowercase().contains(&needle))
            })
            .collect();
        let at = self.cursor.unwrap_or(0);
        let to = if forward {
            holds.iter().find(|&&index| index > at).or(holds.first())
        } else {
            holds.iter().rev().find(|&&index| index < at).or(holds.last())
        };
        let Some(&to) = to else {
            self.note = Some(quiet(ctx, ctx.words.kit_none_found()));
            return;
        };
        let place = holds.iter().position(|&index| index == to).unwrap_or(0) + 1;
        self.note = Some(quiet(ctx, ctx.words.find_found(place, holds.len())));
        if let Seen::Tool { open: false, .. } = self.transcript.seen(to) {
            self.transcript.toggle_open(to);
        }
        self.cursor = Some(to);
        self.reveal(true);
    }

    /// The line the words are typed on, and where the caret stands in it.
    pub(super) fn find_line(&self, ctx: &Ctx) -> Option<(Line<'static>, usize)> {
        let typing = self.find.typing.as_ref()?;
        let look = &ctx.look;
        let line = Line::from(vec![
            Span::styled("/ ", look.text(Role::Accent)),
            Span::styled(typing.text().to_string(), look.text(Role::Text)),
        ]);
        let (_, caret) = typing.layout(usize::MAX / 2, look.text(Role::Text));
        Some((line, 2 + caret.1))
    }
}
