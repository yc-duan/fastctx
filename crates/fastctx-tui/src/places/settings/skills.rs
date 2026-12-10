//! The account's skills: its own, kept on the hub and written out as
//! folders on each of its computers, with those taken down; and the skills
//! found where hosts keep theirs on each computer, a source at a time, each
//! used or not. One of its own is made, opened, taken down, brought back or
//! deleted for good; a source is used whole or a skill at a time; a folder
//! of this computer is named as a source, or skills are brought in from one.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::access::Written;
use fastctx_types::skill_files::{File, Folders, Reply, Request, path_key};
use fastctx_types::skill_sources::{Listed as Source, Settings};
use fastctx_types::skill_tree::{Head, said, valid_name};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Who;
use super::skill::SkillPage;
use super::skill_md::{SKILL_FILE, skill_text};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::find;
use crate::kit::folders::{FolderPick, Picked};
use crate::kit::narrow::Narrow;
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Page, Sheet, field, quiet, title, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::transcript::DOT;
use crate::view::{Ask, Got, View};
use crate::words::clock;

/// The dot of a skill not given to conversations.
const HOLLOW: &str = "◦";
/// How long a computer is given to look through a folder just named as a
/// source before the sources are read again.
const LOOK: std::time::Duration = std::time::Duration::from_millis(2500);

/// The most files a folder brought in holds, and the most bytes.
const IMPORT_FILES: usize = 2_000;
const IMPORT_BYTES: u64 = 64 * 1024 * 1024;

pub(super) async fn ask(world: &World, who: &Who, request: Request) -> Result<Reply, String> {
    world
        .skill_files(Some(who.hub.clone()), Some(who.account.clone()), request)
        .await
        .map_err(|error| error.to_string())
}

/// The account's own skills, those taken down among them: by name and
/// sentence alone from a hub that keeps no folders.
async fn heads(world: &World, who: &Who) -> Result<Vec<Head>, String> {
    if let Ok(Reply::Trees { heads }) = ask(world, who, Request::Trees).await {
        return Ok(heads);
    }
    match ask(world, who, Request::List).await? {
        Reply::Listed { skills } => Ok(skills
            .into_iter()
            .map(|skill| Head {
                skill: String::new(),
                version: 0,
                base: None,
                name: skill.name,
                title: String::new(),
                description: skill.description,
                tree: String::new(),
                files: 0,
                bytes: 0,
                by: None,
                at: jiff::Timestamp::UNIX_EPOCH,
                retired: false,
            })
            .collect()),
        other => Err(format!("{other:?}")),
    }
}

/// How many skills of its own the account has in use.
pub(super) async fn count(world: &World, who: &Who) -> Result<usize, String> {
    Ok(heads(world, who).await?.iter().filter(|head| !head.retired).count())
}

/// The sources as the account's computers told them, and which are used.
struct Sources {
    sources: Vec<Source>,
    settings: Settings,
    /// Where this computer keeps the account's own skills; none from a
    /// device with no node, which names no folder either.
    folders: Option<Folders>,
    /// The skills picked one by one; none from a node that picks none.
    picks: Option<Vec<String>>,
}

impl Sources {
    fn key(source: &Source, name: &str) -> String {
        format!("{}/{name}", source.source.id)
    }

    /// Whether a skill of a source is used: all but those turned off where
    /// the source is used whole, else those picked.
    fn on(&self, source: &Source, name: &str) -> bool {
        let key = Self::key(source, name);
        if source.enabled {
            !self.settings.off.contains(&key)
        } else {
            self.picks.as_ref().is_some_and(|picks| picks.contains(&key))
        }
    }

    fn count(&self, source: &Source) -> usize {
        source.source.items.iter().filter(|item| self.on(source, &item.name)).count()
    }
}

fn sources_of(reply: Reply) -> Result<Sources, String> {
    match reply {
        Reply::Sources { sources, settings, folders, picks } => Ok(Sources { sources, settings, folders, picks }),
        other => Err(format!("{other:?}")),
    }
}

/// One skill to bring in from a folder: the name it goes by, and its files.
struct Bringing {
    name: String,
    files: Vec<File>,
}

