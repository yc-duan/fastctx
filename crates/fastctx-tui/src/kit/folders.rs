//! A folder on some machine, chosen by walking its folders: a panel risen
//! from the screen's foot lists those in the folder it is at, a few typed
//! letters narrow them, Enter goes into one and the first line takes the
//! folder itself. A path pasted is gone to. The page that opens it sends
//! what it asks and hands it what comes back.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::Written;
use fastctx_types::focus::{Folder, Folders};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use std::sync::Arc;

use super::{find, panel};
use crate::app::Ctx;
use crate::design::Role;
use crate::editor::Editor;
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got};

/// The folders of one folder came: in place of those listed, or after them.
struct Listed {
    ticket: Arc<()>,
    folders: Result<Box<Folders>, String>,
    after: bool,
}

/// What a key did to the panel.
pub enum Picked {
    Nothing,
    /// Left with nothing chosen.
    Left,
    /// This folder; nothing where the machine as a whole was chosen.
    Took(Option<String>),
    /// Something to ask of the World first.
    Ask(Ask),
}

/// What the keys are on.
enum Item<'a> {
    /// The folder listed itself, or the machine as a whole.
    This,
    Folder(&'a Folder),
    File(&'a Folder),
    /// More of them, not read yet.
    More,
}

pub struct FolderPick {
    title: String,
    machine: Written,
    ticket: Arc<()>,
    files: bool,
    /// The folder listed and those in it; none until the first answer.
    at: Option<Box<Folders>>,
    reading: bool,
    failed: Option<String>,
    /// Folders the system hides are listed too.
    hidden: bool,
    /// The machine as a whole may be chosen, with no folder.
    whole: bool,
    find: Editor,
    selected: usize,
    top: usize,
}

impl FolderPick {
    /// A panel for choosing a folder on `machine`, begun at `start` or at
    /// the places a choice starts from, with what it first asks.
    pub fn new(title: impl Into<String>, machine: Written, start: Option<String>, whole: bool) -> (Self, Ask) {
        Self::begin(title.into(), machine, start, whole, false)
    }

    /// Choose a regular file, keeping folder-only pickers unchanged.
    pub fn files(title: impl Into<String>, machine: Written) -> (Self, Ask) {
        Self::begin(title.into(), machine, None, false, true)
    }

    fn begin(title: String, machine: Written, start: Option<String>, whole: bool, files: bool) -> (Self, Ask) {
        let mut pick = Self {
            title,
            ticket: Arc::new(()),
            files,
            machine,
            at: None,
            reading: false,
            failed: None,
            hidden: false,
            whole,
            find: Editor::single(),
            selected: 0,
            top: 0,
        };
        let ask = pick.list(start, None);
        (pick, ask)
    }

    fn list(&mut self, path: Option<String>, cursor: Option<String>) -> Ask {
        self.reading = true;
        self.failed = None;
        self.ticket = Arc::new(());
        let ticket = self.ticket.clone();
        let files = self.files;
        let machine = self.machine.clone();
        let after = cursor.is_some();
        Ask::new(move |world| async move {
            let folders = world.directory_page(Some(machine), path, cursor, files).await;
            Listed { ticket, folders: folders.map(Box::new).map_err(|error| error.to_string()), after }
        })
    }

    /// Takes what came back for it; gives back what was not its own.
    pub fn got(&mut self, got: Got) -> Result<(), Got> {
        let listed = got.downcast::<Listed>()?;
        if !Arc::ptr_eq(&listed.ticket, &self.ticket) {
            return Ok(());
        }
        self.reading = false;
        match (listed.folders, listed.after, &mut self.at) {
            (Ok(more), true, Some(at)) => {
                at.folders.extend(more.folders);
                if let (Some(files), Some(extra)) = (&mut at.files, more.files) {
                    files.extend(extra);
                }
                at.next_cursor = more.next_cursor;
                at.truncated = more.truncated;
            }
            (Ok(folders), _, _) => {
                self.at = Some(folders);
                self.failed = None;
                self.find.clear();
                self.selected = 0;
                self.top = 0;
            }
            (Err(why), after, at) => {
                if after && let Some(at) = at {
                    at.next_cursor = None;
                }
                self.failed = Some(why);
            }
        }
        Ok(())
    }

    /// The folder listed can be taken, or the machine as a whole.
    fn takes_this(&self) -> bool {
        !self.files && self.at.as_ref().is_some_and(|at| at.path.is_some() || self.whole)
    }

    /// What is listed: the folder itself, those in it that answer what is
    /// typed, and a line for those not read yet.
    fn items(&self) -> Vec<Item<'_>> {
        let Some(at) = &self.at else { return Vec::new() };
        let query = self.find.text();
        let mut items = Vec::new();
        if self.takes_this() && query.is_empty() {
            items.push(Item::This);
        }
        let mut folders: Vec<(u32, &Folder)> = at
            .folders
            .iter()
            .filter(|folder| self.hidden || !folder.hidden || !query.is_empty())
            .filter_map(|folder| Some((find::score(query, &folder.name)?, folder)))
            .collect();
        if !query.is_empty() {
            folders.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        }
        items.extend(folders.into_iter().map(|(_, folder)| Item::Folder(folder)));
        if self.files {
            let mut files = at
                .files
                .iter()
                .flatten()
                .filter(|file| self.hidden || !file.hidden || !query.is_empty())
                .filter_map(|file| Some((find::score(query, &file.name)?, file)))
                .collect::<Vec<_>>();
            if !query.is_empty() {
                files.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            }
            items.extend(files.into_iter().map(|(_, file)| Item::File(file)));
        }
        if at.next_cursor.is_some() {
            items.push(Item::More);
        }
        items
    }

    /// A path pasted is gone to; anything else is typed.
    pub fn paste(&mut self, pasted: &str) -> Option<Ask> {
        let path = text::first_line(pasted).trim().trim_matches('"').to_string();
        let absolute = path.starts_with('/') || path.starts_with('~') || path.chars().nth(1) == Some(':');
        if absolute {
            return Some(self.list(Some(path), None));
        }
        self.find.insert(&path);
        self.selected = 0;
        None
    }

    pub fn key(&mut self, _ctx: &Ctx, key: &KeyEvent) -> Picked {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let count = self.items().len();
        let last = count.saturating_sub(1);
        // Up from the folder listed: to the one that holds it, or back to
        // the places a choice starts from.
        let up = |pick: &mut Self| match pick.at.as_ref().filter(|at| at.path.is_some()) {
            Some(at) => {
                let parent = at.parent.clone();
                Picked::Ask(pick.list(parent, None))
            }
            None => Picked::Nothing,
        };
        match key.code {
            KeyCode::Esc if !self.find.is_empty() => {
                self.find.clear();
                self.selected = 0;
            }
            KeyCode::Esc => return Picked::Left,
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(8),
            KeyCode::PageDown => self.selected = (self.selected + 8).min(last),
            KeyCode::Left => return up(self),
            KeyCode::Backspace if self.find.is_empty() => return up(self),
            KeyCode::Char('h') if control => {
                self.hidden = !self.hidden;
                self.selected = 0;
            }
            KeyCode::Tab if !self.files => {
                if let Some(Item::Folder(folder)) = self.items().get(self.selected) {
                    return Picked::Took(Some(folder.path.clone()));
                }
            }
            KeyCode::Char('r') if control => {
                let path = self.at.as_ref().and_then(|at| at.path.clone());
                return Picked::Ask(self.list(path, None));
            }
            KeyCode::Enter | KeyCode::Right if !self.reading => {
                let (path, cursor) = match self.items().get(self.selected) {
                    Some(Item::This) if key.code == KeyCode::Enter => {
                        return Picked::Took(self.at.as_ref().and_then(|at| at.path.clone()));
                    }
                    Some(Item::Folder(folder)) => (Some(folder.path.clone()), None),
                    Some(Item::File(file)) => return Picked::Took(Some(file.path.clone())),
                    Some(Item::More) => match &self.at {
                        Some(at) => (at.path.clone(), at.next_cursor.clone()),
                        None => return Picked::Nothing,
                    },
                    _ => return Picked::Nothing,
                };
                return Picked::Ask(self.list(path, cursor));
            }
            _ if control => {}
            _ => {
                self.find.key(key);
                self.selected = 0;
            }
        }
        Picked::Nothing
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut rows = Vec::new();
        for (index, item) in self.items().iter().enumerate() {
            let row = match item {
                Item::This => {
                    let said = match self.at.as_ref().and_then(|at| at.path.as_ref()) {
                        Some(_) => words.folders_this(),
                        None => words.folders_whole(),
                    };
                    Row::new(Span::styled(said, look.text(Role::Accent)))
                }
                Item::Folder(folder) => {
                    let role = if folder.hidden { Role::Muted } else { Role::Text };
                    // A place a choice starts from is named by its whole path.
                    let name =
                        if folder.name == folder.path { folder.name.clone() } else { format!("{}/", folder.name) };
                    Row::new(Span::styled(name, look.text(role)))
                }
                Item::File(file) => {
                    let role = if file.hidden { Role::Muted } else { Role::Text };
                    Row::new(Span::styled(file.name.clone(), look.text(role)))
                }
                Item::More => Row::new(Span::styled(words.folders_more(), look.text(Role::Muted))),
            };
            rows.push(row.item(index));
        }
        self.selected = self.selected.min(rows.len().saturating_sub(1));
        if let Some(reason) = &self.failed {
            rows.insert(0, Row::new(Span::styled(text::first_line(reason), look.text(Role::Wrong))));
        } else if self.reading {
            rows.insert(0, Row::new(Span::styled(words.lines_reading(), look.text(Role::Faint))));
        } else if self.files && self.at.as_ref().is_some_and(|at| at.files.is_none()) {
            rows.insert(0, Row::new(Span::styled(words.folders_legacy(), look.text(Role::Caution))));
        } else if rows.is_empty() {
            let text = if !self.find.is_empty() {
                words.kit_none_found()
            } else if self.files {
                words.folders_empty()
            } else {
                words.folders_none()
            };
            rows.push(Row::new(Span::styled(text, look.text(Role::Faint))));
        }
        let shape = panel::shape(area, 3, rows.len().min(u16::MAX as usize) as u16);
        panel::rise(ctx, frame, area, &shape);
        let buffer = frame.buffer_mut();
        let (x, width) = (shape.head.x, shape.head.width);
        let title = Line::from(vec![
            Span::styled(self.title.clone(), look.text(Role::Text).add_modifier(Modifier::BOLD)),
            Span::styled(format!("  {}", self.machine), look.text(Role::Muted)),
        ]);
        paint::line(buffer, x, shape.head.y, width, &title, &Line::default(), false, look);
        // Where it is: the folder listed, or that these are where to begin.
        let here = match self.at.as_ref().map(|at| at.path.clone()) {
            Some(Some(path)) => path,
            Some(None) => words.folders_start().to_string(),
            None => String::new(),
        };
        let here = Line::from(Span::styled(text::fit(&here, width as usize), look.text(Role::Muted)));
        paint::line(buffer, x, shape.head.y + 1, width, &here, &Line::default(), false, look);
        let mut typed = vec![Span::styled("› ", look.text(Role::Accent))];
        if self.find.is_empty() {
            typed.push(Span::styled(words.kit_find(), look.text(Role::Faint)));
        } else {
            typed.push(Span::styled(self.find.text().to_string(), look.text(Role::Text)));
        }
        paint::line(buffer, x, shape.head.y + 2, width, &Line::from(typed), &Line::default(), false, look);
        let height = shape.body.height as usize;
        let cursor = rows.iter().position(|row| row.item == Some(self.selected));
        let at = if self.failed.is_some() || self.reading { 0 } else { cursor.unwrap_or_default() };
        self.top = paint::keep_in_view(self.top, at, at, height);
        self.top = self.top.min(rows.len().saturating_sub(height));
        paint::rows(buffer, shape.body, &rows, self.top, Some(self.selected), look);
        let mut keys = vec![("Enter", words.folders_key_open())];
        if !self.files {
            keys.push(("Tab", words.folders_key_take()));
        }
        if self.failed.is_some() {
            keys.push(("Ctrl+R", words.folders_retry()));
        }
        keys.extend([
            ("←", words.folders_key_up()),
            ("Ctrl+H", words.folders_key_hidden()),
            ("Esc", words.kit_close()),
        ]);
        paint::footer(buffer, shape.keys, look, &keys);
        panel::settle(ctx, frame, &shape);
        let (_, caret) = self.find.layout(width.saturating_sub(2) as usize, look.text(Role::Text));
        frame.set_cursor_position(Position::new(x + 2 + caret.1 as u16, shape.head.y + 2));
    }
}
