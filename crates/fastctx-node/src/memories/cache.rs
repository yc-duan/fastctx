//! Each active link holds at most one account projection. Read collections
//! on demand and discard them immediately when their source changes.

use super::{Library, Node, Owner, inputs::Inputs, owner};
use fastctx_net::{
    link::{Link, Status},
    memories,
};
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    access::{Acting, HubId},
    account_records::Changed,
    memories::{Book, KIND, PERSONAL, Project, SETTINGS, STATUS},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{broadcast::error::RecvError, watch};

const HOT: usize = 16;

#[derive(Default)]
pub(crate) struct Libraries(Mutex<BTreeMap<HubId, Arc<Library>>>, Mutex<BTreeSet<HubId>>);

impl Libraries {
    pub(super) fn disabled(&self, hub: &HubId) -> bool {
        self.1.lock().contains(hub)
    }

    pub(super) fn active(&self) -> Vec<Arc<Library>> {
        self.0.lock().values().cloned().collect()
    }

    pub(super) fn assigned(&self, grant: &str) -> Option<Arc<Library>> {
        self.0.lock().values().find(|library| library.inbox.accepts(grant)).cloned()
    }

    pub(super) fn current(&self, library: &Library) -> bool {
        self.0.lock().get(&library.account().hub).is_some_and(|v| std::ptr::eq(v.as_ref(), library))
    }

    pub(super) fn for_actor(&self, node: &Node, acting: &Acting) -> Option<Arc<Library>> {
        let library = match acting {
            Acting::Accounts { accounts } => {
                let [one] = accounts.as_slice() else { return None };
                self.0.lock().get(&one.hub)?.clone()
            }
            Acting::Here => {
                let active = self.0.lock();
                if active.len() != 1 || node.links().len() != 1 {
                    return None;
                }
                active.values().next()?.clone()
            }
        };
        if library.settings.import.is_some()
            || !library.current(node)
            || !library.permits(&library.link.view().me, acting)
        {
            return None;
        }
        Some(library)
    }

    /// During import the foreground has no archive. Only the selected
    /// organizer can request source pages under its current assignment.
    pub(super) fn for_source(
        &self,
        node: &Node,
        acting: &Acting,
        from: &fastctx_types::MachineName,
    ) -> Option<Arc<Library>> {
        if let Some(library) = self.for_actor(node, acting) {
            return Some(library);
        }
        let Acting::Accounts { accounts } = acting else {
            return None;
        };
        let [one] = accounts.as_slice() else {
            return None;
        };
        let library = self.0.lock().get(&one.hub)?.clone();
        if !library.current(node)
            || !library.permits(&library.link.view().me, acting)
            || memories::runner(&library.link.view(), &one.account, library.settings.runner.worker())
                .is_none_or(|m| m.name != *from)
        {
            return None;
        }
        Some(library)
    }

    fn close(&self, link: &Arc<Link>) {
        let mut all = self.0.lock();
        if all.get(link.hub()).is_some_and(|v| Arc::ptr_eq(&v.link, link)) {
            all.remove(link.hub());
        }
    }
}

#[derive(Default)]
pub(super) struct Books {
    data: Mutex<Cache>,
    portrait: Mutex<Option<(String, Arc<str>)>>,
    reading: tokio::sync::Mutex<()>,
    preparing: Mutex<BTreeMap<String, watch::Receiver<()>>>,
}

#[derive(Default)]
struct Cache {
    entries: BTreeMap<String, (Instant, Option<u64>, Arc<Book>)>,
    // The writer may receive its own invalidation before its write receipt.
    // Reject a stale result, but do not refetch what the receipt confirms.
    latest: BTreeMap<String, u64>,
    epoch: u64,
}

impl Cache {
    fn accepts(&self, key: &str, version: Option<u64>, epoch: u64) -> bool {
        epoch == self.epoch
            && self.latest.get(key).is_none_or(|v| Some(*v) <= version)
            && self.entries.get(key).is_none_or(|(_, v, _)| *v < version)
    }
}

