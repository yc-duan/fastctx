//! The worker sees only one project and the owner's personal collection.
//! All mutations are staged until the host acknowledges the entire turn.

mod directory;
mod edit;
mod read;
mod tools;

use super::{Library, Node, work::Wake};
pub(super) use directory::Directory;
use fastctx_net::memories;
use fastctx_types::memories::{Activity, Book, Change, Entry, PERSONAL, Project};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) fn instructions(project: bool, migrating: bool) -> String {
    let scope = if project {
        "Update only this project's archive. Personal topics (p...) are read-only references. Keep their contents out of project records."
    } else {
        "Update the personal archive. Keep unrelated activities separate, even when they use the same names."
    };
    let import = if migrating { include_str!("organize/migration.txt") } else { "" };
    format!("{scope}\n{import}{}", include_str!("organize/instructions.txt"))
}

pub(super) struct Archive {
    pub version: Option<u64>,
    opened: Timestamp,
    valid_until: Option<Timestamp>,
    original: Arc<Book>,
    current: Arc<Book>,
    global: Option<Arc<Book>>,
    pub project: Option<Project>,
    removed: u64,
    loaded: BTreeMap<String, Entry>,
    read: BTreeSet<String>,
    parts: BTreeMap<String, BTreeSet<usize>>,
    restore: BTreeMap<u64, usize>,
    pub received: Vec<Received>,
    attempts: usize,
}

pub(super) struct Received {
    pub wake: Wake,
    number: u64,
    first: u64,
    pub done: bool,
}

impl Archive {
    pub async fn load(library: &Arc<Library>, project: Option<Project>) -> Result<Self, String> {
        library.books.warm(library, project.clone()).await?;
        let global = if project.is_some() {
            library.books.warm(library, None).await?;
            Some(library.books.held(None).ok_or("the personal library changed")?)
        } else {
            None
        };
        let (version, book) = library.books.versioned(project.as_ref()).ok_or("the project library changed")?;
        let opened = Timestamp::now();
        // A topic can expire without a version change. Stop using the
        // old context if that happens while Codex is still working.
        let valid_until = book
            .entries
            .iter()
            .chain(global.iter().flat_map(|b| b.entries.iter()).filter(|e| !e.supplemental()))
            .filter(|e| !e.pinned && e.current(opened))
            .filter_map(|e| e.expires)
            .min();
        Ok(Self {
            version,
            opened,
            valid_until,
            original: book.clone(),
            current: book,
            global,
            project,
            removed: library.removed.load(std::sync::atomic::Ordering::Acquire),
            read: BTreeSet::new(),
            loaded: BTreeMap::new(),
            parts: BTreeMap::new(),
            restore: BTreeMap::new(),
            received: Vec::new(),
            attempts: 0,
        })
    }

    pub fn valid(&self, node: &Node, library: &Library) -> bool {
        self.valid_until.is_none_or(|end| Timestamp::now() < end)
            && library.current(node)
            && library.runner()
            && self.removed == library.removed.load(std::sync::atomic::Ordering::Acquire)
            && library.books.versioned(self.project.as_ref()).is_some_and(|(v, _)| v == self.version)
            && self
                .global
                .as_ref()
                .is_none_or(|global| library.books.held(None).is_some_and(|b| Arc::ptr_eq(global, &b)))
            && self.received.iter().all(|r| r.wake.valid(node, library))
    }

    fn key(&self) -> &str {
        self.project.as_ref().map_or(PERSONAL, |p| p.id.as_str())
    }

    fn handle(&self, id: u64) -> String {
        format!("{}{id}", if self.project.is_some() { 't' } else { 'p' })
    }

    fn topics(&self) -> impl Iterator<Item = (String, &Entry)> {
        let now = self.opened;
        self.current
            .entries
            .iter()
            .map(|e| (self.handle(e.id), e))
            .chain(
                self.global
                    .iter()
                    .flat_map(|b| b.entries.iter())
                    // A pending personal note may only be processed in
                    // its own archive. Completed personal topics can be
                    // consulted from any of this person's projects.
                    .filter(|e| !e.supplemental())
                    .map(|e| (format!("p{}", e.id), e)),
            )
            .filter(move |(_, e)| e.current(now))
    }

    fn summary(&self, name: &str, entry: &Entry) -> Value {
        // An unusually long user title must not prevent the rest of the
        // directory from being delivered. The entry itself is unchanged.
        let title = &entry.title[..entry.title.floor_char_boundary(600)];
        json!({"topic":name,"title":title,"description":entry.description,"section":entry.section,
            "terms":entry.terms,"category":entry.category,
            "locked":entry.pinned || (self.project.is_some() && name.starts_with('p')),"date":entry.changed,"note":entry.supplemental()})
    }

    pub fn stamps(&self) -> BTreeMap<String, String> {
        self.topics().map(|(name, e)| (name, e.stamp())).collect()
    }

    pub fn needs_new_thread(&self, directory: &Directory) -> bool {
        let current = self.stamps();
        directory.versions.iter().any(|(k, v)| current.get(k) != Some(v))
    }

    fn speaker(evidence: &fastctx_types::memories::Evidence) -> &'static str {
        use fastctx_types::memories::Origin;
        match evidence.origin {
            Origin::Conversation if evidence.user => "user",
            Origin::Conversation => "assistant",
            Origin::History { .. } => "classic note",
            Origin::Plan { .. } => "plan",
            Origin::Note => "assistant note",
        }
    }

    fn pending(&self) -> Vec<u64> {
        self.received.iter().filter_map(|r| (!r.done).then_some(r.number)).collect()
    }

    pub fn complete(&self) -> bool {
        !self.received.is_empty() && self.received.iter().all(|r| r.done)
    }

    pub async fn publish(&self, node: &Node, library: &Library) -> Result<Activity, String> {
        if !self.complete() {
            return Err("the archivist left a wake unacknowledged".into());
        }
        if !self.valid(node, library) {
            return Err("the memory assignment or source changed".into());
        }
        let mut result = Activity {
            at: Timestamp::now(),
            source: self.received[0].wake.activity(),
            added: 0,
            updated: 0,
            removed: 0,
            topics: Vec::new(),
        };
        if Arc::ptr_eq(&self.original, &self.current) {
            return Ok(result);
        }
        let change = Change::between(&self.original, &self.current, library.revision);
        if change.empty() {
            return Ok(result);
        }
        result.added = change.put.iter().filter(|entry| entry.id > self.original.next).count() as u32;
        result.updated = change.put.len() as u32 - result.added;
        result.removed = change.remove.len() as u32;
        result.topics = change.put.iter().take(Activity::LINKS).map(|entry| entry.id).collect();
        let epoch = library.books.epoch();
        let payload = json!({"changes":change});
        let version =
            memories::write(&library.link, &library.account().account, self.key(), self.version, &payload).await?;
        library.books.published(version, self.current.directory(), epoch);
        Ok(result)
    }
}
