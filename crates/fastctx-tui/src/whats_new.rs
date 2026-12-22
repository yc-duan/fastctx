//! This terminal's copy of the release pages, available without a hub.

use std::sync::OnceLock;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use serde::Deserialize;

use crate::app::Ctx;
use crate::design::Role;
use crate::kit::panel;
use crate::paint::{self, Row};
use crate::text;
use crate::words::{Lang, Words};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct Release {
    version: String,
    pages: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    zh: Text,
    en: Text,
}

#[derive(Deserialize)]
struct Text {
    title: String,
    body: String,
}

fn pages() -> &'static [Page] {
    static PAGES: OnceLock<Vec<Page>> = OnceLock::new();
    PAGES.get_or_init(|| {
        serde_json::from_str::<Release>(include_str!("../../../gui/src/whats-new/release.json"))
            .ok()
            .filter(|release| release.version == VERSION)
            .map(|mut release| {
                for page in &mut release.pages {
                    page.zh.body.retain(|c| c != '`');
                    page.en.body.retain(|c| c != '`');
                }
                release.pages
            })
            .unwrap_or_default()
    })
}

pub fn available() -> bool {
    !pages().is_empty()
}

pub fn title(words: &Words) -> &'static str {
    words.pick("本版本新功能", "What’s new")
}

#[derive(Default)]
pub struct Highlights {
    page: usize,
    top: usize,
    height: usize,
    last: usize,
}

impl Highlights {
    /// Return true when the user has closed the panel.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        let before = self.page;
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return true,
            KeyCode::Enter if self.top < self.last => self.top += self.height,
            KeyCode::Enter if before + 1 == pages().len() => return true,
            KeyCode::Right | KeyCode::Enter if before + 1 < pages().len() => self.page += 1,
            KeyCode::Left => self.page = before.saturating_sub(1),
            KeyCode::Home => self.page = 0,
            KeyCode::End => self.page = pages().len().saturating_sub(1),
            KeyCode::Up | KeyCode::Char('k') => self.top = self.top.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.top += 1,
            KeyCode::PageUp => self.top = self.top.saturating_sub(self.height),
            KeyCode::PageDown => self.top += self.height,
            _ => {}
        }
        self.top = if before == self.page { self.top.min(self.last) } else { 0 };
        false
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let words = &ctx.words;
        let look = &ctx.look;
        let Some(page) = pages().get(self.page) else { return };
        let copy = match words.lang {
            Lang::Zh => &page.zh,
            Lang::En => &page.en,
        };
        let width = usize::from(paint::column(area).width).max(1);
        let mut rows: Vec<Row> =
            text::wrap_plain(&copy.title, look.text(Role::Text).add_modifier(Modifier::BOLD), width)
                .into_iter()
                .map(Row::new)
                .collect();
        rows.push(Row::blank());
        rows.extend(text::wrap_plain(&copy.body, look.text(Role::Muted), width).into_iter().map(Row::new));
        let shape = panel::shape(area, 1, rows.len() as u16);
        self.height = usize::from(shape.body.height);
        self.last = rows.len().saturating_sub(self.height);
        self.top = self.top.min(self.last);
        panel::rise(ctx, frame, area, &shape);
        let buffer = frame.buffer_mut();
        let name = Line::from(Span::styled(format!("{}  {VERSION}", title(words)), look.text(Role::Accent)));
        let mut count = Line::default();
        if pages().len() > 1 {
            count = Line::from(Span::styled(format!("{}/{}", self.page + 1, pages().len()), look.text(Role::Faint)));
        }
        paint::line(buffer, shape.head.x, shape.head.y, shape.head.width, &name, &count, false, look);
        paint::rows(buffer, shape.body, &rows, self.top, None, look);
        let mut keys = vec![("Esc", words.kit_close())];
        if pages().len() > 1 {
            keys.push(("← →", words.pick("翻页", "Pages")));
        }
        if self.last > 0 {
            keys.push(("↑ ↓", words.key_scroll()));
        }
        paint::footer(buffer, shape.keys, look, &keys);
        panel::settle(ctx, frame, &shape);
    }
}
