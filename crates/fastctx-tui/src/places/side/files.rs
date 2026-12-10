//! The files a conversation changed, on whichever machines: each with how
//! it stands after its last change, how many lines went in and out over all
//! of them, and when it was last changed, the latest first. `/` narrows
//! them by their paths. A file's changes are read as diffs, and the file
//! itself as it is now.
//!
//! They are read from the record its node keeps of them, which tells each
//! change by a name: a later telling of the same name stands in place of
//! the earlier, and one told empty is gone.

use std::collections::BTreeMap;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::access::Written;
use fastctx_types::timeline_pages::{FILES_ITEMS, FileChangeTold, TimelineAsk, TimelineTold};
use fastctx_types::{Address, MachineName};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Of;
use super::changes::ChangesPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::copy;
use crate::kit::find;
use crate::kit::narrow::Narrow;
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::Row;
use crate::places::lines::LinesPage;
use crate::text;
use crate::view::{Got, Sub, View};

/// One change to a file, as the record tells it.
#[derive(Clone)]
pub struct Change {
    /// Whether its host made it with its own tool, or the World's write did.
    pub by_host: bool,
    pub at: Timestamp,
    pub machine: MachineName,
    pub path: String,
    pub how: How,
    /// None where its lines could not be counted.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    /// Its rows: a host's as the text it wrote, the World's as where they
    /// are kept, with the rows themselves where they are few.
    pub diff: Option<serde_json::Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum How {
    Added,
    Changed,
    Removed,
}

impl Change {
    /// A change as the record's JSON tells it; none where it tells no file.
    fn read(told: &serde_json::Value, home: &MachineName) -> Option<Self> {
        let path = told.get("path")?.as_str().filter(|path| !path.is_empty())?.to_string();
        let how = match told.get("how").and_then(|how| how.as_str()) {
            Some("added") => How::Added,
            Some("removed") => How::Removed,
            _ => How::Changed,
        };
        // A host's edit is made where the conversation lives.
        let machine = told
            .get("machine")
            .and_then(|machine| serde_json::from_value::<MachineName>(machine.clone()).ok())
            .unwrap_or_else(|| home.clone());
        Some(Self {
            by_host: told.get("source").and_then(|source| source.as_str()) == Some("edit"),
            at: Timestamp::from_millisecond(told.get("at").and_then(|at| at.as_i64()).unwrap_or_default())
                .unwrap_or_default(),
            machine,
            path,
            how,
            added: told.get("added").and_then(|added| added.as_u64()),
            removed: told.get("removed").and_then(|removed| removed.as_u64()),
            diff: told.get("diff").filter(|diff| !diff.is_null()).cloned(),
        })
    }
}

/// What the record told since it was last asked.
enum Came {
    Told {
        changes: Vec<FileChangeTold>,
        reread: bool,
    },
    /// The machine keeps no such record.
    Unkept,
    Failed(String),
}

/// A file with every change the conversation made to it, the earliest
/// first.
struct File {
    machine: MachineName,
    path: String,
    changes: Vec<Change>,
}

impl File {
    fn last(&self) -> &Change {
        self.changes.last().expect("a file listed has a change")
    }

    fn counted(&self) -> (u64, u64) {
        let sum = |pick: fn(&Change) -> Option<u64>| self.changes.iter().filter_map(pick).sum();
        (sum(|change| change.added), sum(|change| change.removed))
    }
}

pub struct FilesPage {
    of: Of,
    /// Every change told, by its name.
    told: BTreeMap<String, Change>,
    read: bool,
    unkept: bool,
    failed: Option<String>,
    narrow: Narrow,
    list: List,
    said: Option<(String, bool)>,
}

/// Reads the record from `after` on, to its end: what it told, where to ask
/// next, and whether it began anew.
async fn told(
    world: &World,
    address: &Address,
    mut after: u64,
) -> Result<Option<(Vec<FileChangeTold>, u64, bool)>, fastctx_client::Error> {
    let machine = Written::from(&address.machine);
    let mut all = Vec::new();
    let mut reread = false;
    loop {
        let ask = TimelineAsk::Files { resident: address.resident.clone(), after, max_items: FILES_ITEMS };
        match world.timeline(Some(machine.clone()), ask).await? {
            TimelineTold::Files { known: false, .. } => return Ok(None),
            TimelineTold::Files { changes, through, more, .. } => {
                all.extend(changes);
                after = through;
                if !more {
                    return Ok(Some((all, after, reread)));
                }
            }
            // Its record was made anew: read from its start.
            TimelineTold::Reread => {
                all.clear();
                after = 0;
                reread = true;
            }
            _ => return Ok(Some((all, after, reread))),
        }
    }
}

impl FilesPage {
    pub fn new(of: Of) -> Self {
        Self {
            of,
            told: BTreeMap::new(),
            read: false,
            unkept: false,
            failed: None,
            narrow: Narrow::default(),
            list: List::default(),
            said: None,
        }
    }