impl Books {
    /// Cold reads continue for the next input if a turn's short wait
    /// expires. Concurrent openings of the same scope wait on one task.
    pub(super) fn prepare(library: &Arc<Library>, project: Option<Project>) -> Option<watch::Receiver<()>> {
        let books = &library.books;
        if books.held(project.as_ref()).is_some()
            && books.held(None).is_some_and(|book| books.introduction(&book).is_some())
        {
            return None;
        }
        let key = project.as_ref().map_or(PERSONAL, |p| p.id.as_str());
        let mut preparing = books.preparing.lock();
        if let Some(opening) = preparing.get(key)
            && opening.has_changed().is_ok()
        {
            return Some(opening.clone());
        }
        preparing.retain(|_, read| read.has_changed().is_ok());
        if preparing.len() >= HOT {
            return None;
        }
        let (pending, opened) = watch::channel(());
        preparing.insert(key.to_owned(), opened.clone());
        drop(preparing);
        let library = library.clone();
        fastctx_platform::task::spawn(async move {
            let _pending = pending;
            let books = &library.books;
            let _ = books.warm(&library, None).await;
            let portrait = async {
                let Some((version, personal)) = books.versioned(None) else { return };
                if books.introduction(&personal).is_some() {
                    return;
                }
                let Some(row) = Self::owner_article(&personal) else { return };
                let stamp = row.stamp();
                let mut page = Book { entries: vec![row.clone()], ..Book::default() };
                if library.articles.fill(&library, version, &mut page).await.is_ok()
                    && books.held(None).is_some_and(|b| Arc::ptr_eq(&personal, &b))
                    && let Some(entry) = page.entries.pop().filter(|e| e.stamp() == stamp)
                {
                    *books.portrait.lock() = Some((stamp, Arc::from(entry.text)));
                }
            };
            let project = async {
                if project.is_some() {
                    let _ = books.warm(&library, project).await;
                }
            };
            tokio::join!(portrait, project);
        });
        Some(opened)
    }

    fn owner_article(book: &Book) -> Option<&fastctx_types::memories::Entry> {
        book.entries.iter().find(|e| e.about_owner())
    }

    /// None indicates a cold body. The empty string means no introduction
    /// has been written. A cached body is never reused for a changed heading.
    pub(super) fn introduction(&self, personal: &Book) -> Option<Arc<str>> {
        let Some(entry) = Self::owner_article(personal) else { return Some(Arc::from("")) };
        if entry.reference.is_none() {
            return Some(Arc::from(entry.text.as_str()));
        }
        let stamp = entry.stamp();
        self.portrait.lock().as_ref().filter(|(id, _)| *id == stamp).map(|(_, text)| text.clone())
    }

    pub(super) fn epoch(&self) -> u64 {
        self.data.lock().epoch
    }

    pub(super) fn versioned(&self, project: Option<&Project>) -> Option<(Option<u64>, Arc<Book>)> {
        let mut data = self.data.lock();
        let (at, version, book) = data.entries.get_mut(project.map_or(PERSONAL, |p| p.id.as_str()))?;
        *at = Instant::now();
        Some((*version, book.clone()))
    }

    pub(super) fn changed(&self, key: Option<&str>, version: Option<u64>) {
        let mut data = self.data.lock();
        if let (Some(key), Some(version)) = (key, version) {
            if data.latest.len() >= HOT * 2 && !data.latest.contains_key(key) {
                data.latest.clear();
                data.epoch = data.epoch.wrapping_add(1);
            }
            let known = data.latest.entry(key.to_owned()).or_default();
            *known = (*known).max(version);
            if data.entries.get(key).is_some_and(|(_, current, _)| *current < Some(version)) {
                data.entries.remove(key);
            }
        } else {
            data.epoch = data.epoch.wrapping_add(1);
            data.latest.clear();
            data.entries.clear();
        }
    }

    pub(super) fn held(&self, project: Option<&Project>) -> Option<Arc<Book>> {
        let mut data = self.data.lock();
        let (accessed, _, book) = data.entries.get_mut(project.map_or(PERSONAL, |p| p.id.as_str()))?;
        *accessed = Instant::now();
        Some(book.clone())
    }

