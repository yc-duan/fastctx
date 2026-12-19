//! Storage and sync. Account directories and machine-local usage have
//! separate requests, so the disk page also works without a network.

mod actions;
mod disk;
mod draw;
mod entries;
mod items;
mod jobs;
mod labels;
mod live;
mod preferences;

use super::Who;
use crate::{
    app::{Act, Ctx},
    kit::{
        fields::{Form, Formed},
        narrow::Narrow,
        panel::{Answer, Chose, Confirm, Menu},
    },
    pages::{List, Page},
    view::{Ask, Got, View},
};
use actions::{Action, Dialog};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::{
    data::{Cleared, Space},
    storage::{Conversation, Entry, History, View as Settings},
};
use jobs::Update;
use ratatui::{Frame, layout::Rect};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Area {
    Overview,
    Devices,
    Files,
    History,
    Disk,
    Working,
}

#[derive(Default)]
struct Content {
    view: Option<Settings>,
    files: Vec<Entry>,
    history: Vec<Conversation>,
    space: Option<Box<Space>>,
}

struct Storage {
    crumbs: Vec<String>,
    area: Area,
    account: Option<Who>,
    content: Content,
    device: Option<String>,
    list: List,
    marked: BTreeSet<usize>,
    selected: Vec<usize>,
    narrow: Narrow,
    dialog: Option<Dialog>,
    reading: bool,
    saving: bool,
    notice: Option<(String, bool)>,
    live: live::Pending,
}

pub(crate) fn open(ctx: &Ctx, crumbs: Vec<String>) -> Act {
    Storage::page(crumbs, Area::Overview, super::who(ctx), None)
}

pub(crate) fn for_device(ctx: &Ctx, account: &fastctx_types::data::CopiesOf) -> Act {
    let Some(who) = super::accounts(ctx)
        .into_iter()
        .find(|a| a.id.as_str() == account.hub && a.account.as_str() == account.account)
    else {
        return Act::Stay;
    };
    let crumbs = vec![ctx.words.here_data().into()];
    Storage::page(crumbs, Area::History, Some(who), account.selection.as_ref().map(|s| s.device.clone()))
}

impl Storage {
    fn page(crumbs: Vec<String>, area: Area, account: Option<Who>, device: Option<String>) -> Act {
        Act::Push(Page::View(Box::new(Self {
            crumbs,
            area,
            account,
            device,
            content: Content::default(),
            list: List::default(),
            marked: BTreeSet::new(),
            selected: Vec::new(),
            narrow: Narrow::default(),
            dialog: None,
            reading: false,
            saving: false,
            notice: None,
            live: live::Pending::default(),
        })))
    }

    fn reload(&mut self) -> Ask {
        self.reading = true;
        self.live.reset();
        if matches!(self.area, Area::Disk | Area::Working) {
            self.marked.clear();
        }
        self.selected.clear();
        jobs::load(self.area, self.account.clone())
    }

    fn crumbs(&self, ctx: &Ctx) -> Vec<String> {
        let mut path = self.crumbs.clone();
        path.push(self.area.name(&ctx.words).to_owned());
        path
    }

    fn say(&mut self, s: impl Into<String>, bad: bool) {
        self.notice = Some((s.into(), bad));
    }

    fn operation(&mut self, job: Ask) -> Act {
        self.saving = true;
        Act::Ask(job)
    }

    fn chosen_device(&self) -> Option<&fastctx_types::storage::Device> {
        let view = self.content.view.as_ref()?;
        match &self.device {
            Some(key) => view.devices.iter().find(|d| d.id == *key),
            None => view.devices.iter().find(|d| d.here).or(view.devices.first()),
        }
    }

    fn respond(&mut self, ctx: &Ctx, key: &KeyEvent, mut dialog: Dialog) -> Act {
        match &mut dialog {
            Dialog::Options(menu) => match menu.key(key) {
                Chose::Left => return Act::Stay,
                Chose::Took(action) => return self.act(ctx, action),
                Chose::Nothing => {}
            },
            Dialog::Ask(confirm, action) => match confirm.key(key) {
                Answer::Left => return Act::Stay,
                Answer::Go => return self.act(ctx, action.clone()),
                Answer::Nothing => {}
            },
            Dialog::Limits(form) => match form.key(ctx, key) {
                Formed::Left => return Act::Stay,
                Formed::Send => {
                    let act = self.limits(ctx, form);
                    if self.saving {
                        return act;
                    }
                }
                Formed::Nothing => {}
            },
        }
        self.dialog = Some(dialog);
        Act::Stay
    }
}

