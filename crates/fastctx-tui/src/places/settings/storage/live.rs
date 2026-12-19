//! Follow the currently visible account. Collapse bursts by file identity.
//! An open confirmation keeps the exact revisions it was drawn from.

use super::{Act, Action, Area, Ask, Content, Ctx, Entry, Storage, Who};
use crate::view::Sub;
use fastctx_types::{NoticeId, account_records::Watched, storage};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Pending {
    all: bool,
    pub revoked: bool,
    files: BTreeMap<NoticeId, (u64, bool)>,
}

impl Pending {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn file(&mut self, id: NoticeId, version: u64, deleted: bool) {
        if self.all {
            return;
        }
        if self.files.len() >= 64 {
            self.all = true;
            self.files.clear();
            return;
        }
        let held = self.files.entry(id).or_insert((version, deleted));
        if version > held.0 {
            *held = (version, deleted);
        }
    }
}

pub(super) enum Event {
    Reload,
    Files(BTreeMap<NoticeId, (u64, bool)>),
    Patch(Result<BTreeMap<NoticeId, Option<Entry>>, String>),
    Lost(String, bool),
}

fn watch(who: Who, files: bool) -> Sub {
    let kind = if files { storage::FILE_KIND } else { storage::KIND };
    Sub::new(format!("storage/{}/{}/{}", who.id, who.account, kind), move |world, tell| async move {
        let mut wait = fastctx_client::Again::default();
        loop {
            let opened =
                world.watch_account_records(Some(who.hub.clone()), Some(who.account.clone()), kind.into()).await;
            let error = match opened {
                Ok(mut changes) => loop {
                    let event = match changes.next().await {
                        Ok(event) => event,
                        Err(e) => break e,
                    };
                    wait.came();
                    let mut batch = Pending::default();
                    let end = tokio::time::Instant::now() + Duration::from_millis(100);
                    let mut next = Some(event);
                    let mut lost = None;
                    while let Some(event) = next.take() {
                        match event {
                            Watched::Changed { metadata: m } if files => {
                                if let Ok(id) = m.key.parse() {
                                    batch.file(id, m.version, m.deleted);
                                } else {
                                    batch.all = true;
                                }
                            }
                            _ => batch.all = true,
                        }
                        match tokio::time::timeout_at(end, changes.next()).await {
                            Ok(Ok(event)) => next = Some(event),
                            Ok(Err(error)) => {
                                lost = Some(error);
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                    if let Some(error) = lost {
                        break error;
                    }
                    if !tell.tell(if batch.all { Event::Reload } else { Event::Files(batch.files) }) {
                        return;
                    }
                },
                Err(error) => error,
            };
            let refused = error.is_refused();
            if !tell.tell(Event::Lost(error.to_string(), refused)) {
                return;
            }
            wait.broke(error.to_string());
            wait.pause(&world, None).await;
        }
    })
}

impl Storage {
    pub(super) fn follow(&self, top: bool) -> Vec<Sub> {
        let Some(who) = &self.account else { return Vec::new() };
        if !top
            || matches!(self.area, Area::Disk | Area::Working)
            || self.content.view.as_ref().is_some_and(|v| !v.supported)
        {
            return Vec::new();
        }
        let mut subs = vec![watch(who.clone(), false)];
        if self.area == Area::Files {
            subs.push(watch(who.clone(), true));
        }
        subs
    }

    fn identity(&self, index: usize) -> Option<String> {
        match self.area {
            Area::Files => {
                self.content.files.get(index).map(|e| format!("{}:{}", e.file.original.opened, e.file.original.id))
            }
            Area::History => self.content.history.get(index).map(|h| h.key.clone()),
            Area::Devices => self.content.view.as_ref()?.devices.get(index).map(|device| device.id.clone()),
            _ => None,
        }
    }

    fn row_id(&self, row: &super::entries::LineItem) -> Option<String> {
        if let Action::Item(index) = row.action { self.identity(index) } else { None }
    }

    pub(super) fn replace(&mut self, ctx: &Ctx, content: Content) {
        if !matches!(self.area, Area::Files | Area::History | Area::Devices) {
            self.content = content;
            return;
        }
        let selected = self.entries(ctx).get(self.list.selected).and_then(|row| self.row_id(row));
        let picks: BTreeSet<_> = self.marked.iter().filter_map(|index| self.identity(*index)).collect();
        self.content = content;
        self.selected.clear();
        let length = match self.area {
            Area::Files => self.content.files.len(),
            Area::History => self.content.history.len(),
            _ => self.content.view.as_ref().map_or(0, |view| view.devices.len()),
        };
        self.marked = if picks.is_empty() {
            BTreeSet::new()
        } else {
            (0..length).filter(|i| self.identity(*i).is_some_and(|key| picks.contains(&key))).collect()
        };
        if let Some(key) = selected
            && let Some(i) = self.entries(ctx).iter().position(|row| self.row_id(row).as_ref() == Some(&key))
        {
            self.list.selected = i;
        }
    }

    pub(super) fn changed(&mut self, ctx: &Ctx, event: Event) -> Act {
        match event {
            Event::Reload => self.live.all = true,
            Event::Files(files) => {
                for (id, (version, deleted)) in files {
                    self.live.file(id, version, deleted);
                }
            }
            Event::Lost(why, refused) => {
                self.say(crate::problem::said(&ctx.words, &why), true);
                if refused {
                    self.live.reset();
                    self.live.revoked = true;
                    self.content = Content::default();
                    self.dialog = None;
                    self.marked.clear();
                    self.selected.clear();
                }
                return Act::Stay;
            }
            Event::Patch(result) => {
                self.reading = false;
                if !self.live.revoked {
                    match result {
                        Ok(items) => {
                            let mut files = self
                                .content
                                .files
                                .iter()
                                .filter(|e| !items.contains_key(&e.file.original.id))
                                .cloned()
                                .collect::<Vec<_>>();
                            files.extend(items.into_values().flatten());
                            files.sort_by_key(|e| std::cmp::Reverse(e.file.created));
                            self.replace(ctx, Content { view: self.content.view.clone(), files, ..Content::default() });
                        }
                        Err(why) => {
                            self.say(crate::problem::said(&ctx.words, &why), true);
                            self.live.all = true;
                        }
                    }
                }
            }
        }
        self.refresh_pending(ctx)
    }

    pub(super) fn refresh_pending(&mut self, _: &Ctx) -> Act {
        if self.saving || self.reading || self.dialog.is_some() {
            return Act::Stay;
        }
        if self.live.all {
            return Act::Ask(self.reload());
        }
        if self.live.files.is_empty() {
            return Act::Stay;
        }
        let Some(view) = self.content.view.clone() else { return Act::Ask(self.reload()) };
        let mut files = std::mem::take(&mut self.live.files);
        files.retain(|id, (version, _)| {
            !self.content.files.iter().any(|entry| entry.file.original.id == *id && entry.version >= *version)
        });
        if files.is_empty() {
            return Act::Stay;
        }
        self.reading = true;
        Act::Ask(Ask::new(move |world| async move {
            let mut changes = BTreeMap::new();
            for (id, (_, deleted)) in files {
                let next = if deleted {
                    None
                } else {
                    match fastctx_client::storage::file(&world, &view, id.clone()).await {
                        Ok(entry) => entry,
                        Err(why) => return Event::Patch(Err(why.to_string())),
                    }
                };
                changes.insert(id, next);
            }
            Event::Patch(Ok(changes))
        }))
    }
}
