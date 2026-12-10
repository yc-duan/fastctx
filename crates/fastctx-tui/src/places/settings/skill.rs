//! One of the account's own skills: what it is called, when it applies,
//! where this computer keeps it, and the files of its folder. A file is
//! read and written a page at a time; the skill is called by another name,
//! a file is added or taken out, an earlier version is made its newest
//! again, and it is taken down. One taken down is brought back, or deleted
//! for good with every version of it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::skill_files::{Change, File, Reply, Request, path_key, validate_path};
use fastctx_types::skill_tree::{Head, said, valid_name};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Who;
use super::skill_md::{SKILL_FILE, size_of, text_of, with_fields};
use super::skills::ask;
use super::text_page::{Read, Saved, Text, TextPage, Ways};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Page, Sheet, field, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};
use crate::words::clock;

/// How many times a change is made again where the skill moved on
/// meanwhile, as the graphical interface makes it.
const TRIES: usize = 4;
/// The most versions listed to choose one from.
const VERSIONS: usize = 40;

/// The skill `name` whole: its version and its files; none where there is
/// no such skill in use.
async fn read(world: &World, who: &Who, name: &str) -> Result<Option<(u64, Vec<File>)>, String> {
    match ask(world, who, Request::Read { name: name.to_string() }).await? {
        Reply::Read { snapshot } => match (snapshot.metadata, snapshot.skill) {
            (Some(metadata), Some(skill)) if !metadata.deleted => Ok(Some((metadata.version, skill.folder()?))),
            _ => Ok(None),
        },
        other => Err(format!("{other:?}")),
    }
}

/// Changes the skill as `changes` say at the version it stands at, and
/// again at the newer one where it moved on meanwhile.
async fn edit(world: &World, who: &Who, name: &str, mut expected: u64, changes: Vec<Change>) -> Result<(), String> {
    for _ in 0..TRIES {
        let request = Request::Edit { name: name.to_string(), expected, changes: changes.clone() };
        match ask(world, who, request).await? {
            Reply::Written { .. } | Reply::Committed { .. } => return Ok(()),
            Reply::Conflict { current: Some(current) } if !current.deleted => expected = current.version,
            Reply::Behind { head: Some(head), .. } if !head.retired => expected = head.version,
            Reply::Conflict { .. } | Reply::Behind { .. } => return Err("the skill is no longer there".into()),
            other => return Err(format!("{other:?}")),
        }
    }
    Err("the skill changed meanwhile".into())
}

enum Came {
    Read(Result<Option<(u64, Vec<File>)>, String>),
    /// The head of one taken down, and where this computer keeps skills.
    Head(Result<Option<Head>, String>),
    Here(Option<String>),
    /// A change was made, or why it was not.
    Changed(Result<(), String>),
    Renamed(Result<String, String>),
    Log(Result<Vec<Head>, String>),
    /// It was taken down or deleted for good; `false` where it was left as
    /// it had been brought back or made anew meanwhile.
    Gone(Result<bool, String>),
    Revived(Result<(), String>),
}

/// The thing the keys are on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Under {
    Name,
    When,
    File(usize),
}

enum Over {
    Rename(Form),
    When(Form),
    Add(Form),
    Remove(Confirm, String),
    Versions(Menu<u64>),
    Restore(Confirm, u64),
    Delete(Confirm),
    Forget(Confirm),
}

pub struct SkillPage {
    crumbs: Vec<String>,
    who: Who,
    name: String,
    /// It is taken down.
    gone: bool,
    /// Its version and its files as last read; none of them while it is
    /// read, or where there is no such skill.
    folder: Option<(u64, Vec<File>)>,
    missing: bool,
    head: Option<Head>,
    /// Where this computer keeps the account's skills.
    here: Option<String>,
    failed: Option<String>,
    list: List,
    over: Option<Over>,
    working: bool,
    said: Option<(String, bool)>,
}

impl SkillPage {
    pub fn new(mut crumbs: Vec<String>, who: Who, name: String, gone: bool) -> Self {
        crumbs.push(name.clone());
        Self {
            crumbs,
            who,
            name,
            gone,
            folder: None,
            missing: false,
            head: None,
            here: None,
            failed: None,
            list: List::default(),
            over: None,
            working: false,
            said: None,
        }
    }

