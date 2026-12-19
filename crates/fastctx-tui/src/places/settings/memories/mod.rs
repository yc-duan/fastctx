//! Account and project memories, backed by the shared client.
mod actions;
mod article;
mod draw;
mod introduction;
mod journal;
use journal::{Chapter, Journal};

use super::Who;
use crate::{
    app::{Act, Ctx},
    kit::{
        fields::Form,
        panel::{Confirm, Menu},
    },
    pages::List,
    places::reading::ReadPage,
    view::{Ask, Got, Sub, View},
};
use crossterm::event::KeyEvent;
use fastctx_client::memories::{Pages, request};
use fastctx_types::memories::Entry;
use fastctx_types::memories::{Action, Answer, Choice, Collection, KIND, Overview, PERSONAL};
use ratatui::{Frame, layout::Rect};
use std::{collections::HashSet, sync::Arc};

struct Reading {
    view: Box<Overview>,
    book: Arc<Collection>,
    search: Option<HashSet<u64>>,
    topic: Option<Arc<Entry>>,
}

enum Came {
    Refresh(bool),
    Captions(journal::Captions),
    Topic(Arc<Collection>, u64, Result<Arc<Entry>, String>),
    Denied(String),
    Read(Result<Reading, String>),
    Logins(Result<Vec<Choice>, String>),
    Changed(Result<(), String>),
    Exported(Result<(), String>),
}

enum Edit {
    Configure(Choice, Option<u64>, bool),
    Entry(Option<u64>, Option<u64>),
    Export,
    Search,
}

enum Over {
    Projects(Menu<String>),
    Sources(Menu<fastctx_types::Address>),
    Login(Menu<Choice>),
    Form(Edit, Form),
    Confirm(Action, Confirm),
}

pub(super) struct Memories {
    crumbs: Vec<String>,
    who: Who,
    list: List,
    chapter: Chapter,
    journal: Journal,
    jump: Option<(String, u64)>,
    scope: String,
    current: Option<Reading>,
    document: Option<ReadPage>,
    form: Option<Over>,
    said: Option<(String, bool)>,
    reading: bool,
    denied: bool,
    busy: bool,
    dirty: bool,
    query: String,
    loading: bool,
    deferred: Option<(u64, KeyEvent)>,
    fresh: bool,
}

impl Memories {
    pub(super) fn new(mut crumbs: Vec<String>, who: Who, ctx: &Ctx) -> Self {
        crumbs.push(ctx.words.pick("记忆", "Memory").into());
        Self {
            crumbs,
            who,
            list: List::default(),
            chapter: Chapter::Archive,
            journal: Journal::default(),
            jump: None,
            scope: PERSONAL.into(),
            current: None,
            document: None,
            form: None,
            said: None,
            reading: false,
            denied: false,
            busy: false,
            dirty: false,
            query: String::new(),
            loading: false,
            deferred: None,
            fresh: true,
        }
    }

    fn read(&mut self) -> Ask {
        let who = self.who.clone();
        let key = self.scope.clone();
        let query = self.query.clone();
        let previous = if std::mem::take(&mut self.fresh) {
            None
        } else {
            self.current.as_ref().map(|r| (r.book.clone(), r.search.clone(), r.topic.clone()))
        };
        self.reading = true;
        self.denied = false;
        self.dirty = false;
        Ask::new(move |world| async move {
            let load = async {
                let Answer::Overview { view } = request(&world, &who.hub, &who.account, Action::Overview).await? else {
                    return Err(fastctx_client::Error::Unexpected("expected memory settings".into()));
                };
                let key = if view.projects.iter().any(|p| p.id.as_str() == key) { key } else { PERSONAL.to_string() };
                let version = view.collections.iter().find(|c| c.key == key).map(|c| c.version);
                if view.settings.as_ref().is_none_or(|s| s.import.is_some()) {
                    let book = Collection { key, version: None, project: None, entries: Vec::new() };
                    return Ok(Reading { view, book: Arc::new(book), search: None, topic: None });
                }
                if let Some((book, search, topic)) = previous
                    && book.key == key
                    && book.version == version
                {
                    return Ok(Reading { view, book, search, topic });
                }
                let Answer::Collection { collection } =
                    request(&world, &who.hub, &who.account, Action::Directory { key }).await?
                else {
                    return Err(fastctx_client::Error::Unexpected("expected memories".into()));
                };
                let search = if query.is_empty() {
                    None
                } else {
                    Some(
                        Pages::new(&world, &who.hub, &who.account, &collection)
                            .matching(&query)
                            .await
                            .map_err(fastctx_client::Error::Other)?,
                    )
                };
                Ok(Reading { view, book: Arc::new(collection), search, topic: None })
            };
            Came::Read(load.await.map_err(|e| e.to_string()))
        })
    }

