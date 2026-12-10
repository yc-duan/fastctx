//! A file only a program of its own shows: a document, an archive, media,
//! a program. The page says what it is and where it is, and saves it here
//! or opens it with this computer's program for its kind.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::keep::{Keeping, Kept, Thing};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::{List, Sheet, field, quiet, wrong};
use crate::paint::Row;
use crate::text;
use crate::view::{Got, View};

pub struct OtherPage {
    /// The way to the page, without the file's own name.
    crumbs: Vec<String>,
    thing: Thing,
    keeping: Keeping,
    list: List,
}

impl OtherPage {
    pub fn new(crumbs: Vec<String>, thing: Thing) -> Self {
        Self { crumbs, thing, keeping: Keeping::default(), list: List::default() }
    }
}

impl View for OtherPage {
    fn typing(&self) -> bool {
        self.keeping.typing()
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        self.keeping.paste(&text);
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        if let Ok(kept) = got.downcast::<Kept>() {
            self.keeping.got(ctx, *kept);
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if let Some(act) = self.keeping.key(ctx, &key, Some(&self.thing)) {
            return act;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let thing = &self.thing;
        let muted = |said: String| vec![Span::styled(said, look.text(Role::Muted))];
        let mut rows = vec![Row::new(Line::from(crate::pages::title(ctx, thing.name.clone()))), Row::blank()];
        if let Some(place) = thing.place() {
            rows.push(field(ctx, words.file_where(), muted(place)));
        }
        let kind = thing.mime.clone().or_else(|| {
            let leaf = super::leaf(&thing.name);
            leaf.rsplit_once('.').map(|(_, ending)| ending.to_lowercase())
        });
        if let Some(kind) = kind {
            rows.push(field(ctx, words.file_kind(), muted(kind)));
        }
        if let Some(size) = thing.size {
            rows.push(field(ctx, words.file_size(), muted(text::size(size))));
        }
        rows.push(Row::blank());
        rows.push(Row::new(quiet(ctx, words.file_not_shown())));
        let mut keys = self.keeping.keys(ctx);
        keys.push(("Esc", words.kit_back()));
        let mut crumbs = self.crumbs.clone();
        crumbs.push(thing.name.clone());
        let note = self
            .keeping
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs, right: Line::default(), rows, keys, note };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
        self.keeping.draw(ctx, frame, area);
    }
}