    /// The files changed, the one changed last first, those that answer
    /// what narrows them.
    fn files(&self) -> Vec<File> {
        let mut files: BTreeMap<(MachineName, String), Vec<Change>> = BTreeMap::new();
        for change in self.told.values() {
            files.entry((change.machine.clone(), change.path.clone())).or_default().push(change.clone());
        }
        let query = self.narrow.query();
        let mut files: Vec<File> = files
            .into_iter()
            .filter(|((_, path), _)| find::score(query, path).is_some())
            .map(|((machine, path), mut changes)| {
                changes.sort_by_key(|change| change.at);
                File { machine, path, changes }
            })
            .collect();
        files.sort_by_key(|file| std::cmp::Reverse(file.last().at));
        files
    }
}

impl View for FilesPage {
    fn subs(&self, _ctx: &Ctx, _top: bool) -> Vec<Sub> {
        let address = self.of.address.clone();
        vec![Sub::new("files", move |world, tell| async move {
            let mut after = 0;
            loop {
                let came = match told(&world, &address, after).await {
                    Ok(Some((changes, through, reread))) => {
                        after = through;
                        Came::Told { changes, reread }
                    }
                    Ok(None) => Came::Unkept,
                    Err(error) => Came::Failed(error.to_string()),
                };
                let unkept = matches!(came, Came::Unkept);
                if !tell.tell(came) || unkept {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        })]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        self.narrow.typing()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if self.narrow.paste(&pasted) {
            self.list.selected = 0;
        }
        Act::Stay
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Told { changes, reread } => {
                self.read = true;
                self.failed = None;
                if reread {
                    self.told.clear();
                }
                for told in changes {
                    match told.change.as_ref().and_then(|change| Change::read(change, &self.of.address.machine)) {
                        Some(change) => self.told.insert(told.item, change),
                        None => self.told.remove(&told.item),
                    };
                }
            }
            Came::Unkept => {
                self.read = true;
                self.unkept = true;
            }
            Came::Failed(why) => {
                if !self.read {
                    self.failed = Some(why);
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if self.narrow.key(&key) {
            self.list.selected = 0;
            return Act::Stay;
        }
        let files = self.files();
        if self.list.key(&key, files.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        let Some(file) = files.into_iter().nth(self.list.selected) else {
            return if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) { Act::Back } else { Act::Stay };
        };
        let name = file.path.rsplit(['/', '\\']).next().unwrap_or(&file.path).to_string();
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(words.files_title().to_string());
        crumbs.push(name);
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter => Act::Push(Page::View(Box::new(ChangesPage::new(crumbs, file.path, file.changes)))),
            KeyCode::Char('o') if file.last().how != How::Removed => {
                let page = LinesPage::file(crumbs, Written::from(&file.machine), file.path);
                Act::Push(Page::View(Box::new(page)))
            }
            KeyCode::Char('y') => {
                self.said = Some(match copy::copy(&file.path) {
                    copy::Copied::Here => (words.copied_here().to_string(), false),
                    copy::Copied::Terminal => (words.copied_terminal().to_string(), false),
                    copy::Copied::Not(why) => (format!("{}{}{why}", words.not_copied(), words.colon()), true),
                });
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let files = self.files();
        let mut rows = self.narrow.rows(ctx);
        if files.is_empty() {
            rows.push(Row::new(match (&self.failed, self.read) {
                (Some(why), _) => {
                    wrong(ctx, format!("{}{}{}", words.files_unreadable(), words.colon(), text::first_line(why)))
                }
                (None, false) => quiet(ctx, words.lines_reading()),
                (None, true) if self.unkept => quiet(ctx, words.files_unkept()),
                (None, true) if self.narrow.is_on() => quiet(ctx, words.kit_none_found()),
                (None, true) => quiet(ctx, words.files_none()),
            }));
        }
        // Where the conversation lives, the machine goes without saying.
        let home = &self.of.address.machine;
        let (mut added, mut removed) = (0, 0);
        for (item, file) in files.iter().enumerate() {
            let last = file.last();
            let (mark, role) = match last.how {
                How::Added => ("A", Role::Alive),
                How::Changed => ("M", Role::Accent),
                How::Removed => ("D", Role::Wrong),
            };
            let mut left = vec![
                Span::styled(format!("{mark}  "), look.text(role)),
                Span::styled(file.path.clone(), look.text(Role::Text)),
            ];
            if file.machine != *home {
                left.push(Span::styled(format!("  {}", file.machine), look.text(Role::Muted)));
            }
            let (plus, minus) = file.counted();
            added += plus;
            removed += minus;
            let mut right = vec![
                Span::styled(format!("+{plus}"), look.text(Role::Alive)),
                Span::styled(format!(" −{minus}"), look.text(Role::Wrong)),
            ];
            if file.changes.len() > 1 {
                right.push(Span::styled(
                    format!("   {}", words.files_times(file.changes.len())),
                    look.text(Role::Faint),
                ));
            }
            right.push(Span::styled(format!("   {}", words.ago(last.at, ctx.now)), look.text(Role::Faint)));
            rows.push(Row::new(Line::from(left)).right(Line::from(right)).item(item));
        }
        self.list.clamp(files.len());
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(words.files_title().to_string());
        let right = if files.is_empty() {
            Line::default()
        } else {
            Line::from(vec![
                Span::styled(format!("{}   ", words.files_count(files.len())), look.text(Role::Muted)),
                Span::styled(format!("+{added}"), look.text(Role::Alive)),
                Span::styled(format!(" −{removed}"), look.text(Role::Wrong)),
            ])
        };
        let mut keys = Vec::new();
        if self.narrow.typing() {
            keys.push(("Enter", words.kit_confirm()));
            keys.push(("Esc", words.kit_cancel()));
        } else {
            if let Some(file) = files.get(self.list.selected) {
                keys.push(("Enter", words.files_key_changes()));
                if file.last().how != How::Removed {
                    keys.push(("o", words.files_key_content()));
                }
                keys.push(("y", words.files_key_copy_path()));
            }
            keys.push(("/", words.key_narrow()));
            keys.push(("Esc", words.kit_back()));
        }
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        self.narrow.caret(ctx, frame, area);
    }
}