    fn reads(&self) -> Vec<Ask> {
        let (who, name) = (self.who.clone(), self.name.clone());
        let mut asks = Vec::new();
        if self.gone {
            asks.push(Ask::new(move |world| async move {
                Came::Head(match ask(&world, &who, Request::Trees).await {
                    Ok(Reply::Trees { heads }) => Ok(heads.into_iter().find(|head| head.name == name)),
                    Ok(other) => Err(format!("{other:?}")),
                    Err(why) => Err(why),
                })
            }));
        } else {
            asks.push(Ask::new(move |world| async move { Came::Read(read(&world, &who, &name).await) }));
            let who = self.who.clone();
            asks.push(Ask::new(move |world| async move {
                Came::Here(match ask(&world, &who, Request::Sources).await {
                    Ok(Reply::Sources { folders, .. }) => folders.and_then(|folders| folders.here),
                    _ => None,
                })
            }));
        }
        asks
    }

    /// The text of its SKILL.md as last read.
    fn skill_md(&self) -> Option<String> {
        let (_, files) = self.folder.as_ref()?;
        files.iter().find(|file| file.path == SKILL_FILE).and_then(text_of)
    }

    fn under(&self) -> Option<Under> {
        let files = self.folder.as_ref().map_or(0, |(_, files)| files.len());
        match self.list.selected {
            0 => Some(Under::Name),
            1 => Some(Under::When),
            at if at - 2 < files => Some(Under::File(at - 2)),
            _ => None,
        }
    }

    /// Makes a change to its files, and reads it anew.
    fn change(&mut self, ctx: &Ctx, changes: Vec<Change>) -> Act {
        let Some((version, _)) = &self.folder else { return Act::Stay };
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let (who, name, version) = (self.who.clone(), self.name.clone(), *version);
        Act::Ask(Ask::new(move |world| async move { Came::Changed(edit(&world, &who, &name, version, changes).await) }))
    }

