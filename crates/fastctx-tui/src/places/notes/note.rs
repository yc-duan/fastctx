//! One note: read as a file is read, its header with it, under which
//! version this is, who wrote it and when. Its versions are listed to read
//! or to take as the newest; it is taken down, brought back, deleted for
//! good. It is written where it is read: what it covers on a line, its text
//! under it; a new one's name is asked first.
//!
//! What the user saves stands: written elsewhere since it was read, the
//! note is read again and the user's text written over the version standing
//! then. One deleted for good and written anew meanwhile is not written
//! over.

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::history::{Catalog, Document, HistoryCall, HistoryReply, HistoryRevision, Scope, markdown};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::{History, compose, stale};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::kit::doc::Doc;
use crate::kit::outside;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::kit::viewer::{Read, Viewer};
use crate::pages::project::writer_name;
use crate::paint;
use crate::text;
use crate::view::{Ask, Got, Returned, Sub, View};

/// How many times a save is written over a newer version before it is
/// given up.
const SAVE_TRIES: u32 = 3;

/// What came back for the page.
enum Came {
    /// A version read: the one asked for by itself where `pinned`.
    Document {
        pinned: Option<u64>,
        document: Result<Box<Document>, String>,
    },
    /// The history's documents as they now stand.
    Catalog(Catalog),
    Saved(Result<Box<HistoryRevision>, Unsaved>),
    /// Taken as the newest, taken down, or deleted for good.
    Changed {
        removed: bool,
        result: Result<(), String>,
    },
}

enum Unsaved {
    /// Another version came first each time it was tried.
    Stale,
    /// Deleted for good and written anew since it was read.
    Rewritten,
    /// One by its name is there already.
    Taken,
    Failed(String),
}

/// The fields a note is written in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    About,
    Text,
}

struct Writing {
    /// A new note's name; none for one that has its name.
    name: Option<Editor>,
    about: Editor,
    text: Doc,
    field: Field,
    saving: bool,
    /// The file its text is in while the user's own editor has it.
    outside: Option<PathBuf>,
}

impl Writing {
    fn changed(&self, opened_about: &str) -> bool {
        self.text.changed()
            || self.about.text().trim() != opened_about
            || self.name.as_ref().is_some_and(|name| !name.is_empty())
    }
}

enum Over {
    Versions(Menu<u64>),
    Retire(Confirm),
    Remove(Confirm),
    /// Leaving what was written unsaved.
    Discard(Confirm),
}

pub struct NotePage {
    crumbs: Vec<String>,
    history: History,
    /// Its name; none while a new one is written and not saved.
    name: Option<String>,
    document: Option<Box<Document>>,
    /// Why it could not be read.
    failed: Option<String>,
    /// The earlier version asked for by itself; none while the newest is
    /// followed.
    pinned: Option<u64>,
    /// The newest version known.
    newest: u64,
    reading: bool,
    viewer: Option<Viewer>,
    writing: Option<Writing>,
    over: Option<Over>,
    /// Said at the foot: what was done, or what went wrong.
    said: Option<(String, bool)>,
}

impl NotePage {
    /// The note `name` of `history`, or a new one of it where there is no
    /// name. The last of `crumbs` is the note's own, filled in here.
    pub fn new(crumbs: Vec<String>, history: History, name: Option<String>) -> Self {
        let writing = name.is_none().then(|| Writing {
            name: Some(Editor::single()),
            about: Editor::single(),
            text: Doc::new(""),
            field: Field::Name,
            saving: false,
            outside: None,
        });
        Self {
            crumbs,
            history,
            name,
            document: None,
            failed: None,
            pinned: None,
            newest: 0,
            reading: false,
            viewer: None,
            writing,
            over: None,
            said: None,
        }
    }

    fn read(&mut self, version: Option<u64>) -> Option<Ask> {
        let name = self.name.clone()?;
        let scope = self.history.scope.clone();
        self.reading = true;
        Some(Ask::new(move |world| async move {
            let document = match world.history(HistoryCall::Read { scope, name, version }).await {
                Ok(HistoryReply::Document { document }) => Ok(document),
                Ok(other) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            };
            Came::Document { pinned: version, document }
        }))
    }

    /// Whether the version read is an earlier one, asked for by itself.
    fn older(&self) -> bool {
        self.pinned.is_some() && self.document.as_ref().is_some_and(|document| document.revision.version < self.newest)
    }

