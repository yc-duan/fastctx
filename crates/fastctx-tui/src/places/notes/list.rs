//! The notes of the histories a place shows, listed: each under its name
//! and when it last changed, what it covers beneath; the latest changed
//! first, those taken down after the rest and dimmer. `/` narrows them by
//! their names and what they cover.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::history::{Catalog, HistoryCall, HistoryReply, HistoryRevision};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::note::NotePage;
use super::{History, Shelf};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::kit::find;
use crate::pages::{List, Page, Sheet, quiet, sheet, title, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Got, Sub, View};

/// A history's documents as they now stand, or why they could not be read.
struct Came {
    history: usize,
    catalog: Result<Catalog, String>,
}

pub struct NotesPage {
    shelf: Shelf,
    /// Each history's documents: none until it first answers.
    catalogs: Vec<Option<Result<Catalog, String>>>,
    list: List,
    /// What narrows the list, while it is typed and after.
    narrow: Option<Editor>,
    /// Whether the keys go to what narrows it.
    narrowing: bool,
}

impl NotesPage {
    pub fn new(shelf: Shelf) -> Self {
        let catalogs = shelf.histories.iter().map(|_| None).collect();
        Self { shelf, catalogs, list: List::default(), narrow: None, narrowing: false }
    }

    /// The documents listed, in their order: which history each is of.
    fn items(&self) -> Vec<(usize, &HistoryRevision)> {
        let query = self.narrow.as_ref().map(|narrow| narrow.text().to_string()).unwrap_or_default();
        let mut items = Vec::new();
        for (at, catalog) in self.catalogs.iter().enumerate() {
            let Some(Ok(catalog)) = catalog else { continue };
            let mut documents: Vec<&HistoryRevision> = catalog
                .documents
                .iter()
                .filter(|one| find::score(&query, &format!("{} {}", one.name, one.description)).is_some())
                .collect();
            documents.sort_by(|a, b| a.retired.cmp(&b.retired).then(b.author.stamp.at.cmp(&a.author.stamp.at)));
            items.extend(documents.into_iter().map(|one| (at, one)));
        }
        items
    }

    fn open(&self, history: &History, name: Option<String>) -> Act {
        let mut crumbs = self.shelf.crumbs.clone();
        crumbs.push(String::new());
        Act::Push(Page::View(Box::new(NotePage::new(crumbs, history.clone(), name))))
    }
}

impl View for NotesPage {
    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top {
            return Vec::new();
        }
        self.shelf
            .histories
            .iter()
            .enumerate()
            .map(|(history, one)| {
                let scope = one.scope.clone();
                Sub::new(format!("notes:{history}"), move |world, tell| async move {
                    loop {
                        // A node that follows histories tells each change;
                        // one that does not is asked again every while.
                        if let Ok(mut watch) = world.watch_history(scope.clone()).await {
                            while let Ok(catalog) = watch.next().await {
                                if !tell.tell(Came { history, catalog: Ok(catalog) }) {
                                    return;
                                }
                            }
                        }
                        let catalog = match world.history(HistoryCall::List { scope: scope.clone() }).await {
                            Ok(HistoryReply::Catalog { catalog }) => Ok(catalog),
                            Ok(other) => Err(format!("{other:?}")),
                            Err(error) => Err(error.to_string()),
                        };
                        if !tell.tell(Came { history, catalog }) {
                            return;
                        }
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                })
            })
            .collect()
    }