/// Reads the folder `root` as one skill's files: symbolic links are left
/// out, empty folders are not kept.
fn read_folder(root: &Path) -> Result<Vec<File>, String> {
    fn walk(root: &Path, at: &Path, files: &mut Vec<File>, bytes: &mut u64) -> Result<(), String> {
        let entries = std::fs::read_dir(at).map_err(|error| format!("{}: {error}", at.display()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                walk(root, &path, files, bytes)?;
                continue;
            }
            let data = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            *bytes += data.len() as u64;
            if files.len() >= IMPORT_FILES || *bytes > IMPORT_BYTES {
                return Err(format!("{} holds more than a skill may", root.display()));
            }
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let name =
                relative.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            #[cfg(unix)]
            let executable = {
                use std::os::unix::fs::PermissionsExt as _;
                entry.metadata().is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
            };
            #[cfg(not(unix))]
            let executable = false;
            files.push(File::of(name, &data, executable));
        }
        Ok(())
    }
    let (mut files, mut bytes) = (Vec::new(), 0);
    walk(root, root, &mut files, &mut bytes)?;
    Ok(files)
}

/// The skills a folder of this computer holds: itself where it has a
/// SKILL.md, else each folder in it that has one; named as its SKILL.md
/// names it where that can name a skill, else as its folder is.
fn bringing(root: &Path) -> Result<Vec<Bringing>, String> {
    let one = |folder: &Path| -> Result<Bringing, String> {
        let files = read_folder(folder)?;
        let own = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let titled = files
            .iter()
            .find(|file| file.path == SKILL_FILE)
            .and_then(|file| file.bytes().ok().flatten())
            .map(|bytes| said(&String::from_utf8_lossy(&bytes)).title)
            .filter(|title| valid_name(title));
        Ok(Bringing { name: titled.unwrap_or(own), files })
    };
    if root.join(SKILL_FILE).is_file() {
        return Ok(vec![one(root)?]);
    }
    let mut skills = Vec::new();
    for entry in std::fs::read_dir(root).map_err(|error| format!("{}: {error}", root.display()))?.flatten() {
        let folder = entry.path();
        if folder.is_dir() && folder.join(SKILL_FILE).is_file() {
            skills.push(one(&folder)?);
        }
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(skills)
}

enum Came {
    Heads(Result<Vec<Head>, String>),
    Sources(Result<Box<Sources>, String>),
    /// A skill was made: its name, to open; or why it was not.
    Made(Result<String, String>),
    /// What a folder of this computer holds to bring in.
    Found(Result<Vec<Bringing>, String>),
    /// How many skills were brought in, and those that were not.
    Brought(usize, Vec<String>),
}

/// The thing the keys are on.
#[derive(Clone, PartialEq)]
enum Under {
    /// One of the account's own, by name; whether it is taken down.
    Mine(String, bool),
    /// A source, by its place among them.
    Source(usize),
    /// A skill of a source: the source, and the skill's place in it.
    Skill(usize, usize),
}

/// What a folder is chosen for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Folder {
    /// Named as a source, used where it is.
    Source,
    /// Its skills brought in as the account's own.
    Bring,
}

enum Over {
    Add(Form),
    Pick(Folder, Box<FolderPick>),
    /// The skills found to bring in, after being asked.
    Bring(Confirm, Vec<Bringing>),
    /// A folder named as a source is named no longer, after being asked.
    Drop(Confirm, String),
}

pub struct SkillsPage {
    crumbs: Vec<String>,
    who: Who,
    heads: Option<Vec<Head>>,
    failed: Option<String>,
    sources: Option<Box<Sources>>,
    sources_failed: Option<String>,
    narrow: Narrow,
    list: List,
    over: Option<Over>,
    working: bool,
    /// A folder was just named as a source, or is named no longer: the
    /// sources are read once more when its computer has had time to look.
    looking: bool,
    said: Option<(String, bool)>,
}

