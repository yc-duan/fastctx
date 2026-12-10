//! What stands beside a conversation on a screen wide enough for it, as the
//! graphical interface's side panel shows it: its plan, and the files it
//! changed, the one changed last first. Its goal, what it runs and the
//! colleagues it asked stand over the place to type already; each has its
//! own page from the conversation's menu.

use std::collections::BTreeMap;
use std::time::Duration;

use fastctx_types::timeline_pages::FileChangeTold;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::TalkPage;
use crate::app::Ctx;
use crate::design::Role;
use crate::paint::{self, Row};
use crate::places::side::files::{Change, How, told};
use crate::text;
use crate::view::Sub;

/// How often the plan is read again while it stands beside.
const PLAN_AGAIN: Duration = Duration::from_secs(15);
/// How often the record of files changed is read on.
const FILES_AGAIN: Duration = Duration::from_secs(5);
/// The fewest cells the conversation keeps and a sheet beside it takes.
pub(super) const ROOM: (u16, u16) = (100, 36);

pub(super) enum Came {
    /// The plan's text as it stands; none where there is none.
    Plan(Option<String>),
    Files {
        changes: Vec<FileChangeTold>,
        reread: bool,
    },
}

#[derive(Default)]
pub(super) struct Beside {
    plan: Option<String>,
    /// Every change told, by its name.
    files: BTreeMap<String, Change>,
}

impl Beside {
    fn is_empty(&self) -> bool {
        self.plan.as_deref().is_none_or(|plan| plan.trim().is_empty()) && self.files.is_empty()
    }
}

/// Where the sheet goes in `area` beside a conversation drawn `pane` wide;
/// none where there is no room for both.
pub(super) fn room(area: Rect, pane: Rect) -> Option<Rect> {
    let left = pane.right() + 3;
    let width = area.right().saturating_sub(left + 2).min(60);
    (pane.width >= ROOM.0 && width >= ROOM.1).then(|| Rect {
        x: left,
        y: area.y + 2,
        width,
        height: area.height.saturating_sub(4),
    })
}

impl TalkPage {
    /// What the sheet beside follows, while the screen has room for it.
    pub(super) fn beside_subs(&self, ctx: &Ctx) -> Vec<Sub> {
        if !self.wide || self.gone.is_some() {
            return Vec::new();
        }
        let address = self.address.clone();
        let of = crate::places::side::Of { crumbs: Vec::new(), address: address.clone() };
        let (hub, account) = of.account(ctx);
        let (owner, machine) = (address.resident.clone(), address.machine.clone());
        let plan = Sub::new("beside-plan", move |world, tell| async move {
            loop {
                let read = world.plan_read(hub.clone(), account.clone(), owner.clone(), Some(machine.clone())).await;
                let text = read.ok().and_then(|page| {
                    (!page.deleted()).then(|| page.body.as_ref().map(|body| body.markdown.clone())).flatten()
                });
                if !tell.tell(Came::Plan(text)) {
                    return;
                }
                tokio::time::sleep(PLAN_AGAIN).await;
            }
        });
        let files = Sub::new("beside-files", move |world, tell| async move {
            let mut after = 0;
            loop {
                match told(&world, &address, after).await {
                    Ok(Some((changes, through, reread))) => {
                        after = through;
                        if !tell.tell(Came::Files { changes, reread }) {
                            return;
                        }
                    }
                    // A machine that keeps no such record never will.
                    Ok(None) => return,
                    Err(_) => {}
                }
                tokio::time::sleep(FILES_AGAIN).await;
            }
        });
        vec![plan, files]
    }

    pub(super) fn beside_came(&mut self, came: Came) {
        match came {
            Came::Plan(plan) => self.beside.plan = plan,
            Came::Files { changes, reread } => {
                if reread {
                    self.beside.files.clear();
                }
                for told in changes {
                    match told.change.as_ref().and_then(|change| Change::read(change, &self.address.machine)) {
                        Some(change) => self.beside.files.insert(told.item, change),
                        None => self.beside.files.remove(&told.item),
                    };
                }
            }
        }
    }

    /// Lays the sheet in `sheet`, where it has anything to say.
    pub(super) fn draw_beside(&self, ctx: &Ctx, buffer: &mut Buffer, sheet: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        if self.beside.is_empty() {
            return;
        }
        paint::fill(buffer, sheet, look.on(Role::Text, Role::Sheet));
        let within = Rect {
            x: sheet.x + 3,
            y: sheet.y + 1,
            width: sheet.width.saturating_sub(6),
            height: sheet.height.saturating_sub(2),
        };
        let width = within.width as usize;
        let title = |said: String| Span::styled(said, look.text(Role::Muted).add_modifier(Modifier::BOLD));
        // The files take the foot of the sheet; the plan the rest.
        let mut files: BTreeMap<(String, String), (jiff::Timestamp, How, u64, u64)> = BTreeMap::new();
        for change in self.beside.files.values() {
            let entry =
                files.entry((change.machine.to_string(), change.path.clone())).or_insert((change.at, change.how, 0, 0));
            if change.at >= entry.0 {
                entry.0 = change.at;
                entry.1 = change.how;
            }
            entry.2 += change.added.unwrap_or(0);
            entry.3 += change.removed.unwrap_or(0);
        }
        let mut files: Vec<_> = files.into_iter().collect();
        files.sort_by_key(|(_, (at, ..))| std::cmp::Reverse(*at));
        let mut foot: Vec<Row> = Vec::new();
        if !files.is_empty() {
            let head = Line::from(vec![
                title(words.files_title().to_string()),
                Span::styled(format!("  {}", files.len()), look.text(Role::Faint)),
            ]);
            foot.push(Row::new(head));
            for ((_, path), (_, how, added, removed)) in files.iter().take(8) {
                let leaf = crate::places::file::leaf(path).to_string();
                let counted = match (added, removed) {
                    (0, 0) => String::new(),
                    (added, removed) => format!("  +{added} −{removed}"),
                };
                let role = if *how == How::Removed { Role::Faint } else { Role::Text };
                let room = width.saturating_sub(text::width(&counted));
                foot.push(Row::new(Line::from(vec![
                    Span::styled(text::fit(&leaf, room), look.text(role)),
                    Span::styled(counted, look.text(Role::Faint)),
                ])));
            }
            if files.len() > 8 {
                foot.push(Row::new(Line::from(Span::styled(
                    words.more_lines_after(files.len() - 8),
                    look.text(Role::Faint),
                ))));
            }
        }
        let mut rows: Vec<Row> = Vec::new();
        if let Some(plan) = self.beside.plan.as_deref().filter(|plan| !plan.trim().is_empty()) {
            rows.push(Row::new(Line::from(title(words.plan().to_string()))));
            let room = (within.height as usize).saturating_sub(foot.len() + 3);
            let lines: Vec<Line<'static>> =
                plan.lines().flat_map(|line| text::wrap_plain(line, look.text(Role::Text), width)).collect();
            let shown = lines.len().min(room);
            rows.extend(lines.iter().take(shown).cloned().map(Row::new));
            if lines.len() > shown {
                rows.push(Row::new(Line::from(Span::styled(
                    words.more_lines_after(lines.len() - shown),
                    look.text(Role::Faint),
                ))));
            }
        }
        if !foot.is_empty() {
            if !rows.is_empty() {
                rows.push(Row::blank());
            }
            rows.extend(foot);
        }
        paint::rows(buffer, within, &rows, 0, None, look);
        paint::reground(buffer, sheet, look, Role::Sheet);
    }
}
