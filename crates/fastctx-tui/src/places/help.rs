//! The keys, as F1 shows them from anywhere: those that work everywhere,
//! then those of each kind of page. Each page's own foot says what it takes
//! at that moment; this says it all in one place.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::{List, Sheet};
use crate::paint::{self, Row};
use crate::text;
use crate::view::View;

#[derive(Default)]
pub struct HelpPage {
    list: List,
}

impl View for HelpPage {
    fn is_help(&self) -> bool {
        true
    }

    fn key(&mut self, _ctx: &Ctx, key: KeyEvent) -> Act {
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::F(1) | KeyCode::Char('q') => Act::Back,
            _ => {
                // Every row is a line to read down to.
                self.list.key(&key, usize::MAX);
                Act::Stay
            }
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = paint::frame(area).body.width as usize;
        let sections = words.help_sections();
        let column =
            sections.iter().flat_map(|(_, keys)| keys.iter().map(|(key, _)| text::width(key))).max().unwrap_or(0) + 3;
        let mut rows = Vec::new();
        let mut item = 0;
        for (title, keys) in sections {
            paint::open_section(&mut rows, paint::section(title, look));
            for (key, what) in keys {
                let pad = column.saturating_sub(text::width(key));
                let said = text::fit(what, width.saturating_sub(column));
                rows.push(
                    Row::new(Line::from(vec![
                        Span::styled(format!("{key}{}", " ".repeat(pad)), look.text(Role::Text)),
                        Span::styled(said, look.text(Role::Muted)),
                    ]))
                    .item(item),
                );
                item += 1;
            }
        }
        self.list.clamp(item);
        let page = Sheet {
            place: None,
            crumbs: vec![words.help_title().to_string()],
            right: Line::default(),
            rows,
            keys: vec![("Esc", words.kit_back())],
            note: None,
        };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
    }
}