    fn refresh(&mut self) -> Act {
        if self.busy || self.reading || self.form.is_some() {
            self.dirty = true;
            return Act::Stay;
        }
        Act::Ask(self.read())
    }

    fn classic(&self, ctx: &Ctx) -> bool {
        ctx.world.as_ref().is_some_and(|world| {
            world.accounts.hubs.iter().any(|h| h.hub == self.who.id && h.history.contains(&self.who.account))
        })
    }

    fn write(&mut self, action: Action) -> Act {
        self.busy = true;
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move {
            Came::Changed(request(&world, &who.hub, &who.account, action).await.map(|_| ()).map_err(|e| e.to_string()))
        }))
    }

    fn visible(&self) -> Vec<&Entry> {
        let Some(reading) = &self.current else { return Vec::new() };
        reading
            .book
            .entries
            .iter()
            .filter(|e| reading.search.as_ref().is_none_or(|s| s.contains(&e.id)))
            .map(|heading| reading.topic.as_deref().filter(|e| e.id == heading.id).unwrap_or(heading))
            .collect()
    }

    fn selected(&self) -> Option<&Entry> {
        let entries = self.visible();
        entries.get(self.list.selected.min(entries.len().saturating_sub(1))).copied()
    }

    /// Arrow repeats replace the desired selection. Keep a single read
    /// in flight and check the directory identity as well as the item.
    fn article(&mut self) -> Act {
        if self.chapter != Chapter::Archive || self.loading || self.reading || self.busy || self.form.is_some() {
            return Act::Stay;
        }
        let Some(current) = &self.current else {
            return Act::Stay;
        };
        let Some(heading) = self.selected().filter(|e| e.reference.is_some()) else {
            return Act::Stay;
        };
        let id = heading.id;
        let book = current.book.clone();
        let who = self.who.clone();
        let heading = heading.clone();
        self.loading = true;
        Act::Ask(Ask::new(move |world| async move {
            let answer = Pages::new(&world, &who.hub, &who.account, &book).item(&heading).await;
            Came::Topic(book, id, answer.map(Arc::new))
        }))
    }

    fn failed(&mut self, ctx: &Ctx, message: &str) {
        let why = crate::problem::said(&ctx.words, message);
        match &mut self.form {
            Some(Over::Form(_, form)) => form.failed(why),
            Some(Over::Confirm(_, confirm)) => confirm.failed(why),
            _ => self.said = Some((why, true)),
        }
    }
}

impl View for Memories {
    fn of_conversations(&self) -> bool {
        true
    }