    fn retired(&self) -> bool {
        self.document.as_ref().is_some_and(|document| document.revision.retired)
    }

    /// Opens the fields on the note read.
    fn edit(&mut self) {
        let Some(document) = &self.document else { return };
        let name = document.revision.name.as_str();
        let body = match markdown::parse(name, &document.text) {
            Ok(parsed) => parsed.body.trim_start_matches(['\r', '\n']).to_string(),
            // A header the World would not take as written: its whole text
            // is what is edited.
            Err(_) => document.text.clone(),
        };
        self.writing = Some(Writing {
            name: None,
            about: Editor::single().with(&document.revision.description),
            text: Doc::new(&body),
            field: Field::Text,
            saving: false,
            outside: None,
        });
        self.said = None;
    }

    fn opened_about(&self) -> String {
        self.document.as_ref().map(|document| document.revision.description.trim().to_string()).unwrap_or_default()
    }

    fn save(&mut self, ctx: &Ctx) -> Act {
        let words = &ctx.words;
        let Some(writing) = &mut self.writing else { return Act::Stay };
        if writing.saving {
            return Act::Stay;
        }
        let about = writing.about.text().trim().to_string();
        let body = writing.text.text().to_string();
        let scope = self.history.scope.clone();
        let ask = match (&writing.name, &self.document) {
            (Some(name), _) => {
                let name = name.text().trim().to_string();
                if markdown::check_name(&name).is_err() {
                    writing.field = Field::Name;
                    self.said = Some((words.note_name_rule().to_string(), true));
                    return Act::Stay;
                }
                if about.is_empty() {
                    writing.field = Field::About;
                    self.said = Some((words.kit_required(words.note_about()), true));
                    return Act::Stay;
                }
                if body.trim().is_empty() {
                    writing.field = Field::Text;
                    self.said = Some((words.kit_required(words.note_text()), true));
                    return Act::Stay;
                }
                Ask::new(move |world| async move {
                    let text = compose(&name, &about, &body);
                    Came::Saved(match world.history(HistoryCall::Save { scope, name, text, expected: None }).await {
                        Ok(HistoryReply::Saved { revision }) => Ok(revision),
                        Ok(other) => Err(Unsaved::Failed(format!("{other:?}"))),
                        Err(error) => {
                            let why = error.to_string();
                            Err(if stale(&why) || why.contains("already exists") {
                                Unsaved::Taken
                            } else {
                                Unsaved::Failed(why)
                            })
                        }
                    })
                })
            }
            (None, Some(document)) => {
                let name = document.revision.name.clone();
                let about = if about.is_empty() { document.revision.description.clone() } else { about };
                let read = document.revision.version;
                // A text whose lines end with CRLF keeps them so.
                let crlf = document.text.contains("\r\n");
                Ask::new(move |world| async move {
                    let mut text = compose(&name, &about, &body);
                    if crlf {
                        text = text.replace("\r\n", "\n").replace('\n', "\r\n");
                    }
                    let mut standing = read;
                    let mut tries = 1;
                    Came::Saved(loop {
                        let save = HistoryCall::Save {
                            scope: scope.clone(),
                            name: name.clone(),
                            text: text.clone(),
                            expected: Some(standing),
                        };
                        match world.history(save).await {
                            Ok(HistoryReply::Saved { revision }) => break Ok(revision),
                            Ok(other) => break Err(Unsaved::Failed(format!("{other:?}"))),
                            Err(error) if tries < SAVE_TRIES && stale(&error.to_string()) => {
                                tries += 1;
                                let now = HistoryCall::Read { scope: scope.clone(), name: name.clone(), version: None };
                                match world.history(now).await {
                                    Ok(HistoryReply::Document { document }) => {
                                        // Deleted for good and written anew
                                        // since it was read: the versions of
                                        // this life do not hold the one read.
                                        if !document.versions.iter().any(|one| one.version == read) {
                                            break Err(Unsaved::Rewritten);
                                        }
                                        standing = document.revision.version;
                                    }
                                    Ok(other) => break Err(Unsaved::Failed(format!("{other:?}"))),
                                    Err(error) => break Err(Unsaved::Failed(error.to_string())),
                                }
                            }
                            Err(error) if stale(&error.to_string()) => break Err(Unsaved::Stale),
                            Err(error) => break Err(Unsaved::Failed(error.to_string())),
                        }
                    })
                })
            }
            (None, None) => return Act::Stay,
        };
        writing.saving = true;
        self.said = Some((words.note_saving().to_string(), false));
        Act::Ask(ask)
    }