    /// A file of it on a page of its own: read, and written a page at a
    /// time.
    fn open(&self, ctx: &Ctx, file: &File) -> Act {
        let words = &ctx.words;
        let mut crumbs = self.crumbs.clone();
        crumbs.push(file.path.clone());
        let (who, name, path) = (self.who.clone(), self.name.clone(), file.path.clone());
        let read = {
            let (who, name, path) = (who.clone(), name.clone(), path.clone());
            Box::new(move || {
                let (who, name, path) = (who.clone(), name.clone(), path.clone());
                Ask::new(move |world| async move {
                    Read(match ask(&world, &who, Request::ReadFile { name, path }).await {
                        Ok(Reply::File { file: Some(file), .. }) => match text_of(&file) {
                            Some(text) => Ok(Text { text, held: None }),
                            None => Err("not text".into()),
                        },
                        Ok(Reply::File { file: None, .. }) => Err("the file is no longer there".into()),
                        Ok(other) => Err(format!("{other:?}")),
                        Err(why) => Err(why),
                    })
                })
            })
        };
        let executable = file.executable;
        let save = Box::new(move |text: String| {
            let (who, name, path) = (who.clone(), name.clone(), path.clone());
            Ask::new(move |world| async move {
                // Written at the version it stands at now.
                let saved = async {
                    let version =
                        match ask(&world, &who, Request::ReadFile { name: name.clone(), path: path.clone() }).await? {
                            Reply::File { version, .. } => version,
                            other => return Err(format!("{other:?}")),
                        };
                    let file = File::of(path.clone(), text.as_bytes(), executable);
                    edit(&world, &who, &name, version, vec![Change::Put { file }]).await
                }
                .await;
                Saved(text, saved)
            })
        });
        let whose = format!("{}  ·  {}", self.who.account, self.who.hub);
        let page = TextPage::new(crumbs, whose, &file.path, None, Ways { read, save }).saying(
            words.skill_file_about(),
            "",
            words.skills_saved(),
        );
        Act::Push(Page::View(Box::new(page)))
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let (who, name) = (self.who.clone(), self.name.clone());
        let skill_md = self.skill_md();
        let version = self.folder.as_ref().map(|(version, _)| *version);
        let taken: Vec<String> =
            self.folder.iter().flat_map(|(_, files)| files.iter().map(|file| path_key(&file.path))).collect();
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Rename(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let to = form.text("name");
                    if to == name {
                        self.over = None;
                        return Act::Stay;
                    }
                    if !valid_name(&to) {
                        form.wrong("name", words.skills_name_rule());
                        return Act::Stay;
                    }
                    form.working(ctx);
                    return Act::Ask(Ask::new(move |world| async move {
                        let renamed = async {
                            match ask(&world, &who, Request::Rename { name: name.clone(), to: to.clone() }).await? {
                                Reply::Committed { .. } | Reply::Written { .. } => {}
                                Reply::Conflict { .. } | Reply::Behind { .. } => return Err("named so already".into()),
                                other => return Err(format!("{other:?}")),
                            }
                            // Its SKILL.md named it as its folder did: it
                            // goes on doing so.
                            if let Some((version, files)) = read(&world, &who, &to).await?
                                && let Some(file) = files.iter().find(|file| file.path == SKILL_FILE)
                                && let Some(text) = text_of(file)
                                && said(&text).title == name
                            {
                                let renamed = with_fields(&text, &[("name", to.as_str())]);
                                let file = File::of(SKILL_FILE, renamed.as_bytes(), file.executable);
                                edit(&world, &who, &to, version, vec![Change::Put { file }]).await?;
                            }
                            Ok(to)
                        }
                        .await;
                        Came::Renamed(renamed)
                    }));
                }
            },
            Over::When(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let when = form.text("when");
                    if when.trim().is_empty() {
                        form.wrong("when", words.skills_when_needed());
                        return Act::Stay;
                    }
                    let (Some(text), Some(version)) = (skill_md, version) else { return Act::Stay };
                    form.working(ctx);
                    let written = with_fields(&text, &[("description", when.trim())]);
                    return Act::Ask(Ask::new(move |world| async move {
                        let file = File::text(SKILL_FILE, &written);
                        Came::Changed(edit(&world, &who, &name, version, vec![Change::Put { file }]).await)
                    }));
                }
            },
            Over::Add(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let path = form.text("path");
                    if validate_path(&path).is_err() {
                        form.wrong("path", words.skill_path_rule());
                        return Act::Stay;
                    }
                    if taken.contains(&path_key(&path)) {
                        form.wrong("path", words.skill_path_taken());
                        return Act::Stay;
                    }
                    let Some(version) = version else { return Act::Stay };
                    form.working(ctx);
                    return Act::Ask(Ask::new(move |world| async move {
                        let file = File::text(path, "");
                        Came::Changed(edit(&world, &who, &name, version, vec![Change::Put { file }]).await)
                    }));
                }
            },
            Over::Remove(confirm, path) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    let path = path.clone();
                    self.over = None;
                    return self.change(ctx, vec![Change::Delete { path }]);
                }
            },
            Over::Versions(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(chosen) => {
                    self.over = None;
                    if Some(chosen) != version {
                        let confirm = Confirm::new(
                            words.skill_restore_title(chosen),
                            words.skill_restore_what(),
                            words.skill_restore(),
                        );
                        self.over = Some(Over::Restore(confirm, chosen));
                    }
                }
            },
            Over::Restore(confirm, chosen) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let chosen = *chosen;
                    return Act::Ask(Ask::new(move |world| async move {
                        Came::Changed(match ask(&world, &who, Request::Restore { name, version: Some(chosen) }).await {
                            Ok(Reply::Committed { .. } | Reply::Written { .. }) => Ok(()),
                            Ok(other) => Err(format!("{other:?}")),
                            Err(why) => Err(why),
                        })
                    }));
                }
            },
            Over::Delete(confirm) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    let Some(mut expected) = version else { return Act::Stay };
                    confirm.working();
                    return Act::Ask(Ask::new(move |world| async move {
                        // Taken down as it stands now; gone already counts
                        // as done.
                        let gone = async {
                            for _ in 0..TRIES {
                                match ask(&world, &who, Request::Delete { name: name.clone(), expected }).await? {
                                    Reply::Written { .. } | Reply::Committed { .. } => return Ok(true),
                                    Reply::Conflict { current: Some(current) } if !current.deleted => {
                                        expected = current.version
                                    }
                                    Reply::Behind { head: Some(head), .. } if !head.retired => expected = head.version,
                                    Reply::Conflict { .. } | Reply::Behind { .. } => return Ok(true),
                                    other => return Err(format!("{other:?}")),
                                }
                            }
                            Err("the skill changed meanwhile".to_string())
                        }
                        .await;
                        Came::Gone(gone)
                    }));
                }
            },
            Over::Forget(confirm) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    // Only as it was looked at: one brought back or made
                    // anew since is left.
                    let seen = self.head.as_ref().map(|head| head.version).filter(|version| *version > 0);
                    return Act::Ask(Ask::new(move |world| async move {
                        Came::Gone(match ask(&world, &who, Request::Forget { name, version: seen }).await {
                            Ok(Reply::Behind { .. }) => Ok(false),
                            Ok(_) => Ok(true),
                            Err(why) => Err(why),
                        })
                    }));
                }
            },
        }
        Act::Stay
    }
}