    fn typing(&self) -> bool {
        self.narrowing
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        if let Ok(came) = got.downcast::<Came>()
            && let Some(slot) = self.catalogs.get_mut(came.history)
        {
            // A history that was read stays as read while a later asking
            // fails: the list is not emptied by a line that broke.
            if came.catalog.is_ok() || !matches!(slot, Some(Ok(_))) {
                *slot = Some(came.catalog);
            }
        }
        Act::Stay
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        if self.narrowing
            && let Some(narrow) = &mut self.narrow
        {
            narrow.insert(&text::first_line(&text));
            self.list.selected = 0;
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let count = self.items().len();
        if self.narrowing {
            match key.code {
                KeyCode::Esc => {
                    self.narrow = None;
                    self.narrowing = false;
                }
                KeyCode::Enter | KeyCode::Down | KeyCode::Up => self.narrowing = false,
                _ => {
                    if let Some(narrow) = &mut self.narrow
                        && !matches!(narrow.key(&key), Edit::Unhandled)
                    {
                        self.list.selected = 0;
                    }
                }
            }
            return Act::Stay;
        }
        if self.list.key(&key, count) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Enter => {
                let chosen = self.items().get(self.list.selected).map(|(history, one)| (*history, one.name.clone()));
                match chosen {
                    Some((history, name)) => self.open(&self.shelf.histories[history], Some(name)),
                    None => Act::Stay,
                }
            }
            KeyCode::Char('z') => {
                let index = self.items().get(self.list.selected).map_or(0, |(at, _)| *at);
                let Some(history) = self.shelf.histories.get(index) else { return Act::Stay };
                let mut crumbs = self.shelf.crumbs.clone();
                if !history.title.is_empty() {
                    crumbs.push(history.title.clone());
                }
                let source = fastctx_client::archive::Source::Notes { scope: history.scope.clone() };
                crate::places::archive::open(ctx, crumbs, source)
            }
            KeyCode::Char('n') => match self.shelf.histories.first() {
                Some(history) => self.open(history, None),
                None => Act::Stay,
            },
            KeyCode::Char('/') => {
                self.narrow.get_or_insert_with(Editor::single);
                self.narrowing = true;
                Act::Stay
            }
            KeyCode::Esc if self.narrow.is_some() => {
                self.narrow = None;
                Act::Stay
            }
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = paint::column(area).width as usize;
        let items = self.items();
        let mut rows = Vec::new();
        if let Some(narrow) = &self.narrow {
            let mark = Span::styled("/ ", look.text(if self.narrowing { Role::Accent } else { Role::Faint }));
            rows.push(Row::new(Line::from(vec![mark, Span::styled(narrow.text().to_string(), look.text(Role::Text))])));
            rows.push(Row::blank());
        }
        let several = self.shelf.histories.len() > 1;
        let mut item = 0;
        for (at, history) in self.shelf.histories.iter().enumerate() {
            let own: Vec<&HistoryRevision> = items.iter().filter(|(of, _)| *of == at).map(|(_, one)| *one).collect();
            let state = self.catalogs[at].as_ref();
            // A history after the first is said only where it holds
            // something, or could not be read.
            if at > 0 && own.is_empty() && !matches!(state, Some(Err(_))) {
                continue;
            }
            if several || !history.title.is_empty() {
                let said = if own.is_empty() {
                    history.title.clone()
                } else {
                    format!("{}  {}", history.title, words.notes_count(own.len())).trim().to_string()
                };
                paint::open_section(&mut rows, paint::section(&said, look));
            }
            match state {
                None => rows.push(Row::new(quiet(ctx, words.notes_reading()))),
                Some(Err(why)) => {
                    rows.push(Row::new(wrong(ctx, format!("{}：{}", words.notes_unreadable(), text::first_line(why)))))
                }
                Some(Ok(_)) if own.is_empty() => rows.push(Row::new(quiet(
                    ctx,
                    if self.narrow.is_some() { words.kit_none_found() } else { words.notes_none() },
                ))),
                Some(Ok(_)) => {}
            }
            for one in own {
                let mut left = vec![if one.retired {
                    Span::styled(one.name.clone(), look.text(Role::Faint))
                } else {
                    title(ctx, one.name.clone())
                }];
                if one.retired {
                    left.push(Span::styled(format!("   {}", words.note_retired()), look.text(Role::Faint)));
                }
                let when = Span::styled(words.ago(one.author.stamp.at, ctx.now), look.text(Role::Faint));
                rows.push(Row::new(Line::from(left)).right(when).item(item));
                let about_role = if one.retired { Role::Faint } else { Role::Muted };
                let about = text::fit(&one.description, width.saturating_sub(2));
                rows.extend(paint::indented(
                    vec![Line::from(Span::styled(about, look.text(about_role)))],
                    2,
                    Some(item),
                ));
                rows.push(Row::blank());
                item += 1;
            }
        }
        self.list.clamp(item);
        let mut crumbs = self.shelf.crumbs.clone();
        crumbs.push(words.notes().to_string());
        let keys = if self.narrowing {
            vec![("Enter", words.kit_confirm()), ("Esc", words.kit_cancel())]
        } else {
            vec![
                ("Enter", words.key_read_note()),
                ("n", words.key_new_note()),
                ("z", words.pick("导出这组笔记", "Export notes")),
                ("/", words.key_narrow()),
                ("Esc", words.kit_back()),
            ]
        };
        let page = Sheet { place: None, crumbs, right: Line::default(), rows, keys, note: None };
        sheet(ctx, frame, area, &page, &mut self.list);
        if self.narrowing
            && let Some(narrow) = &self.narrow
        {
            let parts = paint::frame(area);
            let (_, caret) = narrow.layout(width.saturating_sub(2), look.text(Role::Text));
            frame.set_cursor_position(ratatui::layout::Position::new(parts.body.x + 2 + caret.1 as u16, parts.body.y));
        }
    }
}