    pub(super) async fn warm(&self, library: &Library, project: Option<Project>) -> Result<(), String> {
        if self.held(project.as_ref()).is_some() {
            return Ok(());
        }
        let _reading = self.reading.lock().await;
        if self.held(project.as_ref()).is_some() {
            return Ok(());
        }
        let epoch = self.data.lock().epoch;
        let (version, book) = memories::book(&library.link, &library.account().account, project).await?;
        let mut data = self.data.lock();
        if !data.accepts(book.key(), version, epoch) {
            return Ok(());
        }
        Self::put(&mut data, version, book);
        Ok(())
    }

    pub fn published(&self, version: u64, book: Book, epoch: u64) {
        let mut data = self.data.lock();
        if data.accepts(book.key(), Some(version), epoch) {
            Self::put(&mut data, Some(version), book);
        }
    }

    fn put(data: &mut Cache, version: Option<u64>, book: Book) {
        if data.entries.len() >= HOT
            && !data.entries.contains_key(book.key())
            && let Some(key) = data
                .entries
                .iter()
                .filter(|(key, _)| key.as_str() != PERSONAL)
                .min_by_key(|(_, (last, _, _))| *last)
                .map(|(key, _)| key.clone())
        {
            data.entries.remove(&key);
        }
        data.entries.insert(book.key().to_owned(), (Instant::now(), version, Arc::new(book)));
    }
}

pub(crate) fn follow(node: &Arc<Node>, link: &Arc<Link>) {
    let (notify, receive) = tokio::sync::watch::channel(None::<Arc<Library>>);
    let (copies, files) = tokio::sync::watch::channel(None::<Arc<Library>>);
    // A restricted file projection on another network must not disable
    // the in-memory scheduler. It has its own account and lease checks.
    let (schedule, dreams) = tokio::sync::watch::channel(None::<Arc<Library>>);
    let scheduler = node.clone();
    fastctx_platform::lasting::spawn(move || super::dream::serve(scheduler.clone(), dreams.clone()));
    let (reader, connection) = (node.clone(), link.clone());
    fastctx_platform::lasting::spawn(move || {
        follow_link(reader.clone(), connection.clone(), notify.clone(), copies.clone(), schedule.clone())
    });
    let worker = node.clone();
    let workers = receive;
    fastctx_platform::lasting::spawn(move || super::worker::serve(worker.clone(), workers.clone()));
    let reader = node.clone();
    fastctx_platform::lasting::spawn(move || super::files::serve(reader.clone(), files.clone()));
}

async fn load(node: &Node, link: &Arc<Link>, who: &Owner) -> Result<Option<Arc<Library>>, String> {
    let (version, settings) = memories::settings(link, &who.account.account).await?;
    if owner(link).as_ref() != Some(who) || !node.link_of(link.hub()).is_some_and(|l| Arc::ptr_eq(&l, link)) {
        return Err("memory account changed".into());
    }
    let (Some(revision), Some(settings)) = (version, settings.filter(|s| s.on)) else {
        node.memories.1.lock().insert(link.hub().clone());
        return Ok(None);
    };
    settings.validate()?;
    if settings.import.is_some() {
        node.memories.1.lock().insert(link.hub().clone());
    } else {
        node.memories.1.lock().remove(link.hub());
    }
    let library = Arc::new(Library {
        link: link.clone(),
        owner: who.clone(),
        revision,
        settings,
        books: Books::default(),
        articles: Default::default(),
        files: Default::default(),
        replica: node.assets.as_ref().map(|a| a.library.clone()),
        inbox: Default::default(),
        dream: Default::default(),
        removed: Default::default(),
    });
    node.memories.0.lock().insert(link.hub().clone(), library.clone());
    Ok(Some(library))
}

