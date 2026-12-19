//! Directory delivery is independent from body reads. A new thread starts
//! with the full index whenever it fits. A compacted one must reestablish
//! its view before it can edit an article from an earlier context.

use super::{Archive, Entry, Received, Value, Wake, json};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::memories) struct Directory {
    pub(super) versions: BTreeMap<String, String>,
    listed: BTreeSet<String>,
    fresh: bool,
    budget: usize,
    restored: bool,
}

impl Directory {
    pub(in crate::memories) fn new(window: Option<u64>) -> Self {
        // Count serialized bytes, allowing even a byte per token for
        // unusual identifiers. Leave room for input, tools and output.
        let budget = (window.unwrap_or(128_000).min(1_048_576) / 2) as usize;
        Self { versions: BTreeMap::new(), listed: BTreeSet::new(), fresh: true, budget, restored: false }
    }

    pub(in crate::memories) fn fresh(&self) -> bool {
        self.fresh || self.restored
    }

    pub(in crate::memories) fn compacted(&mut self) {
        if self.restored {
            // A full index that immediately induced another compaction
            // must not be replayed at the same size over and over.
            self.budget /= 2;
        }
        self.restored = true;
        self.listed.clear();
    }

    pub(in crate::memories) fn committed(&mut self, versions: BTreeMap<String, String>) {
        self.listed.retain(|name| versions.contains_key(name));
        self.versions = versions;
        self.restored = false;
    }
}

impl Archive {
    fn heading(&self, name: &str, entry: &Entry) -> Value {
        // Category and evidence dates are available on demand. Keep the
        // ordinary wake lean enough to deliver more descriptive headings.
        let mut row = json!({"topic":name,"title":entry.title,"description":entry.description});
        if !entry.section.is_empty() {
            row["section"] = json!(entry.section);
        }
        if !entry.terms.is_empty() {
            row["terms"] = json!(entry.terms);
        }
        if self.project.is_some() && name.starts_with('p') {
            row["locked"] = json!(true);
        }
        if entry.supplemental() {
            row["note"] = json!(true);
        }
        row
    }

    fn changes(&self, directory: &mut Directory) -> Value {
        let mut rows = Vec::new();
        let mut left = directory.budget;
        let mut total = 0;
        let mut next = None;
        // Keep the ordinary read order so the first omitted row is a
        // valid read({start}) cursor.
        for (name, entry) in self.topics() {
            let index = total;
            total += 1;
            if directory.listed.contains(&name) {
                continue;
            }
            if left == 0 {
                next.get_or_insert(index);
                continue;
            }
            let row = self.heading(&name, entry);
            let size = row.to_string().len() + 1;
            if size > left {
                next.get_or_insert(index);
                left = 0;
                continue;
            }
            left -= size;
            rows.push(row);
            directory.listed.insert(name);
        }
        json!({
            "scope": self.project.as_ref().map_or("personal",|p|p.name.as_str()),
            "directory_changes":rows, "directory_size":total,
            "more_topics":next.is_some(), "next_start":next,
        })
    }

    pub(in crate::memories) fn accept(&mut self, wake: Wake, directory: &mut Directory) -> String {
        let mut body = self.changes(directory);
        body["notice"] = Self::notice(&wake);
        if directory.fresh() && !self.history.is_empty() {
            body["previous_correspondence"] = json!(self.history);
        }
        directory.fresh = false;
        if !wake.importing {
            if let Some(source) = &wake.source {
                self.received.retain(|r| r.wake.source.as_ref().is_none_or(|s| s.address != source.address));
            }
            self.received.push(Received { wake, done: false });
        }
        body.to_string()
    }

    pub(in crate::memories) fn refresh(&mut self, directory: &mut Directory) -> String {
        directory.compacted();
        let mut body = self.changes(directory);
        body["notices"] = json!(self.received.iter().map(|r| Self::notice(&r.wake)).collect::<Vec<_>>());
        body["previous_correspondence"] = json!(self.history);
        body["destination"] = json!(self.key());
        body["after_compaction"] = json!("Continue from the saved archive. Look up any sources you need.");
        body.to_string()
    }
}