    /// Takes `version` as the newest, takes the note down, or deletes it
    /// for good.
    fn change(&self, call: impl FnOnce(Scope, String) -> HistoryCall + Send + 'static, removed: bool) -> Act {
        let Some(name) = self.name.clone() else { return Act::Stay };
        let scope = self.history.scope.clone();
        Act::Ask(Ask::new(move |world| async move {
            let result = world.history(call(scope, name)).await.map(|_| ()).map_err(|error| error.to_string());
            Came::Changed { removed, result }
        }))
    }

    fn versions(&self, ctx: &Ctx) -> Option<Menu<u64>> {
        let words = &ctx.words;
        let document = self.document.as_ref()?;
        let latest = document.versions.iter().map(|one| one.version).max();
        let items = document
            .versions
            .iter()
            .rev()
            .map(|one| {
                let mut about = format!(
                    "{}  ·  {}",
                    writer_name(ctx, &one.author.stamp.by),
                    words.ago(one.author.stamp.at, ctx.now)
                );
                if Some(one.version) == latest {
                    about = format!("{}  ·  {about}", words.note_current());
                }
                if one.retired {
                    about = format!("{}  ·  {about}", words.note_retired());
                }
                Item::new(words.note_version(one.version), one.version).about(about)
            })
            .collect();
        let shown = document.revision.version;
        Some(Menu::new(words.note_versions(), items).on(move |version| *version == shown))
    }

    fn leave_writing(&mut self) -> Act {
        if self.name.is_none() {
            return Act::Back;
        }
        self.writing = None;
        self.said = None;
        Act::Stay
    }

    fn key_written(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        let opened = self.opened_about();
        let Some(writing) = &mut self.writing else { return Act::Stay };
        if writing.saving {
            return Act::Stay;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                if writing.changed(&opened) {
                    self.over =
                        Some(Over::Discard(Confirm::new(words.kit_discard_title(), "", words.kit_discard()).grave()));
                    return Act::Stay;
                }
                return self.leave_writing();
            }
            KeyCode::Char('s') if control => return self.save(ctx),
            KeyCode::Char('e') if control => {
                let name = format!("{}.md", self.name.as_deref().unwrap_or("note"));
                return match outside::begin(writing.text.text(), &name) {
                    Ok((file, command)) => {
                        writing.outside = Some(file);
                        Act::HandOver(command)
                    }
                    Err(error) => {
                        self.said = Some((error.to_string(), true));
                        Act::Stay
                    }
                };
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let back = key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
                let fields: &[Field] = if writing.name.is_some() {
                    &[Field::Name, Field::About, Field::Text]
                } else {
                    &[Field::About, Field::Text]
                };
                let at = fields.iter().position(|field| *field == writing.field).unwrap_or(0);
                writing.field =
                    fields[if back { (at + fields.len() - 1) % fields.len() } else { (at + 1) % fields.len() }];
                return Act::Stay;
            }
            _ => {}
        }
        self.said = None;
        match writing.field {
            Field::Text => {
                writing.text.key(&key);
            }
            Field::Name | Field::About => {
                let editor = match (writing.field, &mut writing.name) {
                    (Field::Name, Some(name)) => name,
                    _ => &mut writing.about,
                };
                // Enter and the down arrow lead on to the next field.
                if matches!(editor.key(&key), Edit::Enter) || key.code == KeyCode::Down {
                    writing.field = if writing.field == Field::Name { Field::About } else { Field::Text };
                } else if key.code == KeyCode::Up && writing.field == Field::About && writing.name.is_some() {
                    writing.field = Field::Name;
                }
            }
        }
        Act::Stay
    }

    fn key_over(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let removing = matches!(self.over, Some(Over::Remove(_)));
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Versions(menu) => match menu.key(&key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(version) => {
                    self.over = None;
                    // The newest is followed again, not held as a version
                    // asked for by itself.
                    let version = (version < self.newest).then_some(version);
                    self.read(version).map_or(Act::Stay, Act::Ask)
                }
            },
            Over::Retire(confirm) | Over::Remove(confirm) => match confirm.key(&key) {
                Answer::Nothing => Act::Stay,
                Answer::Left => {
                    self.over = None;
                    Act::Stay
                }
                Answer::Go => {
                    confirm.working();
                    let expected = self.newest;
                    if removing {
                        self.change(move |scope, name| HistoryCall::Delete { scope, name, expected }, true)
                    } else {
                        self.change(move |scope, name| HistoryCall::Retire { scope, name, expected }, false)
                    }
                }
            },
            Over::Discard(confirm) => match confirm.key(&key) {
                Answer::Nothing => Act::Stay,
                Answer::Left => {
                    self.over = None;
                    Act::Stay
                }
                Answer::Go => {
                    self.over = None;
                    let _ = ctx;
                    self.leave_writing()
                }
            },
        }
    }
}

