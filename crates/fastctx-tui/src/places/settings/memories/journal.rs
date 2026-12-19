//! The recent organizer activity is a list of references, never a second
//! copy of the archive. Resolve links against the current readable book.

use super::{Act, Ctx, KeyEvent, List, Memories, PERSONAL, Reading};
use crate::{
    design::Role,
    pages,
    paint::{self, Row},
    text,
};
use crossterm::event::{KeyCode, KeyModifiers};
use fastctx_types::memories::{Activity, SourceKind};
use ratatui::text::{Line, Span};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Chapter {
    Archive,
    Activity,
    Dream,
    Setup,
}

pub(super) fn chapters(ctx: &Ctx, active: Chapter, width: usize) -> Row {
    let w = &ctx.words;
    let short = width < 42;
    let titles = [
        (Chapter::Archive, if short { w.pick("档案", "Archive") } else { w.pick("记忆档案", "Archive") }),
        (Chapter::Activity, if short { w.pick("活动", "Activity") } else { w.pick("整理活动", "Activity") }),
        (Chapter::Dream, "Dream"),
        (Chapter::Setup, w.pick("设置", "Settings")),
    ];
    let spans = titles
        .into_iter()
        .map(|(chapter, title)| {
            let style = if chapter == active {
                ctx.look.raised(Role::Accent).add_modifier(ratatui::style::Modifier::BOLD)
            } else {
                ctx.look.text(Role::Muted)
            };
            Span::styled(format!(" {title} "), style)
        })
        .collect::<Vec<_>>();
    Row::new(Line::from(spans))
}

#[derive(Default)]
pub(super) struct Journal {
    pub list: List,
    pub settings: List,
    pub back: bool,
    expanded: bool,
    captions: std::collections::BTreeMap<String, Captions>,
}

struct Event<'a> {
    at: &'a Activity,
    date: String,
    time: String,
    scope: String,
    name: String,
    count: usize,
    topic: Option<u64>,
}
/// Only the headings of topics named in the active journal are retained.
pub(super) struct Captions {
    scope: String,
    version: u64,
    names: std::collections::BTreeMap<u64, (String, String)>,
}

impl Captions {
    fn current(&self, reading: &Reading) -> bool {
        reading.view.settings.as_ref().is_some_and(|s| s.import.is_none())
            && reading.view.collections.iter().any(|v| v.key == self.scope && v.version == self.version)
    }
}

fn changed(row: &Activity) -> bool {
    row.added > 0 || row.updated > 0 || row.removed > 0
}

impl Journal {
    pub(super) fn remember(&mut self, reading: &Reading, names: Captions) {
        if names.current(reading) {
            self.captions.insert(names.scope.clone(), names);
        }
    }

    pub(super) fn retain(&mut self, reading: &Reading) {
        self.captions.retain(|_, v| {
            v.current(reading)
                && reading.view.status.as_ref().is_some_and(|s| {
                    s.recent.iter().any(|e| e.source.project.as_ref().map_or(PERSONAL, |p| p.as_str()) == v.scope)
                })
        });
    }