fn invalidate(active: &Option<Arc<Library>>, change: &Changed) -> bool {
    let meta = &change.metadata;
    if meta.kind == KIND && meta.key == SETTINGS {
        // A notification may arrive after an initial read of the same
        // revision. Replacing that live worker would orphan its receipts.
        return active.as_ref().is_none_or(|library| {
            change.account == library.account().account && (meta.deleted || meta.version > library.revision)
        });
    }
    if let Some(library) = active
        && change.account == library.account().account
    {
        if meta.kind == KIND && meta.key == fastctx_types::memories::dream::KEY {
            library.dream.changed();
        }
        if meta.kind == KIND && meta.key != STATUS && fastctx_types::memories::scope_key(&meta.key) {
            library.books.changed(Some(&meta.key), Some(meta.version));
            library.files.changed(Some(&meta.key), library.coordinator() || library.assigned(&meta.key));
        }
        let deleted = meta.kind == fastctx_types::owned_records::KIND && meta.deleted;
        if deleted {
            library.removed.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
        // A queued document can disappear while its source remains
        // offline. Rebuild the outstanding list without waiting for it.
        if library.settings.import.is_some() && (deleted || meta.kind == fastctx_types::history::RECORD_KIND) {
            return true;
        }
    }
    false
}

async fn follow_link(
    node: Arc<Node>,
    link: Arc<Link>,
    selected: tokio::sync::watch::Sender<Option<Arc<Library>>>,
    copies: watch::Sender<Option<Arc<Library>>>,
    schedule: watch::Sender<Option<Arc<Library>>>,
) {
    let mut changes = link.record_changes();
    let mut status = link.subscribe();
    let mut views = node.views.subscribe();
    let mut active = None;
    let mut observed = None;
    let mut inputs = None;
    let mut copying = false;
    let mut retry = crate::again::Again::default();
    node.memories.close(&link);
    selected.send_replace(None);
    schedule.send_replace(None);
    copies.send_replace(None);
    loop {
        if matches!(&*status.borrow_and_update(), Status::Stopped { .. })
            || !node.link_of(link.hub()).is_some_and(|l| Arc::ptr_eq(&l, &link))
        {
            break;
        }
        let who = owner(&link);
        if who != observed || (who.is_none() && active.is_some()) {
            node.memories.close(&link);
            active = None;
            copying = false;
            crate::replicas::cleanup::schedule(&node);
            selected.send_replace(None);
            schedule.send_replace(None);
            copies.send_replace(None);
            inputs = None;
            let directory = link.view();
            if let Some(who) = &who {
                match tokio::time::timeout(Duration::from_secs(15), load(&node, &link, who)).await {
                    Ok(Ok(started)) => {
                        retry = Default::default();
                        active = started;
                        schedule.send_replace(active.clone());
                        crate::replicas::cleanup::schedule(&node);
                        inputs = active.as_ref().map(|library| Inputs::of(&directory, &library.account().account));
                        selected.send_replace(active.clone().filter(|l| l.runner()));
                    }
                    _ => {
                        observed = None;
                        tokio::select! {
                            () = tokio::time::sleep(retry.next()) => {},
                            _ = status.changed() => {},
                        }
                        continue;
                    }
                }
            }
            observed = who;
        }
        // Sharing the whole computer on another network changes the
        // eligibility of this projection without changing this link.
        let allowed = active.as_ref().is_some_and(|lib| super::files::enabled(&node, lib));
        if allowed != copying {
            copying = allowed;
            if let Some(lib) = active.as_ref() {
                lib.files.changed(None, false);
            }
            copies.send_replace(if allowed { active.clone() } else { None });
            crate::replicas::cleanup::schedule(&node);
        }
        tokio::select! {
            result = changes.recv() => match result {
                Ok(Some(change)) => {
                    if invalidate(&active, &change) { observed = None; }
                }
                Ok(None) => {
                    if let (Some(library), Some(prior)) = (&active, &inputs) {
                        let current = Inputs::of(&link.view(), &library.account().account);
                        if !current.retains(prior) || (&current != prior && library.settings.workers().any(|r| r.worker().is_empty())) {
                            observed = None;
                        } else if &current != prior {
                            // Rebuild the intake after recording the current
                            // batch. Replacing the library here would make
                            // the organizer spend another turn on that batch.
                            inputs = Some(current);
                            selected.send_replace(active.clone().filter(|l| l.runner()));
                        }
                    }
                }
                Err(RecvError::Lagged(_)) => observed = None,
                Err(RecvError::Closed) => break,
            },
            result = views.changed() => if result.is_err() { break },
            result = status.changed() => if result.is_err() { break },
        }
    }
    node.memories.close(&link);
    crate::replicas::cleanup::schedule(&node);
    selected.send_replace(None);
    schedule.send_replace(None);
    copies.send_replace(None);
}
