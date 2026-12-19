//! The worker sees only one project and the owner's personal collection.
//! Each accepted article is durable independently of the host lifetime.

mod batch;
mod directory;
mod edit;
mod find;
mod intake;
mod lines;
mod read;
mod tools;

use super::{Library, Node, work::Wake};
pub(super) use directory::Directory;
use fastctx_net::memories;
use fastctx_types::memories::{Activity, Book, Change, Entry, PERSONAL, Project};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub(super) fn instructions(project: bool, migrating: bool) -> String {
    let scope = if migrating {
        "Keep the archives of different projects separate."
    } else if project {
        "You start in a project archive. Personal topics are references until you select the personal archive."
    } else {
        "You start in the owner’s personal archive."
    };
    let import = if migrating { include_str!("organize/migration.txt") } else { "" };
    format!("{scope}\n{import}{}", include_str!("organize/instructions.txt"))
}

pub(super) struct Archive {
    pub version: Option<u64>,
    assigned: String,
    original: Arc<Book>,
    current: Arc<Book>,
    global: Option<Arc<Book>>,
    pub project: Option<Project>,
    removed: u64,
    loaded: BTreeMap<String, Entry>,
    pub received: Vec<Received>,
    pub activity: Option<Activity>,
    pub publication_error: bool,
    pub dream: Option<String>,
    pub history: Vec<Value>,
    pub research: super::research::Research,
}

pub(super) struct Received {
    pub wake: Wake,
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
        Ok(Self {
            version,
            assigned: book.key().into(),
            original: book.clone(),
            current: book,
            global,
            project,
            removed: library.removed.load(std::sync::atomic::Ordering::Acquire),
            loaded: BTreeMap::new(),
            received: Vec::new(),
            activity: None,
            publication_error: false,
            dream: None,
            history: Vec::new(),
            research: Default::default(),
        })
    }

    pub fn valid(&self, node: &Node, library: &Library) -> bool {
        library.current(node)
            && self.dream.as_deref().map_or_else(|| library.runner(), |token| library.dream.authorized(token))
            && self.removed == library.removed.load(std::sync::atomic::Ordering::Acquire)
            && library.books.versioned(self.project.as_ref()).is_some_and(|(v, _)| v == self.version)
            && self
                .global
                .as_ref()
                .is_none_or(|global| library.books.held(None).is_some_and(|b| Arc::ptr_eq(global, &b)))
            && self.received.iter().all(|r| r.wake.valid(node, library))
    }

    pub(super) fn key(&self) -> &str {
        self.project.as_ref().map_or(PERSONAL, |p| p.id.as_str())
    }

    fn handle(&self, id: u64) -> String {
        format!("{}{id}", if self.project.is_some() { 't' } else { 'p' })
    }

    fn topics(&self) -> impl Iterator<Item = (String, &Entry)> {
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
            .filter(move |(_, e)| self.dream.is_none() || !e.supplemental())
    }

    fn summary(&self, name: &str, entry: &Entry) -> Value {
        // An unusually long user title must not prevent the rest of the
        // directory from being delivered. The entry itself is unchanged.
        let title = &entry.title[..entry.title.floor_char_boundary(600)];
        json!({"topic":name,"title":title,"description":entry.description,"about_owner":entry.about_owner(),
            "category":entry.category,
            "locked":self.project.is_some() && name.starts_with('p'),"date":entry.changed,"note":entry.supplemental()})
    }

    pub fn stamps(&self) -> BTreeMap<String, String> {
        self.topics().map(|(name, e)| (name, e.stamp())).collect()
    }

    pub fn needs_new_thread(&self, directory: &Directory) -> bool {
        let current = self.stamps();
        directory.versions.iter().any(|(k, v)| current.get(k) != Some(v))
    }

    pub(in crate::memories) async fn select(
        &mut self,
        library: &Arc<Library>,
        key: &str,
        directory: &mut Directory,
    ) -> Result<String, String> {
        let project = if key == PERSONAL {
            None
        } else {
            let view = library.link.view();
            Some(
                memories::projects(&view, &library.account().account)
                    .find(|p| p.id.as_str() == key)
                    .ok_or("choose a listed project id")?,
            )
        };
        let mut destination = Self::load(library, project).await?;
        destination.assigned = self.assigned.clone();
        destination.dream = self.dream.clone();
        destination.research = std::mem::take(&mut self.research);
        destination.history = std::mem::take(&mut self.history);
        destination.received = std::mem::take(&mut self.received);
        *self = destination;
        directory.committed(BTreeMap::new());
        Ok(json!({"selected":key,"read":"use read({}) for this archive's directory"}).to_string())
    }

    async fn publish(&mut self, node: &Node, library: &Library) -> Result<Activity, String> {
        if !self.valid(node, library) {
            return Err("the memory assignment or source changed".into());
        }
        let mut result = Activity {
            at: Timestamp::now(),
            source: fastctx_types::memories::WorkSource {
                project: self.project.as_ref().map(|p| p.id.clone()),
                kind: if library.settings.import.is_some() {
                    fastctx_types::memories::SourceKind::Note
                } else {
                    fastctx_types::memories::SourceKind::Conversation
                },
                direct: self.owner_id().is_some(),
            },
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
        let mut payload = json!({"changes":change,"assigned":self.assigned});
        if let Some(id) = &self.dream {
            payload["dream"] = json!(id);
        }
        let version =
            memories::write(&library.link, &library.account().account, self.key(), self.version, &payload).await?;
        let headings = self.current.directory();
        library.books.published(version, headings.clone(), epoch);
        self.version = Some(version);
        self.current = Arc::new(headings);
        self.original = self.current.clone();
        Ok(result)
    }
}
