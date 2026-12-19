//! One version supplies all pages. A changed source, denied request or
//! partial read aborts the stream before a file can become visible.
use super::lookup::{batches, ordered};
use crate::World;
use fastctx_types::{
    AccountName, HubName,
    memories::{Book, Collection, Entry},
};
use std::{
    collections::HashSet,
    io::{self, Write},
    num::NonZeroU32,
    path::Path,
};

pub struct Pages<'a> {
    world: &'a World,
    hub: &'a HubName,
    user: &'a AccountName,
    directory: &'a Collection,
}

impl<'a> Pages<'a> {
    pub fn new(world: &'a World, hub: &'a HubName, user: &'a AccountName, directory: &'a Collection) -> Self {
        Self { world, hub, user, directory }
    }

    fn book(&self, entries: &[Entry]) -> Book {
        Book { project: self.directory.project.clone(), entries: entries.to_vec(), ..Book::default() }
    }

    async fn fill(&self, mut book: Book) -> Result<Book, String> {
        loop {
            let ids = book.missing();
            if ids.is_empty() {
                return Ok(book);
            }
            let version = self.directory.version.ok_or("a memory page has no version")?;
            let page = self
                .world
                .account_records(Some(self.hub.clone()), Some(self.user.clone()), book.request_page(version, &ids))
                .await
                .map_err(|e| e.to_string())?;
            book.fill_page(version, &ids, page)?;
        }
    }

    pub async fn item(&self, heading: &Entry) -> Result<Entry, String> {
        self.fill(self.book(std::slice::from_ref(heading))).await?.entries.pop().ok_or_else(|| "empty topic".into())
    }

    /// Interactive exact search keeps the browser's display order.
    pub async fn matching(&self, query: &str) -> Result<HashSet<u64>, String> {
        let mut found = HashSet::new();
        let query = query.to_lowercase();
        for batch in batches(&self.directory.entries) {
            for entry in self.fill(self.book(batch)).await?.entries {
                if [&entry.title, &entry.description, &entry.section, &entry.text]
                    .into_iter()
                    .chain(&entry.terms)
                    .any(|s| s.to_lowercase().contains(&query))
                {
                    found.insert(entry.id);
                }
            }
        }
        Ok(found)
    }

    pub async fn lookup(&self, words: &str, page: NonZeroU32) -> Result<String, String> {
        let book = self.book(&self.directory.entries);
        super::lookup(&book, None, words, page, false, |b| self.fill(b)).await
    }

    async fn write(
        &self,
        words: Option<&str>,
        envelope: bool,
        mut emit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), String> {
        let mut send = |part: &[u8]| emit(part).map_err(|e| e.to_string());
        let ranked;
        let entries = if let Some(words) = words {
            let book = self.book(&self.directory.entries);
            ranked = ordered(book, words, &|batch| self.fill(batch)).await?;
            &ranked.entries
        } else {
            if envelope {
                send(br#"{"kind":"collection","collection":"#)?;
            }
            let d = self.directory;
            let fields = serde_json::json!({"key":d.key,"version":d.version,"project":d.project}).to_string();
            send(&fields.as_bytes()[..fields.len() - 1])?;
            send(br#","entries":"#)?;
            &d.entries
        };
        send(b"[\n")?;
        let mut first = true;
        for group in batches(entries) {
            let page = self.fill(self.book(group)).await?;
            for entry in page.entries {
                if !first {
                    send(b",\n")?;
                }
                first = false;
                let document = serde_json::json!({"id":entry.id,"name":entry.title,"description":entry.description,
                    "text":entry.text,"changed":entry.changed,"category":entry.category,"about_owner":entry.about_owner()});
                send(&serde_json::to_vec_pretty(&document).map_err(|e| e.to_string())?)?;
            }
        }
        send(b"\n]")?;
        if words.is_none() {
            send(if envelope { b"}}" } else { b"}" })?;
        }
        send(b"\n")
    }

    pub async fn print(&self, words: Option<&str>) -> Result<(), String> {
        let mut out = io::BufWriter::new(io::stdout());
        self.write(words, true, |b| out.write_all(b)).await?;
        out.flush().map_err(|e| e.to_string())
    }

    pub async fn export(&self, path: &Path) -> Result<(), String> {
        let mut out = fastctx_platform::Staged::create(path, Some(0o600)).map_err(|e| e.to_string())?;
        self.write(None, false, |b| out.write_all(b)).await?;
        out.commit_new().map_err(|e| e.to_string())
    }
}