impl SkillsPage {
    pub fn new(mut crumbs: Vec<String>, who: Who, name: &str) -> Self {
        crumbs.push(name.to_string());
        Self {
            crumbs,
            who,
            heads: None,
            failed: None,
            sources: None,
            sources_failed: None,
            narrow: Narrow::default(),
            list: List::default(),
            over: None,
            working: false,
            looking: false,
            said: None,
        }
    }

    fn read(&self) -> Vec<Ask> {
        let (first, second) = (self.who.clone(), self.who.clone());
        vec![
            Ask::new(move |world| async move { Came::Heads(heads(&world, &first).await) }),
            Ask::new(move |world| async move {
                let sources = ask(&world, &second, Request::Sources).await.and_then(sources_of);
                Came::Sources(sources.map(Box::new))
            }),
        ]
    }

    /// Asks something of a source that answers with the sources anew.
    fn source(&mut self, ctx: &Ctx, request: Request) -> Act {
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move {
            Came::Sources(ask(&world, &who, request).await.and_then(sources_of).map(Box::new))
        }))
    }

    /// Whether what is typed to narrow by finds `name` or `about`.
    fn finds(&self, name: &str, about: &str) -> bool {
        let query = self.narrow.query();
        query.is_empty() || find::score(query, name).is_some() || find::score(query, about).is_some()
    }

    /// The account's own skills shown: those in use, then those taken down,
    /// each by name.
    fn mine(&self) -> (Vec<&Head>, Vec<&Head>) {
        let mut heads: Vec<&Head> =
            self.heads.iter().flatten().filter(|head| self.finds(&head.name, &head.description)).collect();
        heads.sort_by(|a, b| a.name.cmp(&b.name));
        heads.into_iter().partition(|head| !head.retired)
    }

    /// The sources shown: those with skills to list, this computer's first,
    /// then by machine; each with the skills of it that are found.
    fn listed(&self, ctx: &Ctx) -> Vec<(usize, &Source, Vec<usize>)> {
        let Some(sources) = &self.sources else { return Vec::new() };
        let here = ctx.world.as_ref().map(|world| world.here.clone());
        let mut shown: Vec<(usize, &Source, Vec<usize>)> = sources
            .sources
            .iter()
            .enumerate()
            .filter_map(|(at, source)| {
                let found: Vec<usize> = source
                    .source
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| self.finds(&item.name, &item.description))
                    .map(|(item, _)| item)
                    .collect();
                (!found.is_empty()).then_some((at, source, found))
            })
            .collect();
        shown.sort_by_key(|(_, source, _)| {
            (Some(&source.source.machine) != here.as_ref(), source.source.machine.to_string())
        });
        shown
    }

    /// What the keys go over, in the order it is drawn.
    fn items(&self, ctx: &Ctx) -> Vec<Under> {
        let (mine, gone) = self.mine();
        let mut items: Vec<Under> = mine.iter().map(|head| Under::Mine(head.name.clone(), false)).collect();
        items.extend(gone.iter().map(|head| Under::Mine(head.name.clone(), true)));
        for (at, _, found) in self.listed(ctx) {
            items.push(Under::Source(at));
            items.extend(found.into_iter().map(|item| Under::Skill(at, item)));
        }
        items
    }

    /// Switches what the keys are on: a source whole, or one skill of one.
    fn switch(&mut self, ctx: &Ctx, under: &Under) -> Act {
        let words = &ctx.words;
        let Some(sources) = &self.sources else { return Act::Stay };
        match under {
            Under::Source(at) => {
                let Some(source) = sources.sources.get(*at) else { return Act::Stay };
                // Every skill of it on, or none: a folder the account named
                // stays a source while it is named, so each of its skills is
                // turned off instead.
                let on = sources.count(source) == 0;
                let folder = source.source.kind == "folder";
                let off: Vec<String> = if !on && folder {
                    source.source.items.iter().map(|item| item.name.clone()).collect()
                } else {
                    Vec::new()
                };
                let request =
                    Request::UseSource { source: source.source.id.clone(), enabled: on || folder, off: Some(off) };
                self.source(ctx, request)
            }
            Under::Skill(at, item) => {
                let Some(source) = sources.sources.get(*at) else { return Act::Stay };
                let Some(item) = source.source.items.get(*item) else { return Act::Stay };
                // A node that picks none switches no skill by itself.
                if sources.picks.is_none() {
                    self.said = Some((words.skills_switch_locked().to_string(), false));
                    return Act::Stay;
                }
                let request = Request::SourceSkill {
                    name: item.name.clone(),
                    on: !sources.on(source, &item.name),
                    source: Some(source.source.id.clone()),
                };
                self.source(ctx, request)
            }
            Under::Mine(..) => Act::Stay,
        }
    }

    fn pick(&mut self, ctx: &Ctx, what: Folder) -> Act {
        let words = &ctx.words;
        let Some(here) = ctx.world.as_ref().map(|world| Written::from(&world.here)) else { return Act::Stay };
        let title = if what == Folder::Source { words.skills_add_folder_title() } else { words.skills_import_title() };
        let (pick, ask) = FolderPick::new(title, here, None, false);
        self.over = Some(Over::Pick(what, Box::new(pick)));
        Act::Ask(ask)
    }

    /// The names taken among the account's own in use, as names are told
    /// apart.
    fn taken(&self) -> Vec<String> {
        self.heads.iter().flatten().filter(|head| !head.retired).map(|head| path_key(&head.name)).collect()
    }

    /// Writes each skill found as one of the account's own; one whose name
    /// is taken meanwhile is left and said.
    fn bring(&mut self, ctx: &Ctx, skills: Vec<Bringing>) -> Act {
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move {
            let (mut brought, mut left) = (0, Vec::new());
            for skill in skills {
                let request = Request::Write { name: skill.name.clone(), expected: None, files: skill.files };
                match ask(&world, &who, request).await {
                    Ok(Reply::Written { .. } | Reply::Committed { .. }) => brought += 1,
                    _ => left.push(skill.name),
                }
            }
            Came::Brought(brought, left)
        }))
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let taken = self.taken();
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Add(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let (name, when) = (form.text("name"), form.text("when"));
                    if !valid_name(&name) {
                        form.wrong("name", words.skills_name_rule());
                        return Act::Stay;
                    }
                    if taken.contains(&path_key(&name)) {
                        form.wrong("name", words.skills_taken());
                        return Act::Stay;
                    }
                    if when.trim().is_empty() {
                        form.wrong("when", words.skills_when_needed());
                        return Act::Stay;
                    }
                    form.working(ctx);
                    let who = self.who.clone();
                    return Act::Ask(Ask::new(move |world| async move {
                        let files = vec![File::text(SKILL_FILE, &skill_text(&name, when.trim(), ""))];
                        let request = Request::Write { name: name.clone(), expected: None, files };
                        Came::Made(match ask(&world, &who, request).await {
                            Ok(Reply::Written { .. } | Reply::Committed { .. }) => Ok(name),
                            Ok(Reply::Conflict { .. } | Reply::Behind { .. }) => Err("named so already".into()),
                            Ok(other) => Err(format!("{other:?}")),
                            Err(why) => Err(why),
                        })
                    }));
                }
            },
            Over::Pick(what, pick) => match pick.key(ctx, key) {
                Picked::Nothing => {}
                Picked::Left => self.over = None,
                Picked::Ask(ask) => return Act::Ask(ask),
                Picked::Took(folder) => {
                    let what = *what;
                    self.over = None;
                    let Some(folder) = folder else { return Act::Stay };
                    if what == Folder::Source {
                        self.looking = true;
                        return self.source(ctx, Request::SourceFolder { path: folder, named: true });
                    }
                    // Read here: the folder is this computer's.
                    self.working = true;
                    self.said = Some((words.kit_working().to_string(), false));
                    return Act::Ask(Ask::new(move |_| async move {
                        let found = tokio::task::spawn_blocking(move || bringing(&PathBuf::from(folder))).await;
                        Came::Found(found.unwrap_or_else(|error| Err(error.to_string())))
                    }));
                }
            },
            Over::Bring(confirm, _) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    let Some(Over::Bring(_, skills)) = self.over.take() else { return Act::Stay };
                    return self.bring(ctx, skills);
                }
            },
            Over::Drop(confirm, path) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    let path = path.clone();
                    self.over = None;
                    self.looking = true;
                    return self.source(ctx, Request::SourceFolder { path, named: false });
                }
            },
        }
        Act::Stay
    }

    /// What is said of the thing the keys are on, on the sheet beside the
    /// shelf.
    fn about(&self, ctx: &Ctx, under: &Under, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let wrapped = |text: &str, role: Role| -> Vec<Row> {
            text::wrap_plain(text, look.text(role), width).into_iter().map(Row::new).collect()
        };
        let mut rows = Vec::new();
        match under {
            Under::Mine(name, _) => {
                let Some(head) = self.heads.iter().flatten().find(|head| head.name == *name) else { return rows };
                rows.push(Row::new(Line::from(title(ctx, head.name.clone()))));
                rows.extend(wrapped(&head.description, Role::Muted));
                rows.push(Row::blank());
                if head.retired {
                    rows.push(Row::new(quiet(ctx, words.skills_gone())));
                    rows.push(Row::blank());
                }
                if head.version > 0 {
                    let by = head.by.as_ref().map(|by| by.to_string());
                    let said = words.skill_version_said(head.version, &clock(head.at, ctx.now), by.as_deref());
                    rows.push(field(ctx, words.skill_version(), vec![Span::styled(said, look.text(Role::Text))]));
                    let size = format!("{}，{}", words.skills_files(head.files), text::size(head.bytes));
                    rows.push(field(ctx, words.skill_files(), vec![Span::styled(size, look.text(Role::Text))]));
                }
                if let Some(here) = self.sources.as_ref().and_then(|sources| sources.folders.as_ref()?.here.as_ref())
                    && !head.retired
                {
                    let slash = if here.contains('\\') { '\\' } else { '/' };
                    rows.push(Row::blank());
                    rows.push(Row::new(quiet(ctx, words.skill_folder())));
                    rows.extend(wrapped(
                        &format!("{}{slash}{}", here.trim_end_matches(['/', '\\']), head.name),
                        Role::Text,
                    ));
                }
                if !head.retired {
                    rows.push(Row::blank());
                    rows.extend(wrapped(words.skills_own_about(), Role::Faint));
                }
            }
            Under::Source(at) => {
                let Some(sources) = &self.sources else { return rows };
                let Some(source) = sources.sources.get(*at) else { return rows };
                rows.push(Row::new(Line::from(title(ctx, source.source.label.clone()))));
                rows.extend(wrapped(&source.source.location, Role::Faint));
                rows.push(Row::blank());
                let count = words.skills_count(sources.count(source), source.source.items.len());
                rows.push(field(ctx, words.skills_given(true), vec![Span::styled(count, look.text(Role::Text))]));
                rows.push(Row::blank());
                rows.extend(wrapped(words.skills_use_said(), Role::Faint));
            }
            Under::Skill(at, item) => {
                let Some(sources) = &self.sources else { return rows };
                let Some(source) = sources.sources.get(*at) else { return rows };
                let Some(skill) = source.source.items.get(*item) else { return rows };
                rows.push(Row::new(Line::from(title(ctx, skill.name.clone()))));
                rows.extend(wrapped(&skill.description, Role::Muted));
                rows.push(Row::blank());
                let on = sources.on(source, &skill.name);
                let role = if on { Role::Text } else { Role::Faint };
                rows.push(Row::new(Line::from(Span::styled(words.skills_given(on), look.text(role)))));
                if skill.by_name {
                    rows.extend(wrapped(&words.skills_by_name_said(&skill.name), Role::Faint));
                }
                rows.push(Row::blank());
                rows.push(Row::new(quiet(ctx, source.source.label.clone())));
                let slash = if source.source.location.contains('\\') { '\\' } else { '/' };
                let place = format!("{}{slash}{}", source.source.location.trim_end_matches(['/', '\\']), skill.path);
                rows.extend(wrapped(&place, Role::Faint));
            }
        }
        rows
    }
}