impl View for Storage {
    fn start(&mut self, _: &Ctx) -> Vec<Ask> {
        vec![self.reload()]
    }
    fn shown(&mut self, _: &Ctx) -> Vec<Ask> {
        if self.reading || self.saving || self.dialog.is_some() { Vec::new() } else { vec![self.reload()] }
    }
    fn subs(&self, _: &Ctx, top: bool) -> Vec<crate::view::Sub> {
        self.follow(top)
    }
    fn typing(&self) -> bool {
        self.narrow.typing() || self.dialog.is_some()
    }
    fn animating(&self) -> bool {
        self.reading || self.saving
    }
    fn paste(&mut self, _: &Ctx, pasted: String) -> Act {
        match &mut self.dialog {
            Some(Dialog::Options(menu)) => menu.paste(&pasted),
            Some(Dialog::Ask(confirm, _)) => confirm.paste(&pasted),
            Some(Dialog::Limits(form)) => form.paste(&pasted),
            None => {
                if self.narrow.paste(&pasted) {
                    self.list.selected = 0;
                }
            }
        }
        Act::Stay
    }
    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let got = match got.downcast::<live::Event>() {
            Ok(event) => return self.changed(ctx, *event),
            Err(got) => got,
        };
        let Ok(change) = got.downcast::<Update>() else { return Act::Stay };
        if self.live.revoked {
            self.reading = false;
            self.saving = false;
            return self.refresh_pending(ctx);
        }
        match *change {
            Update::Read(result) => {
                self.reading = false;
                match result {
                    Ok(content) => self.replace(ctx, *content),
                    Err(why) => {
                        self.content = Content::default();
                        self.selected.clear();
                        self.marked.clear();
                        self.say(crate::problem::said(&ctx.words, &why), true);
                    }
                }
            }
            Update::Done(result) => {
                self.saving = false;
                match result {
                    Ok(note) => self.say(note, false),
                    Err(reason) => self.say(crate::problem::said(&ctx.words, &reason), true),
                }
                self.marked.clear();
                return Act::Ask(self.reload());
            }
            Update::Review(report) => {
                self.saving = false;
                match report {
                    Err(why) => self.say(crate::problem::said(&ctx.words, &why), true),
                    Ok(report) => self.review(ctx, report),
                }
            }
            Update::ChooseTalk(result) => {
                self.reading = false;
                match result {
                    Err(why) => self.say(crate::problem::said(&ctx.words, &why), true),
                    Ok(rows) => self.choose_talk(ctx, rows),
                }
            }
        }
        self.refresh_pending(ctx)
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if let Some(dialog) = self.dialog.take() {
            let act = self.respond(ctx, &key, dialog);
            if matches!(act, Act::Stay) && self.dialog.is_none() {
                return self.refresh_pending(ctx);
            }
            return act;
        }
        if self.narrow.key(&key) {
            self.list.selected = 0;
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
            if !self.marked.is_empty() {
                self.marked.clear();
                return Act::Stay;
            }
            return if self.saving { Act::Stay } else { Act::Back };
        }
        if self.saving {
            return Act::Stay;
        }
        let entries = self.entries(ctx);
        if self.list.key(&key, entries.len()) {
            return Act::Stay;
        }
        if self.reading && !matches!(self.area, Area::Overview) {
            return Act::Stay;
        }
        self.notice = None;
        let spot = entries.get(self.list.selected).map(|r| r.action.clone());
        match key.code {
            KeyCode::Char('r') if !self.reading => Act::Ask(self.reload()),
            KeyCode::Char(' ') => {
                if let Some(Action::Item(i)) = spot
                    && !self.marked.remove(&i)
                {
                    self.marked.insert(i);
                }
                Act::Stay
            }
            KeyCode::Char('a') => {
                let group: Vec<_> = entries
                    .iter()
                    .filter_map(|row| match row.action {
                        Action::Item(i) => Some(i),
                        _ => None,
                    })
                    .collect();
                if group.iter().all(|i| self.marked.contains(i)) {
                    for id in group {
                        self.marked.remove(&id);
                    }
                } else {
                    self.marked.extend(group);
                }
                Act::Stay
            }
            KeyCode::Enter | KeyCode::Char('.') => match spot {
                Some(action) => self.act(ctx, action),
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }
    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        self.render(ctx, frame, area);
        match &mut self.dialog {
            Some(Dialog::Options(m)) => m.draw(ctx, frame, area),
            Some(Dialog::Ask(confirm, _)) => confirm.draw(ctx, frame, area),
            Some(Dialog::Limits(form)) => form.draw_panel(ctx, frame, area, None),
            None => {}
        }
    }
}