    fn events<'a>(&self, ctx: &Ctx, reading: &'a Reading) -> Vec<Event<'a>> {
        let Some(status) = &reading.view.status else { return Vec::new() };
        let mut entries: Vec<_> = status.recent.iter().collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.at));
        let mut out: Vec<Event<'a>> = Vec::new();
        let zone = jiff::tz::TimeZone::system();
        for row in entries {
            let (scope, name) = match &row.source.project {
                Some(id) => {
                    let Some(p) = reading.view.projects.iter().find(|p| p.id == *id) else { continue };
                    (id.to_string(), p.name.to_string())
                }
                None => (PERSONAL.to_string(), ctx.words.pick("个人", "Personal").to_string()),
            };
            let when = row.at.to_zoned(zone.clone());
            let date = when.strftime("%Y-%m-%d").to_string();
            if !self.expanded
                && !changed(row)
                && let Some(last) = out.last_mut()
                && last.date == date
                && !changed(last.at)
                && row.source == last.at.source
            {
                last.count += 1;
                continue;
            }
            let time = when.strftime("%H:%M").to_string();
            let topics = if changed(row) && !row.topics.is_empty() {
                row.topics.iter().copied().map(Some).collect()
            } else {
                vec![None]
            };
            for topic in topics {
                out.push(Event {
                    at: row,
                    date: date.clone(),
                    time: time.clone(),
                    scope: scope.clone(),
                    name: name.clone(),
                    count: 1,
                    topic,
                });
            }
        }
        out
    }

    pub fn rows(&self, ctx: &Ctx, reading: &Reading, width: usize, wide: bool) -> (Vec<Row>, Vec<Row>) {
        let data = self.events(ctx, reading);
        let mut rows = Vec::new();
        let mut beside = Vec::new();
        let w = &ctx.words;
        let look = &ctx.look;
        if data.is_empty() {
            rows.push(Row::new(pages::quiet(ctx, w.pick("暂无整理记录", "No activity yet"))));
            return (rows, beside);
        }
        let mut date = "";
        for (i, event) in data.iter().enumerate() {
            if date != event.date {
                date = &event.date;
                paint::open_section(&mut rows, paint::section(date, look));
            }
            let row = event.at;
            let entry = event
                .topic
                .filter(|_| event.scope == reading.book.key)
                .and_then(|id| reading.book.entries.iter().find(|e| e.id == id));
            let article = entry.map(|e| (&e.title, &e.description)).or_else(|| {
                let caption = self.captions.get(&event.scope)?.names.get(&event.topic?)?;
                Some((&caption.0, &caption.1))
            });
            let title = if let Some((title, _)) = article {
                title.clone()
            } else if let Some(id) = event.topic {
                format!("{}  #{id}", event.name)
            } else if changed(row) {
                event.name.clone()
            } else if event.count > 1 {
                format!("{} · {} {}", event.name, event.count, w.pick("条未改动", "unchanged"))
            } else {
                format!("{} · {}", event.name, w.pick("未改动", "unchanged"))
            };
            let status = if changed(row) { Role::Accent } else { Role::Faint };
            let left = Line::from(vec![
                Span::styled(format!("{}  ", event.time), look.text(status)),
                Span::styled(title.clone(), look.text(if changed(row) { Role::Text } else { Role::Muted })),
            ]);
            let mut summary = Row::new(left).item(i);
            if article.is_some() && event.scope != reading.book.key && width >= 38 {
                summary.right = pages::quiet(ctx, text::fit(&event.name, width / 3));
            }
            rows.push(summary);
            if self.list.selected.min(data.len() - 1) != i {
                continue;
            }
            let source = match row.source.kind {
                SourceKind::Conversation => w.pick("对话", "Conversation"),
                SourceKind::Plan => w.pick("计划", "Plan"),
                SourceKind::Note => w.pick("笔记", "Note"),
            };
            if wide {
                beside.push(Row::new(pages::title(ctx, title)));
                beside.push(Row::blank());
            }
            beside.push(Row::new(pages::quiet(ctx, format!("{} · {} · {}", event.name, source, event.time))));
            if changed(row) {
                let changes = format!(
                    "{} {}   {} {}   {} {}",
                    w.pick("新增", "Added"),
                    row.added,
                    w.pick("修订", "Edited"),
                    row.updated,
                    w.pick("移除", "Removed"),
                    row.removed
                );
                beside.extend(text::wrap_plain(&changes, look.text(Role::Text), width).into_iter().map(Row::new));
                if let Some((_, description)) = article {
                    beside.push(Row::blank());
                    beside
                        .extend(text::wrap_plain(description, look.text(Role::Muted), width).into_iter().map(Row::new));
                }
                if event.topic.is_some() && reading.view.settings.as_ref().is_some_and(|s| s.import.is_none()) {
                    beside
                        .push(Row::new(pages::quiet(ctx, w.pick("Enter  查看当前档案", "Enter  Open current topic"))));
                }
            } else {
                beside.push(Row::new(pages::quiet(ctx, w.pick("已读，未改动", "Read without changes"))));
                if self.expanded || event.count > 1 {
                    beside.push(Row::new(pages::quiet(
                        ctx,
                        if self.expanded {
                            w.pick("Enter  合并记录", "Enter  Group entries")
                        } else {
                            w.pick("Enter  展开记录", "Enter  Expand entries")
                        },
                    )));
                }
            }
            if !wide {
                rows.append(&mut beside);
            }
        }
        (rows, beside)
    }
}

