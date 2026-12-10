//! The changes a conversation made to one file, the latest first, each
//! read as a diff. A host's edit carries its rows as text; what the World
//! wrote keeps them where it was written, and they are read from there
//! where they were too many to keep with the conversation.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_client::World;
use fastctx_client::file_read::Read;
use fastctx_types::MachineName;
use fastctx_types::access::Written;
use fastctx_types::file_read::{FileRange, ReadFileRequest};
use fastctx_types::run_facts::{DiffLine, DiffRef};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::files::{Change, How};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::diff::{self, DiffRow};
use crate::kit::scroll::Scroll;
use crate::pages::Page;
use crate::paint::{self, Row};
use crate::places::lines::LinesPage;
use crate::text;
use crate::view::{Ask, Got, View};
use crate::words::clock;

/// The most bytes of a change's rows read from where they are kept.
const MOST: usize = 8 * 1024 * 1024;

/// A change's rows, as far as they are known.
enum Body {
    Rows(Vec<DiffRow>),
    /// Being read from where they are kept.
    Reading(MachineName, String),
    /// They were not kept with the record.
    Unkept,
    Failed(String),
}

/// The rows of the change at `index` came.
struct Came(usize, Result<Vec<DiffRow>, String>);

pub struct ChangesPage {
    crumbs: Vec<String>,
    path: String,
    /// The changes, the latest first.
    changes: Vec<(Change, Body)>,
    scroll: Scroll,
    /// The rows as last laid out, and the width they were laid out for.
    built: Option<(usize, Vec<Row>)>,
}

/// Reads the rows kept in the file `path` on `machine`: one row a line.
async fn rows_kept(world: World, machine: MachineName, path: String) -> Result<Vec<DiffRow>, String> {
    let request = ReadFileRequest { path, range: FileRange::All };
    let mut reading = world.read_file(Some(Written::from(&machine)), request);
    let mut bytes = Vec::new();
    loop {
        match reading.next().await {
            // The file as it is read from here on: what came before is void.
            Ok(Some(Read::Opened(_))) => bytes.clear(),
            Ok(Some(Read::Bytes(part))) => {
                bytes.extend(part);
                if bytes.len() > MOST {
                    return Err("the change is too large to show".to_string());
                }
            }
            Ok(None) => break,
            Err(error) => return Err(error.to_string()),
        }
    }
    let lines: Vec<DiffLine> =
        String::from_utf8_lossy(&bytes).lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
    Ok(diff::kept(&lines))
}

impl ChangesPage {
    /// `changes`: those made to the file `path`, the earliest first.
    pub fn new(crumbs: Vec<String>, path: String, changes: Vec<Change>) -> Self {
        let changes = changes
            .into_iter()
            .rev()
            .map(|change| {
                let body = match &change.diff {
                    Some(serde_json::Value::String(written)) => Body::Rows(diff::parse(written)),
                    Some(kept) => match serde_json::from_value::<DiffRef>(kept.clone()) {
                        Ok(DiffRef { lines: Some(lines), .. }) => Body::Rows(diff::kept(&lines)),
                        Ok(DiffRef { machine, path, .. }) => Body::Reading(machine, path),
                        Err(_) => Body::Unkept,
                    },
                    None => Body::Unkept,
                };
                (change, body)
            })
            .collect();
        Self { crumbs, path, changes, scroll: Scroll::default(), built: None }
    }

    fn rows(&self, ctx: &Ctx, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        // The file's whole path, which its name above cuts short.
        let mut rows = vec![Row::new(Span::styled(text::fit(&self.path, width), look.text(Role::Faint)))];
        for (change, body) in &self.changes {
            let how = match change.how {
                How::Added => words.changes_added(),
                How::Changed => words.changes_changed(),
                How::Removed => words.changes_removed(),
            };
            let title = format!("{how}  ·  {}", clock(change.at, ctx.now));
            // The lines that went in and out, where they could be counted.
            let mut counted = Vec::new();
            if let Some(added) = change.added {
                counted.push(Span::styled(format!("+{added}"), look.text(Role::Alive)));
            }
            if let Some(removed) = change.removed {
                counted.push(Span::styled(format!(" −{removed}"), look.text(Role::Wrong)));
            }
            paint::open_section(&mut rows, paint::section(&title, look).right(Line::from(counted)));
            match body {
                Body::Rows(diff) if diff.is_empty() => {
                    rows.push(Row::new(Span::styled(words.changes_nothing(), look.text(Role::Faint))));
                }
                Body::Rows(diff) => rows.extend(diff::lines(ctx, diff, width).into_iter().map(Row::new)),
                Body::Reading(..) => rows.push(Row::new(Span::styled(words.lines_reading(), look.text(Role::Faint)))),
                Body::Unkept => rows.push(Row::new(Span::styled(words.changes_unkept(), look.text(Role::Faint)))),
                Body::Failed(why) => rows.push(Row::new(Span::styled(
                    format!("{}{}{}", words.changes_unreadable(), words.colon(), text::first_line(why)),
                    look.text(Role::Wrong),
                ))),
            }
        }
        rows
    }
}

impl View for ChangesPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.changes
            .iter()
            .enumerate()
            .filter_map(|(index, (_, body))| match body {
                Body::Reading(machine, path) => {
                    let (machine, path) = (machine.clone(), path.clone());
                    Some(Ask::new(move |world| async move { Came(index, rows_kept(world, machine, path).await) }))
                }
                _ => None,
            })
            .collect()
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        let Came(index, rows) = *came;
        if let Some((_, body)) = self.changes.get_mut(index) {
            *body = match rows {
                Ok(rows) => Body::Rows(rows),
                Err(why) => Body::Failed(why),
            };
            self.built = None;
        }
        Act::Stay
    }

    fn key(&mut self, _ctx: &Ctx, key: KeyEvent) -> Act {
        if self.scroll.key(&key) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            // The file as it is now, where the last change left it there.
            KeyCode::Char('o') => match self.changes.first() {
                Some((last, _)) if last.how != How::Removed => {
                    let page = LinesPage::file(self.crumbs.clone(), Written::from(&last.machine), self.path.clone());
                    Act::Push(Page::View(Box::new(page)))
                }
                _ => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let width = parts.body.width as usize;
        if self.built.as_ref().is_none_or(|(built, _)| *built != width) {
            self.built = Some((width, self.rows(ctx, width)));
        }
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, look, &self.crumbs, &Line::default());
        let body = Rect { height: parts.body.height + 1, ..parts.body };
        if let Some((_, rows)) = &self.built {
            self.scroll.draw(ctx, buffer, body, rows);
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.changes.first().is_some_and(|(last, _)| last.how != How::Removed) {
            keys.push(("o", words.files_key_content()));
        }
        keys.push(("↑↓", words.key_scroll()));
        keys.push(("Esc", words.kit_back()));
        paint::footer(buffer, parts.footer, look, &keys);
    }
}