    fn start(&mut self, _: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top || self.denied {
            return Vec::new();
        }
        let who = self.who.clone();
        let mut subs = vec![Sub::new("personal memories", move |world, tell| async move {
            let mut failures = 0;
            loop {
                let opened =
                    world.watch_account_records(Some(who.hub.clone()), Some(who.account.clone()), KIND.into()).await;
                match opened {
                    Ok(mut watch) => loop {
                        match watch.next().await {
                            Ok(piece) => {
                                failures = 0;
                                let fresh = !matches!(piece, fastctx_types::account_records::Watched::Changed { .. });
                                if !tell.tell(Came::Refresh(fresh)) {
                                    return;
                                }
                            }
                            Err(e) if e.is_refused() => {
                                tell.tell(Came::Denied(e.to_string()));
                                return;
                            }
                            Err(_) => break,
                        }
                    },
                    Err(e) if e.is_refused() => {
                        tell.tell(Came::Denied(e.to_string()));
                        return;
                    }
                    Err(_) => {}
                }
                failures += 1;
                fastctx_client::again::pause(&world, failures, None).await;
            }
        })];
        if let Some(headings) = self.captions(ctx) {
            subs.push(headings);
        }
        subs
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Denied(reason) => {
                self.denied = true;
                self.document = None;
                self.current = None;
                self.form = None;
                self.query.clear();
                self.scope = PERSONAL.into();
                self.journal = Journal::default();
                self.jump = None;
                self.dirty = false;
                let message = if reason.contains("private device") {
                    ctx.words.pick(
                        "请在本人未共享的设备上查看记忆。恢复权限后按 r 重试。",
                        "Use a private device signed in to this account. Press r after access is restored.",
                    )
                } else {
                    &reason
                };
                self.failed(ctx, message);
            }
            Came::Refresh(fresh) => {
                self.fresh |= fresh;
                if fresh && matches!(self.form, Some(Over::Sources(_))) {
                    self.form = None;
                }
                return self.refresh();
            }
            Came::Captions(names) => {
                if let Some(current) = &self.current
                    && !self.denied
                {
                    self.journal.remember(current, names);
                }
            }
            Came::Topic(book, id, outcome) => {
                self.loading = false;
                if self.denied || self.reading {
                    return Act::Stay;
                }
                if self.current.as_ref().is_none_or(|r| !Arc::ptr_eq(&r.book, &book))
                    || self.selected().is_none_or(|e| e.id != id)
                {
                    return self.article();
                }
                let next = self.deferred.take();
                match outcome {
                    Ok(full) => {
                        if let Some(reading) = self.current.as_mut() {
                            reading.topic = Some(full);
                        }
                        if let Some((expected, key)) = next
                            && expected == id
                            && !self.busy
                            && self.form.is_none()
                        {
                            return self.actions(ctx, &key);
                        }
                    }
                    Err(why) => self.failed(ctx, &why),
                }
            }
            Came::Read(_) if self.denied => {
                self.reading = false;
                if self.dirty {
                    return self.refresh();
                }
            }
            _ if self.denied => self.busy = false,
            Came::Read(read) => {
                self.reading = false;
                if self.dirty {
                    return self.refresh();
                }
                match read {
                    Ok(current) => {
                        if self.current.as_ref().is_none_or(|old| {
                            old.book.key != current.book.key
                                || old.book.version != current.book.version
                                || old.book.entries != current.book.entries
                        }) {
                            self.document = None;
                        }
                        let previous = self.selected().map(|entry| (self.scope.clone(), entry.id));
                        self.journal.retain(&current);
                        self.scope = current.book.key.clone();
                        self.current = Some(current);
                        if matches!(self.said, Some((_, true))) {
                            self.said = None;
                        }
                        if let Some((scope, id)) = self.jump.take() {
                            if let Some(at) =
                                self.visible().iter().position(|entry| scope == self.scope && entry.id == id)
                            {
                                self.list.selected = at;
                                self.chapter = Chapter::Archive;
                            } else {
                                self.said = Some((
                                    ctx.words.pick("这篇记忆已不可用", "This topic is no longer available").into(),
                                    true,
                                ));
                            }
                        } else if let Some((scope, id)) = previous
                            && self.scope == scope
                            && let Some(at) = self.visible().iter().position(|entry| entry.id == id)
                        {
                            self.list.selected = at;
                        }
                        return self.article();
                    }
                    Err(why) => {
                        self.current = None;
                        self.journal = Journal::default();
                        self.document = None;
                        self.failed(ctx, &why);
                    }
                }
            }
            Came::Logins(result) => {
                self.busy = false;
                match result {
                    Ok(logins) => self.choose_login(ctx, logins),
                    Err(why) => self.failed(ctx, &why),
                }
            }
            Came::Changed(result) | Came::Exported(result) => {
                self.busy = false;
                match result {
                    Ok(()) => {
                        self.form = None;
                        self.said = Some((ctx.words.pick("已保存", "Saved").into(), false));
                        return self.refresh();
                    }
                    Err(why) => self.failed(ctx, &why),
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.busy {
            return Act::Stay;
        }
        self.deferred = None;
        if let Some(page) = &mut self.document {
            if matches!(page.key(ctx, key), Act::Back) {
                self.document = None;
            }
            return Act::Stay;
        }
        if self.form.is_some() {
            return self.edit(ctx, &key);
        }
        if let Some(act) = self.chapter_key(ctx, &key) {
            return act;
        }
        self.actions(ctx, &key)
    }

    fn typing(&self) -> bool {
        self.form.is_some() || self.document.as_ref().is_some_and(View::typing)
    }

    fn paste(&mut self, ctx: &Ctx, text: String) -> Act {
        if let Some(page) = &mut self.document {
            return page.paste(ctx, text);
        }
        match &mut self.form {
            Some(Over::Form(_, form)) => form.paste(&text),
            Some(Over::Projects(menu)) => menu.paste(&text),
            Some(Over::Sources(menu)) => menu.paste(&text),
            Some(Over::Login(menu)) => menu.paste(&text),
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        if let Some(page) = &mut self.document {
            page.draw(ctx, frame, area);
        } else {
            self.paint(ctx, frame, area);
        }
    }
}