impl Memories {
    /// Resolve other scopes lazily when the reader moves to an activity.
    /// No article bodies or quotes are fetched to label the list.
    pub(super) fn captions(&self, ctx: &Ctx) -> Option<super::Sub> {
        if self.chapter != Chapter::Activity || self.reading || self.denied {
            return None;
        }
        let current = self.current.as_ref()?;
        if current.view.settings.as_ref()?.import.is_some() {
            return None;
        }
        let events = self.journal.events(ctx, current);
        let selected = events.get(self.journal.list.selected.min(events.len().saturating_sub(1)))?;
        let key = &selected.scope;
        if key == &current.book.key || self.journal.captions.contains_key(key) {
            return None;
        }
        let version = current.view.collections.iter().find(|s| &s.key == key)?.version;
        let topics: std::collections::BTreeSet<_> =
            events.iter().filter(|e| &e.scope == key).filter_map(|e| e.topic).collect();
        if topics.is_empty() {
            return None;
        }
        let who = self.who.clone();
        let scope = key.clone();
        Some(super::Sub::new(format!("memory-activity:{scope}:{version}"), move |world, tell| async move {
            let action = super::Action::Directory { key: scope.clone() };
            match super::request(&world, &who.hub, &who.account, action).await {
                Ok(super::Answer::Collection { collection })
                    if collection.version == Some(version) && collection.key == scope =>
                {
                    let names = collection
                        .entries
                        .into_iter()
                        .filter(|e| topics.contains(&e.id))
                        .map(|e| (e.id, (e.title, e.description)))
                        .collect();
                    tell.tell(super::Came::Captions(Captions { scope, version, names }));
                }
                Err(e) if e.is_refused() => {
                    tell.tell(super::Came::Refresh(true));
                }
                _ => {}
            }
        }))
    }

    pub(super) fn chapter_key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Option<Act> {
        if key.modifiers.intersects(KeyModifiers::ALT | KeyModifiers::CONTROL) {
            return None;
        }
        let reading = self.current.as_ref()?;
        let settings = reading.view.settings.as_ref()?;
        let migration = settings.import.is_some();
        let cycle = if migration {
            &[Chapter::Activity, Chapter::Setup][..]
        } else {
            &[Chapter::Archive, Chapter::Activity, Chapter::Dream, Chapter::Setup][..]
        };
        let at = cycle.iter().position(|c| *c == self.chapter).unwrap_or(cycle.len() - 1);
        let back = matches!(key.code, KeyCode::Backspace | KeyCode::Esc);
        if back && self.chapter == Chapter::Archive && self.journal.back {
            self.chapter = Chapter::Activity;
            self.journal.back = false;
            return Some(Act::Stay);
        }
        if matches!(key.code, KeyCode::Left | KeyCode::Right) {
            let move_by = if key.code == KeyCode::Right { 1 } else { cycle.len() - 1 };
            self.chapter = cycle[(at + move_by) % cycle.len()];
            self.journal.back = false;
            self.jump = None;
            self.said = None;
            return Some(self.article());
        }
        if back || matches!(key.code, KeyCode::Char('q' | 'r' | 'c' | 't' | 'o')) {
            return None;
        }
        if !migration && self.chapter == Chapter::Setup && matches!(key.code, KeyCode::Char('p' | 'i')) {
            return None;
        }
        if self.chapter == Chapter::Dream {
            return Some(Act::Stay);
        }
        if self.chapter == Chapter::Setup || migration && self.chapter == Chapter::Archive {
            return Some(Act::Stay);
        }
        if self.chapter != Chapter::Activity {
            return None;
        }
        let events = self.journal.events(ctx, reading);
        self.journal.list.clamp(events.len());
        if self.journal.list.key(key, events.len()) {
            return Some(Act::Stay);
        }
        let current = self.journal.list.selected;
        let Some(event) = events.get(current) else { return Some(Act::Stay) };
        match key.code {
            KeyCode::Char('[') => {
                let day = events[..current].iter().rev().find(|one| one.date != event.date).map(|e| &e.date);
                self.journal.list.selected = events.iter().position(|e| Some(&e.date) == day).unwrap_or(0);
            }
            KeyCode::Char(']') => {
                if let Some(delta) = events[current..].iter().position(|e| e.date != event.date) {
                    self.journal.list.selected += delta;
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') if !changed(event.at) => {
                self.journal.expanded = !self.journal.expanded;
                let expanded = self.journal.events(ctx, reading);
                self.journal.list.selected =
                    expanded.iter().position(|e| e.at.at <= event.at.at).unwrap_or(expanded.len().saturating_sub(1));
            }
            KeyCode::Enter | KeyCode::Char(' ') if !migration && !self.reading => {
                if let Some(id) = event.topic {
                    self.journal.back = true;
                    self.jump = Some((event.scope.clone(), id));
                    self.scope = event.scope.clone();
                    self.query.clear();
                    self.fresh = true;
                    return Some(self.refresh());
                }
            }
            _ => {}
        }
        Some(Act::Stay)
    }
}
