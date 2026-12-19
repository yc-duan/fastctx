//! Directory delivery is independent from body reads. A new thread starts
//! with the full index whenever it fits. A compacted one must reestablish
//! its view before it can edit an article from an earlier context.

use super::{Archive, Entry, Received, Value, Wake, json};
use fastctx_types::memories::source::Passage;
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::memories) struct Directory {
    pub(super) versions: BTreeMap<String, String>,
    listed: BTreeSet<String>,
    next_wake: u64,
    next_passage: u64,
    budget: usize,
    restored: bool,
}

impl Directory {
    pub(in crate::memories) fn new(window: Option<u64>) -> Self {
        // Count serialized bytes, allowing even a byte per token for
        // unusual identifiers. Leave room for input, tools and output.
        let budget = (window.unwrap_or(128_000).min(1_048_576) / 2) as usize;
        Self {
            versions: BTreeMap::new(),
            listed: BTreeSet::new(),
            next_wake: 0,
            next_passage: 0,
            budget,
            restored: false,
        }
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
        if entry.pinned || (self.project.is_some() && name.starts_with('p')) {
            row["locked"] = json!(true);
        }
        if entry.supplemental() {
            row["note"] = json!(true);
        }
        row
    }

    fn changes(&self, directory: &mut Directory, mut wake: Option<&mut Wake>) -> Value {
        let mut rows = Vec::new();
        let mut left = directory.budget;
        let mut total = 0;
        let mut next = None;
        let mut notes = Vec::new();
        // Keep the ordinary read order so the first omitted row is a
        // valid read({start}) cursor. A note must carry its own passage.
        for (name, entry) in self.topics() {
            let index = total;
            total += 1;
            if directory.listed.contains(&name) {
                continue;
            }
            if entry.supplemental() && wake.is_some() {
                notes.push((index, name, entry));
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
        // Supplements have a separate small allowance so that even the
        // last one in a long collection is considered for absorption.
        let mut allowance = 24_000;
        for (index, name, entry) in notes {
            let row = self.heading(&name, entry);
            let size = row.to_string().len() + json!(entry.text).to_string().len() + 1;
            if size > allowance {
                next = Some(next.map_or(index, |n| n.min(index)));
                continue;
            }
            allowance -= size;
            if let Some(proof) = entry.evidence.first()
                && let Some(source) = &mut wake
            {
                let mut origin = proof.clone();
                origin.quote.clear();
                source.passages.push(Passage { evidence: origin, text: entry.text.clone() });
            }
            rows.push(row);
            directory.listed.insert(name);
        }
        json!({
            "scope": self.project.as_ref().map_or("personal",|p|p.name.as_str()),
            "directory_changes":rows, "directory_size":total,
            "more_topics":next.is_some(), "next_start":next,
        })
    }

    pub(super) fn passage(id: u64, passage: &Passage, text: &str) -> Value {
        let e = &passage.evidence;
        json!({"passage":id,"source":e.source(),"origin":e.origin,
            "at":e.at,"speaker":Self::speaker(e),"text":text})
    }

    pub(in crate::memories) fn accept(&mut self, mut wake: Wake, directory: &mut Directory) -> String {
        directory.next_wake += 1;
        let number = directory.next_wake;
        let mut body = self.changes(directory, Some(&mut wake));
        let first = directory.next_passage + 1;
        let passages = wake
            .passages
            .iter()
            .map(|p| {
                directory.next_passage += 1;
                Self::passage(directory.next_passage, p, &p.text)
            })
            .collect::<Vec<_>>();
        body["wake"] = json!(number);
        body["reason"] = json!(wake.reason);
        body["passages"] = Value::Array(passages);
        body["continued"] = json!(wake.ticket.more);
        self.received.push(Received { wake, number, first, done: false });
        body["pending_wakes"] = json!(self.pending());
        body.to_string()
    }

    pub(in crate::memories) fn restoring(&self) -> bool {
        !self.restore.is_empty()
    }

    pub(in crate::memories) fn refresh(&mut self, directory: &mut Directory) -> String {
        directory.compacted();
        self.restate(directory)
    }

    pub(in crate::memories) fn restate(&mut self, directory: &mut Directory) -> String {
        self.read.clear();
        self.parts.clear();
        self.restore = self.pending().into_iter().map(|wake| (wake, 0)).collect();
        directory.listed.clear();
        let mut body = self.changes(directory, None);
        body["pending_wakes"] = json!(self.pending());
        body["after_compaction"] = json!(
            "Resume pending wakes only. Call read with each pending wake, following next_start until the end. Reread related topics before revising. Changes already staged are reflected here."
        );
        body.to_string()
    }
}