impl View for NotePage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.read(None).into_iter().collect()
    }

    fn subs(&self, _ctx: &Ctx, _top: bool) -> Vec<Sub> {
        // A new note has no versions to follow until it is saved.
        if self.name.is_none() {
            return Vec::new();
        }
        let scope = self.history.scope.clone();
        vec![Sub::new("note", move |world, tell| async move {
            loop {
                if let Ok(mut watch) = world.watch_history(scope.clone()).await {
                    while let Ok(catalog) = watch.next().await {
                        if !tell.tell(Came::Catalog(catalog)) {
                            return;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        })]
    }

    fn typing(&self) -> bool {
        self.writing.is_some() || self.viewer.as_ref().is_some_and(Viewer::typing)
    }

    fn unsaved(&self) -> bool {
        let opened = self.opened_about();
        self.writing.as_ref().is_some_and(|writing| writing.changed(&opened))
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        match &mut self.over {
            Some(Over::Versions(menu)) => menu.paste(&text),
            Some(Over::Retire(confirm) | Over::Remove(confirm) | Over::Discard(confirm)) => confirm.paste(&text),
            None => match &mut self.writing {
                Some(writing) if !writing.saving => match (writing.field, &mut writing.name) {
                    (Field::Text, _) => writing.text.paste(&text),
                    (Field::Name, Some(name)) => name.insert(&text::first_line(&text)),
                    _ => writing.about.insert(&text::first_line(&text)),
                },
                Some(_) => {}
                None => {
                    if let Some(viewer) = &mut self.viewer {
                        viewer.paste(&text);
                    }
                }
            },
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let got = match got.downcast::<Returned>() {
            Ok(_) => {
                // The user's own editor exited: what it left is the text.
                if let Some(writing) = &mut self.writing
                    && let Some(file) = writing.outside.take()
                {
                    match outside::end(&file) {
                        Ok(text) => writing.text.set(&text),
                        Err(error) => self.said = Some((error.to_string(), true)),
                    }
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Document { pinned, document } => {
                self.reading = false;
                match document {
                    Ok(document) => {
                        self.newest = self
                            .newest
                            .max(document.revision.version)
                            .max(document.versions.iter().map(|one| one.version).max().unwrap_or(0));
                        self.pinned = pinned.filter(|_| document.revision.version < self.newest);
                        self.failed = None;
                        self.viewer = Some(Viewer::new(&format!("{}.md", document.revision.name), &document.text));
                        // Listed newer while it was read, and the newest is
                        // what is followed: it is read in this one's place.
                        let behind = self.pinned.is_none() && document.revision.version < self.newest;
                        self.document = Some(document);
                        if behind && self.writing.is_none() {
                            return self.read(None).map_or(Act::Stay, Act::Ask);
                        }
                    }
                    Err(why) if self.document.is_some() => self.said = Some((text::first_line(&why), true)),
                    Err(why) => self.failed = Some(why),
                }
                Act::Stay
            }
            Came::Catalog(catalog) => {
                let Some(name) = &self.name else { return Act::Stay };
                match catalog.documents.iter().find(|one| one.name == *name) {
                    Some(listed) if listed.version > self.newest => {
                        self.newest = listed.version;
                        // Fields open, or an earlier version looked at: it
                        // is read once they close, or when asked.
                        if self.writing.is_none() && self.pinned.is_none() && !self.reading {
                            return self.read(None).map_or(Act::Stay, Act::Ask);
                        }
                        Act::Stay
                    }
                    Some(_) => Act::Stay,
                    // Deleted for good, and not written anew since: the page
                    // has nothing to show. One being written on stays.
                    None if catalog.deleted.get(name).is_some_and(|deleted| *deleted >= self.newest)
                        && self.writing.is_none() =>
                    {
                        Act::Back
                    }
                    None => Act::Stay,
                }
            }
            Came::Saved(saved) => {
                if let Some(writing) = &mut self.writing {
                    writing.saving = false;
                }
                match saved {
                    Ok(revision) => {
                        self.name = Some(revision.name.clone());
                        self.newest = self.newest.max(revision.version);
                        self.pinned = None;
                        self.writing = None;
                        self.said = Some((words.note_saved().to_string(), false));
                        self.read(None).map_or(Act::Stay, Act::Ask)
                    }
                    Err(unsaved) => {
                        self.said = Some(match unsaved {
                            Unsaved::Stale => (words.note_changed_elsewhere().to_string(), true),
                            Unsaved::Rewritten => (words.note_rewritten().to_string(), true),
                            Unsaved::Taken => (words.note_taken().to_string(), true),
                            Unsaved::Failed(why) => {
                                (format!("{}：{}", words.note_not_saved(), text::first_line(&why)), true)
                            }
                        });
                        Act::Stay
                    }
                }
            }
            Came::Changed { removed, result } => match result {
                Ok(()) if removed => Act::Back,
                Ok(()) => {
                    self.over = None;
                    self.pinned = None;
                    self.read(None).map_or(Act::Stay, Act::Ask)
                }
                Err(why) => {
                    match &mut self.over {
                        Some(Over::Retire(confirm) | Over::Remove(confirm)) => confirm.failed(text::first_line(&why)),
                        _ => self.said = Some((text::first_line(&why), true)),
                    }
                    Act::Stay
                }
            },
        }
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if self.over.is_some() {
            return self.key_over(ctx, key);
        }
        if self.writing.is_some() {
            return self.key_written(ctx, key);
        }
        if let Some(viewer) = &mut self.viewer {
            let typing = viewer.typing();
            if viewer.key(ctx, &key) == Read::Took || typing {
                return Act::Stay;
            }
        }
        self.said = None;
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        let name = self.name.clone().unwrap_or_default();
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Char('e') if self.document.is_some() && !self.older() && !self.retired() => {
                self.edit();
                Act::Stay
            }
            KeyCode::Char('v') => {
                self.over = self.versions(ctx).map(Over::Versions);
                Act::Stay
            }
            KeyCode::Char('l') if self.pinned.is_some() => self.read(None).map_or(Act::Stay, Act::Ask),
            KeyCode::Char('r') if self.older() || self.retired() => {
                let version = self.document.as_ref().map(|document| document.revision.version).unwrap_or(0);
                self.change(move |scope, name| HistoryCall::Restore { scope, name, version }, false)
            }
            KeyCode::Char('x') if self.document.is_some() && !self.retired() => {
                self.over = Some(Over::Retire(Confirm::new(
                    words.note_retire_title(&name),
                    words.note_retire_what(),
                    words.key_retire(),
                )));
                Act::Stay
            }
            KeyCode::Char('D') if self.document.is_some() => {
                self.over = Some(Over::Remove(
                    Confirm::new(words.note_remove_title(&name), words.note_remove_what(), words.key_remove_for_good())
                        .grave(),
                ));
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let mut crumbs = self.crumbs.clone();
        if let Some(last) = crumbs.last_mut() {
            *last = self.name.clone().unwrap_or_else(|| words.note_new().to_string());
        }
        crumbs.insert(crumbs.len() - 1, words.notes().to_string());
        // Under the page's name: which version this is, who wrote it, when.
        let facts = match (&self.document, &self.writing) {
            (Some(document), None) => {
                let author = &document.revision.author.stamp;
                Line::from(Span::styled(
                    format!(
                        "{}  ·  {}  ·  {}",
                        words.note_version(document.revision.version),
                        writer_name(ctx, &author.by),
                        words.ago(author.at, ctx.now)
                    ),
                    look.text(Role::Muted),
                ))
            }
            _ => Line::default(),
        };
        paint::header(frame.buffer_mut(), parts.header, look, &crumbs, &facts);
        // The page's body, down to the line a note is said on.
        let body = Rect { height: parts.body.height + 1, ..parts.body };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if let Some(writing) = &mut self.writing {
            let buffer = frame.buffer_mut();
            let mut y = body.y;
            let mut caret = None;
            let label = |field: Field, said: &str, focus: Field| {
                let style = if field == focus {
                    look.text(Role::Text).add_modifier(Modifier::BOLD)
                } else {
                    look.text(Role::Muted)
                };
                Span::styled(format!("{said}  "), style)
            };
            if let Some(name) = &writing.name {
                let said = label(Field::Name, words.note_name(), writing.field);
                let lead = text::width(&said.content);
                let line = Line::from(vec![said, Span::styled(name.text().to_string(), look.text(Role::Text))]);
                paint::line(buffer, body.x, y, body.width, &line, &Line::default(), false, look);
                if writing.field == Field::Name {
                    let (_, at) = name.layout(body.width as usize, look.text(Role::Text));
                    caret = Some(Position::new(body.x + (lead + at.1) as u16, y));
                }
                y += 2;
            }
            let said = label(Field::About, words.note_about(), writing.field);
            let lead = text::width(&said.content);
            let line = Line::from(vec![said, Span::styled(writing.about.text().to_string(), look.text(Role::Text))]);
            paint::line(buffer, body.x, y, body.width, &line, &Line::default(), false, look);
            if writing.field == Field::About {
                let (_, at) = writing.about.layout(body.width as usize, look.text(Role::Text));
                caret = Some(Position::new(body.x + ((lead + at.1) as u16).min(body.width.saturating_sub(1)), y));
            }
            y += 2;
            let under = Rect { y, height: body.bottom().saturating_sub(y), ..body };
            // The mark in the gutter says the text has the keys.
            if writing.field == Field::Text {
                for row in under.top()..under.bottom() {
                    text::Layout::default().write_line(
                        frame.buffer_mut(),
                        Rect::new(under.x.saturating_sub(2), row, 1, 1),
                        &Line::styled(paint::MARK, look.text(Role::Rule)),
                    );
                }
            }
            writing.text.draw(ctx, frame, under);
            if let Some(at) = caret {
                frame.set_cursor_position(at);
            }
            keys.push(("Tab", words.kit_next_field()));
            keys.push(("Ctrl+S", words.kit_save()));
            keys.push(("Ctrl+E", words.key_own_editor()));
            keys.push(("Esc", words.kit_cancel()));
        } else if let Some(viewer) = &mut self.viewer {
            let mut under = body;
            // An earlier version, or one taken down, is said over the text.
            let over = if self.pinned.is_some() && self.newest > 0 {
                Some(words.note_older())
            } else if self.document.as_ref().is_some_and(|document| document.revision.retired) {
                Some(words.note_retired())
            } else {
                None
            };
            if let Some(over) = over {
                let line = Line::from(Span::styled(over, look.text(Role::Caution)));
                paint::line(frame.buffer_mut(), body.x, body.y, body.width, &line, &Line::default(), false, look);
                under = Rect { y: body.y + 2, height: body.height.saturating_sub(2), ..body };
            }
            viewer.draw(ctx, frame, under);
            let older = self.pinned.is_some();
            let retired = self.document.as_ref().is_some_and(|document| document.revision.retired);
            if !older && !retired {
                keys.push(("e", words.key_edit()));
            }
            keys.push(("v", words.key_versions()));
            if older {
                keys.push(("l", words.key_latest()));
                keys.push(("r", words.key_restore()));
            } else if retired {
                keys.push(("r", words.key_bring_back()));
            } else {
                keys.push(("x", words.key_retire()));
            }
            keys.push(("D", words.key_remove_for_good()));
            keys.extend(viewer.keys(ctx));
            keys.push(("Esc", words.kit_back()));
        } else {
            let said = match &self.failed {
                Some(why) => Line::from(Span::styled(
                    format!("{}：{}", words.notes_unreadable(), text::first_line(why)),
                    look.text(Role::Wrong),
                )),
                None => Line::from(Span::styled(words.notes_reading(), look.text(Role::Faint))),
            };
            paint::line(frame.buffer_mut(), body.x, body.y, body.width, &said, &Line::default(), false, look);
            keys.push(("Esc", words.kit_back()));
        }
        let buffer = frame.buffer_mut();
        if let Some((said, wrong)) = &self.said {
            // What was done or went wrong takes the line under the text,
            // where the viewer says where it is.
            let role = if *wrong { Role::Wrong } else { Role::Faint };
            let line = Line::from(Span::styled(said.clone(), look.text(role)));
            paint::ground(buffer, parts.note, look);
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &line, &Line::default(), false, look);
        }
        paint::footer(buffer, parts.footer, look, &keys);
        match &mut self.over {
            Some(Over::Versions(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Retire(confirm) | Over::Remove(confirm) | Over::Discard(confirm)) => {
                confirm.draw(ctx, frame, area)
            }
            None => {}
        }
    }
}