impl View for SkillPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.reads()
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.reads()
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Rename(form) | Over::When(form) | Over::Add(form)) => form.paste(&pasted),
            Some(Over::Versions(menu)) => menu.paste(&pasted),
            Some(
                Over::Remove(confirm, _) | Over::Restore(confirm, _) | Over::Delete(confirm) | Over::Forget(confirm),
            ) => confirm.paste(&pasted),
            None => {}
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        // Why a change was not made, in the interface's words where it is
        // one it knows.
        let why_said = |why: &str| {
            if why.contains("changed meanwhile") {
                words.skill_changed_elsewhere().to_string()
            } else if why.contains("named so already") || why.contains("already exists") {
                words.skills_taken().to_string()
            } else {
                format!("{}{}{}", words.prefs_save_failed(), words.colon(), text::first_line(why))
            }
        };
        match *came {
            Came::Read(Ok(Some(folder))) => {
                self.folder = Some(folder);
                self.missing = false;
                self.failed = None;
            }
            Came::Read(Ok(None)) => {
                self.folder = None;
                self.missing = true;
            }
            Came::Read(Err(why)) => self.failed = Some(why),
            Came::Head(Ok(head)) => {
                self.missing = head.is_none();
                self.head = head;
                self.failed = None;
            }
            Came::Head(Err(why)) => self.failed = Some(why),
            Came::Here(here) => self.here = here,
            Came::Changed(Ok(())) => {
                self.over = None;
                self.working = false;
                self.said = Some((words.skills_saved().to_string(), false));
                return Act::All(self.reads().into_iter().map(Act::Ask).collect());
            }
            Came::Changed(Err(why)) => {
                self.working = false;
                let said = why_said(&why);
                match &mut self.over {
                    Some(Over::When(form) | Over::Add(form)) => form.failed(said),
                    Some(Over::Restore(confirm, _)) => confirm.failed(said),
                    _ => self.said = Some((said, true)),
                }
            }
            Came::Renamed(Ok(to)) => {
                self.over = None;
                self.name = to.clone();
                if let Some(last) = self.crumbs.last_mut() {
                    *last = to;
                }
                self.said = Some((words.skills_saved().to_string(), false));
                return Act::All(self.reads().into_iter().map(Act::Ask).collect());
            }
            Came::Renamed(Err(why)) => {
                if let Some(Over::Rename(form)) = &mut self.over {
                    form.failed(why_said(&why));
                }
            }
            Came::Log(Ok(mut versions)) => {
                versions.retain(|head| !head.retired);
                versions.sort_by_key(|head| std::cmp::Reverse(head.version));
                versions.truncate(VERSIONS);
                if versions.is_empty() {
                    self.said = Some((words.skill_versions_unread().to_string(), true));
                    return Act::Stay;
                }
                let current = self.folder.as_ref().map(|(version, _)| *version);
                let items = versions
                    .iter()
                    .map(|head| {
                        let by = head.by.as_ref().map(|by| by.to_string());
                        let name = words.skill_version_said(head.version, &clock(head.at, ctx.now), by.as_deref());
                        Item::new(name, head.version)
                    })
                    .collect();
                self.over = Some(Over::Versions(
                    Menu::new(words.skill_version(), items).on(move |version| Some(*version) == current),
                ));
            }
            Came::Log(Err(why)) => {
                let said = format!(
                    "{}{}{}",
                    words.skill_versions_unread(),
                    words.colon(),
                    crate::problem::said(&ctx.words, &why)
                );
                self.said = Some((said, true));
            }
            Came::Gone(Ok(true)) => return Act::Back,
            Came::Gone(Ok(false)) => {
                self.over = None;
                self.said = Some((words.skill_forget_left().to_string(), true));
            }
            Came::Gone(Err(why)) => match &mut self.over {
                Some(Over::Delete(confirm) | Over::Forget(confirm)) => confirm.failed(why_said(&why)),
                _ => self.said = Some((why_said(&why), true)),
            },
            Came::Revived(Ok(())) => {
                self.gone = false;
                self.head = None;
                self.working = false;
                self.said = Some((words.skills_saved().to_string(), false));
                return Act::All(self.reads().into_iter().map(Act::Ask).collect());
            }
            Came::Revived(Err(why)) => {
                self.working = false;
                self.said = Some((why_said(&why), true));
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        let files = self.folder.as_ref().map_or(0, |(_, files)| files.len());
        if !self.gone && self.list.key(&key, 2 + files) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
            return Act::Back;
        }
        let (who, name) = (self.who.clone(), self.name.clone());
        // One taken down is brought back, or deleted for good.
        if self.gone {
            match key.code {
                KeyCode::Char('r') if self.head.is_some() => {
                    self.working = true;
                    self.said = Some((words.kit_working().to_string(), false));
                    return Act::Ask(Ask::new(move |world| async move {
                        Came::Revived(match ask(&world, &who, Request::Restore { name, version: None }).await {
                            Ok(Reply::Committed { .. } | Reply::Written { .. }) => Ok(()),
                            Ok(other) => Err(format!("{other:?}")),
                            Err(why) => Err(why),
                        })
                    }));
                }
                KeyCode::Char('X') if self.head.is_some() => {
                    let confirm = Confirm::new(
                        words.skill_forget_title(&self.name),
                        words.skill_forget_what(),
                        words.skill_forget(),
                    )
                    .grave();
                    self.over = Some(Over::Forget(confirm));
                }
                _ => {}
            }
            return Act::Stay;
        }
        let Some((_, held)) = &self.folder else { return Act::Stay };
        let under = self.under();
        match key.code {
            KeyCode::Enter => match under {
                Some(Under::Name) => return self.rename(ctx),
                Some(Under::When) => {
                    let when = self.skill_md().map(|text| said(&text).description).unwrap_or_default();
                    let fields = vec![Field::lines("when", words.skills_when(), &when).needed()];
                    self.over = Some(Over::When(Form::new(words.skills_when(), words.kit_save(), fields)));
                }
                Some(Under::File(at)) => {
                    let Some(file) = held.get(at) else { return Act::Stay };
                    if file.data.is_none() {
                        return Act::Stay;
                    }
                    if text_of(file).is_none() {
                        self.said = Some((words.skill_binary(&text::size(size_of(file))), false));
                        return Act::Stay;
                    }
                    return self.open(ctx, file);
                }
                None => {}
            },
            KeyCode::Char('r') => return self.rename(ctx),
            KeyCode::Char('a') => {
                let fields = vec![Field::text("path", words.skill_path(), "").hint(words.skill_path_rule()).needed()];
                self.over = Some(Over::Add(Form::new(words.skill_add_file(), words.assist_add_go(), fields)));
            }
            KeyCode::Char('d') => {
                if let Some(Under::File(at)) = under
                    && let Some(file) = held.get(at)
                    && file.path != SKILL_FILE
                {
                    let confirm =
                        Confirm::new(words.skill_remove_file_title(&file.path), "", words.skill_remove_file());
                    self.over = Some(Over::Remove(confirm, file.path.clone()));
                }
            }
            KeyCode::Char('v') => {
                return Act::Ask(Ask::new(move |world| async move {
                    Came::Log(match ask(&world, &who, Request::Log { name }).await {
                        Ok(Reply::Log { versions }) => Ok(versions),
                        Ok(other) => Err(format!("{other:?}")),
                        Err(why) => Err(why),
                    })
                }));
            }
            KeyCode::Char('x') => {
                let confirm =
                    Confirm::new(words.skill_delete_title(&self.name), words.skill_delete_what(), words.skill_delete());
                self.over = Some(Over::Delete(confirm));
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let faint = look.text(Role::Faint);
        let plain = |text: String| vec![Span::styled(text, look.text(Role::Text))];
        let mut rows = Vec::new();
        let mut keys: Vec<(&str, &str)> = Vec::new();
        let mut right = Line::default();
        if self.gone {
            // One taken down: what it was, and what can be done with it.
            match (&self.head, &self.failed) {
                (Some(head), _) => {
                    rows.push(field(ctx, words.skills_name(), plain(head.name.clone())));
                    rows.push(field(ctx, words.skills_when(), plain(text::first_line(&head.description))));
                    rows.push(Row::blank());
                    rows.push(Row::new(quiet(ctx, words.skills_gone())));
                    keys.push(("r", words.skill_restore()));
                    keys.push(("X", words.skill_forget()));
                }
                (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
                (None, None) if self.missing => rows.push(Row::new(quiet(ctx, words.skill_missing()))),
                (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            }
        } else {
            match (&self.folder, &self.failed) {
                (Some((version, files)), _) => {
                    right = Line::from(Span::styled(format!("{} {version}", words.skill_version()), faint));
                    let when = self.skill_md().map(|text| said(&text).description).unwrap_or_default();
                    rows.push(field(ctx, words.skills_name(), plain(self.name.clone())).item(0));
                    rows.push(field(ctx, words.skills_when(), plain(text::first_line(&when))).item(1));
                    if let Some(here) = &self.here {
                        let slash = if here.contains('\\') { '\\' } else { '/' };
                        let folder = format!("{}{slash}{}", here.trim_end_matches(['/', '\\']), self.name);
                        rows.push(field(ctx, words.skill_folder(), vec![Span::styled(folder, look.text(Role::Muted))]));
                    }
                    paint::open_section(&mut rows, paint::section(words.skill_files(), look));
                    for (at, file) in files.iter().enumerate() {
                        let size = match &file.data {
                            None => words.skill_empty_folder().to_string(),
                            Some(_) => text::size(size_of(file)),
                        };
                        let mut beside = vec![Span::styled(size, faint)];
                        if file.executable {
                            beside.insert(0, Span::styled(format!("{}   ", words.skill_executable()), faint));
                        }
                        let left = Line::from(Span::styled(file.path.clone(), look.text(Role::Link)));
                        rows.push(Row::new(left).right(Line::from(beside)).item(2 + at));
                    }
                    self.list.clamp(2 + files.len());
                    match self.under() {
                        Some(Under::Name | Under::When) => keys.push(("Enter", words.kit_change())),
                        Some(Under::File(at)) => {
                            keys.push(("Enter", words.key_open()));
                            if files.get(at).is_some_and(|file| file.path != SKILL_FILE) {
                                keys.push(("d", words.skill_remove_file()));
                            }
                        }
                        None => {}
                    }
                    keys.push(("a", words.skill_add_file()));
                    keys.push(("r", words.skill_rename()));
                    keys.push(("v", words.skill_versions()));
                    keys.push(("x", words.skill_delete()));
                }
                (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
                (None, None) if self.missing => rows.push(Row::new(quiet(ctx, words.skill_missing()))),
                (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            }
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Rename(form) | Over::When(form) | Over::Add(form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Versions(menu)) => menu.draw(ctx, frame, area),
            Some(
                Over::Remove(confirm, _) | Over::Restore(confirm, _) | Over::Delete(confirm) | Over::Forget(confirm),
            ) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}

impl SkillPage {
    fn rename(&mut self, ctx: &Ctx) -> Act {
        let words = &ctx.words;
        let fields = vec![Field::text("name", words.skills_name(), &self.name).hint(words.skills_name_rule()).needed()];
        self.over = Some(Over::Rename(Form::new(words.skill_rename(), words.kit_save(), fields)));
        Act::Stay
    }
}