impl View for SkillsPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.read()
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.read()
    }

    fn typing(&self) -> bool {
        self.over.is_some() || self.narrow.typing()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Add(form)) => form.paste(&pasted),
            Some(Over::Pick(_, pick)) => {
                if let Some(ask) = pick.paste(&pasted) {
                    return Act::Ask(ask);
                }
            }
            Some(Over::Bring(confirm, _) | Over::Drop(confirm, _)) => confirm.paste(&pasted),
            None => {
                self.narrow.paste(&pasted);
            }
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        // What a folder being chosen asked for is its own.
        let got = match &mut self.over {
            Some(Over::Pick(_, pick)) => match pick.got(got) {
                Ok(()) => return Act::Stay,
                Err(got) => got,
            },
            _ => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Heads(Ok(heads)) => {
                self.heads = Some(heads);
                self.failed = None;
            }
            Came::Heads(Err(why)) => self.failed = Some(why),
            Came::Sources(Ok(sources)) => {
                if std::mem::take(&mut self.working) {
                    self.said = Some((words.skills_saved().to_string(), false));
                }
                self.sources = Some(sources);
                self.sources_failed = None;
                // What a folder just named holds is told a little later.
                if std::mem::take(&mut self.looking) {
                    let who = self.who.clone();
                    return Act::Ask(Ask::new(move |world| async move {
                        tokio::time::sleep(LOOK).await;
                        Came::Sources(ask(&world, &who, Request::Sources).await.and_then(sources_of).map(Box::new))
                    }));
                }
            }
            Came::Sources(Err(why)) => {
                if std::mem::take(&mut self.working) {
                    let said = format!(
                        "{}{}{}",
                        words.prefs_save_failed(),
                        words.colon(),
                        crate::problem::said(&ctx.words, &why)
                    );
                    self.said = Some((said, true));
                } else {
                    self.sources_failed = Some(why);
                }
            }
            Came::Made(Ok(name)) => {
                self.over = None;
                let page = SkillPage::new(self.crumbs.clone(), self.who.clone(), name, false);
                return Act::Push(Page::View(Box::new(page)));
            }
            Came::Made(Err(why)) => {
                if let Some(Over::Add(form)) = &mut self.over {
                    let taken = why.contains("named so already") || why.contains("already exists");
                    form.failed(if taken {
                        words.skills_taken().to_string()
                    } else {
                        crate::problem::said(&ctx.words, &why)
                    });
                }
            }
            Came::Found(found) => {
                self.working = false;
                self.said = None;
                match found {
                    Err(why) => {
                        let said = format!(
                            "{}{}{}",
                            words.skills_import_unread(),
                            words.colon(),
                            crate::problem::said(&ctx.words, &why)
                        );
                        self.said = Some((said, true));
                    }
                    Ok(skills) => {
                        // One whose name is taken, or cannot name a skill, is
                        // not brought in.
                        let taken = self.taken();
                        let (good, left): (Vec<Bringing>, Vec<Bringing>) = skills
                            .into_iter()
                            .partition(|skill| valid_name(&skill.name) && !taken.contains(&path_key(&skill.name)));
                        let left: Vec<&str> = left.iter().map(|skill| skill.name.as_str()).collect();
                        if good.is_empty() {
                            let said = if left.is_empty() {
                                words.skills_import_none_found()
                            } else {
                                words.skills_import_none()
                            };
                            self.said = Some((said.to_string(), true));
                        } else {
                            let names: Vec<&str> = good.iter().map(|skill| skill.name.as_str()).collect();
                            let mut what = names.join(words.listed());
                            if !left.is_empty() {
                                what = format!("{what}\n{}", words.skills_import_left(&left.join(words.listed())));
                            }
                            let confirm =
                                Confirm::new(words.skills_import_several(good.len()), what, words.skills_import());
                            self.over = Some(Over::Bring(confirm, good));
                        }
                    }
                }
            }
            Came::Brought(brought, left) => {
                self.working = false;
                self.said = Some(if left.is_empty() {
                    (words.skills_imported(brought), false)
                } else {
                    let said =
                        format!("{}{}{}", words.skills_import_failed(), words.colon(), left.join(words.listed()));
                    (said, true)
                });
                return Act::All(self.read().into_iter().map(Act::Ask).collect());
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        if self.narrow.key(&key) {
            self.list.selected = 0;
            return Act::Stay;
        }
        let items = self.items(ctx);
        if self.list.key(&key, items.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        let under = items.get(self.list.selected).cloned();
        // The folders of this computer are named and read where its node
        // keeps skills as folders.
        let computer = self.sources.as_ref().is_some_and(|sources| sources.folders.is_some());
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Enter => match under {
                Some(Under::Mine(name, gone)) => {
                    let page = SkillPage::new(self.crumbs.clone(), self.who.clone(), name, gone);
                    return Act::Push(Page::View(Box::new(page)));
                }
                // Read where it is: its SKILL.md, or its command's file.
                Some(Under::Skill(at, item)) => {
                    let Some(source) = self.sources.as_ref().and_then(|sources| sources.sources.get(at)) else {
                        return Act::Stay;
                    };
                    let Some(item) = source.source.items.get(item) else { return Act::Stay };
                    if Path::new(&item.path).is_absolute() || item.path.split(['/', '\\']).any(|part| part == "..") {
                        return Act::Stay;
                    }
                    let slash = if source.source.location.contains('\\') { '\\' } else { '/' };
                    let path = format!("{}{slash}{}", source.source.location.trim_end_matches(['/', '\\']), item.path);
                    let mut crumbs = self.crumbs.clone();
                    crumbs.push(item.name.clone());
                    return Act::Push(crate::places::file::page(crumbs, Written::from(&source.source.machine), path));
                }
                Some(under @ Under::Source(_)) => return self.switch(ctx, &under),
                None => {}
            },
            KeyCode::Char(' ') => {
                if let Some(under) = under {
                    return self.switch(ctx, &under);
                }
            }
            KeyCode::Char('a') => {
                let fields = vec![
                    Field::text("name", words.skills_name(), "").hint(words.skills_name_rule()).needed(),
                    Field::text("when", words.skills_when(), "").needed(),
                ];
                self.over = Some(Over::Add(Form::new(words.skills_new_title(), words.assist_add_go(), fields)));
            }
            KeyCode::Char('f') if computer => return self.pick(ctx, Folder::Source),
            KeyCode::Char('i') if computer => return self.pick(ctx, Folder::Bring),
            // A folder of this computer named as a source is named no
            // longer: the folder itself stays as it is.
            KeyCode::Char('d') => {
                let here = ctx.world.as_ref().map(|world| world.here.clone());
                if let Some(Under::Source(at)) = under
                    && let Some(source) = self.sources.as_ref().and_then(|sources| sources.sources.get(at))
                    && source.source.kind == "folder"
                    && Some(&source.source.machine) == here.as_ref()
                {
                    let path = source.source.location.clone();
                    let confirm = Confirm::new(words.skills_drop_title(), path.clone(), words.skills_drop());
                    self.over = Some(Over::Drop(confirm, path));
                }
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let faint = look.text(Role::Faint);
        let mut rows = self.narrow.rows(ctx);
        let mut item = 0;
        let (mine, gone) = self.mine();
        // The account's own.
        paint::open_section(&mut rows, paint::section(words.skills_own(), look));
        match (&self.heads, &self.failed) {
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            (Some(_), _) if mine.is_empty() => rows.push(Row::new(quiet(ctx, words.skills_own_none()))),
            _ => {}
        }
        for head in &mine {
            let size = if head.files > 0 { words.skills_files(head.files) } else { String::new() };
            let left = Line::from(Span::styled(head.name.clone(), look.text(Role::Text)));
            rows.push(Row::new(left).right(Line::from(Span::styled(size, faint))).item(item));
            item += 1;
        }
        if !gone.is_empty() {
            paint::open_section(&mut rows, paint::section(words.skills_gone(), look));
            for head in &gone {
                rows.push(Row::new(Line::from(Span::styled(head.name.clone(), faint))).item(item));
                item += 1;
            }
        }
        // The sources, a computer at a time: each source, then its skills,
        // a dot before each that is given to conversations.
        let shown = self.listed(ctx);
        let here = ctx.world.as_ref().map(|world| world.here.clone());
        let mut machine = None;
        if let Some(why) = &self.sources_failed {
            rows.push(Row::blank());
            rows.push(Row::new(wrong(ctx, text::first_line(why))));
        }
        for (_, source, found) in &shown {
            let Some(sources) = &self.sources else { break };
            if machine != Some(&source.source.machine) {
                machine = Some(&source.source.machine);
                let name = source.source.machine.to_string();
                let local = Some(&source.source.machine) == here.as_ref();
                let beside = if local { words.skills_here() } else { "" };
                let title = paint::section(&name, look).right(Line::from(Span::styled(beside, faint)));
                paint::open_section(&mut rows, title);
            } else {
                rows.push(Row::blank());
            }
            let on = sources.count(source);
            let left = Line::from(Span::styled(source.source.label.clone(), look.text(Role::Muted)));
            let count = words.skills_count(on, source.source.items.len());
            rows.push(Row::new(left).right(Line::from(Span::styled(count, faint))).item(item));
            item += 1;
            for at in found {
                let skill = &source.source.items[*at];
                let given = sources.on(source, &skill.name);
                let (dot, name) = match given {
                    true => (Span::styled(DOT, look.text(Role::Alive)), look.text(Role::Text)),
                    false => (Span::styled(HOLLOW, faint), faint),
                };
                let left = Line::from(vec![dot, Span::raw(" "), Span::styled(skill.name.clone(), name)]);
                let beside = if skill.by_name { words.skills_by_name() } else { "" };
                rows.push(Row::new(left).right(Line::from(Span::styled(beside, faint))).item(item));
                item += 1;
            }
        }
        if self.sources.is_some() && shown.is_empty() && !self.narrow.is_on() {
            rows.push(Row::blank());
            rows.push(Row::new(quiet(ctx, words.skills_sources_none())));
        }
        if item == 0 && self.narrow.is_on() {
            rows.push(Row::new(quiet(ctx, words.kit_none_found())));
        }
        self.list.clamp(item);
        let under = self.items(ctx).get(self.list.selected).cloned();
        let computer = self.sources.as_ref().is_some_and(|sources| sources.folders.is_some());
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.narrow.typing() {
            keys.push(("Enter", words.kit_confirm()));
            keys.push(("Esc", words.kit_cancel()));
        } else {
            match &under {
                Some(Under::Mine(..)) => keys.push(("Enter", words.key_open())),
                Some(Under::Skill(..)) => {
                    keys.push(("Enter", words.skills_key_read()));
                    keys.push(("Space", words.skills_key_use()));
                }
                Some(Under::Source(at)) => {
                    keys.push(("Space", words.skills_key_use()));
                    let folder =
                        self.sources.as_ref().and_then(|sources| sources.sources.get(*at)).is_some_and(|source| {
                            source.source.kind == "folder" && Some(&source.source.machine) == here.as_ref()
                        });
                    if folder {
                        keys.push(("d", words.skills_drop()));
                    }
                }
                None => {}
            }
            keys.push(("a", words.skills_new()));
            if computer {
                keys.push(("i", words.skills_import()));
                keys.push(("f", words.skills_add_folder()));
            }
            keys.push(("/", words.key_narrow()));
            keys.push(("Esc", words.kit_back()));
        }
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let beside = match (&under, crate::pages::sheet_width(area)) {
            (Some(under), Some(width)) => self.about(ctx, under, width),
            _ => Vec::new(),
        };
        let right =
            Line::from(Span::styled(format!("{}  ·  {}", self.who.account, self.who.hub), look.text(Role::Muted)));
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        self.narrow.caret(ctx, frame, area);
        match &mut self.over {
            Some(Over::Add(form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Pick(_, pick)) => pick.draw(ctx, frame, area),
            Some(Over::Bring(confirm, _) | Over::Drop(confirm, _)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
