//! Read a user-requested snapshot of classic notes and plans, without
//! changing originals, registering a watch per plan, or moving a note into
//! a conversation's next project. An import runs alone until the cutover is committed.

use super::{
    Library, Node, evidence,
    feed::Feed,
    progress::Tracker,
    report::Report,
    work::{self, Ticket, Wake},
};
use fastctx_net::memories;
use fastctx_types::{
    ResidentId,
    account_records::{Request, Response},
    history,
    memories::{Evidence, Origin, Project, source::Passage},
    project::Writer,
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

#[derive(Clone)]
enum Document {
    Topic { project: Project, name: String, version: u64 },
    Note { resident: ResidentId, name: String, version: u64 },
    Plan { resident: ResidentId, version: u64 },
}

impl Document {
    fn resident(&self) -> Option<&ResidentId> {
        match self {
            Self::Note { resident, .. } | Self::Plan { resident, .. } => Some(resident),
            _ => None,
        }
    }
    fn identity(&self) -> (String, u64) {
        match self {
            Self::Topic { project, name, version } => (format!("topic/{}/{name}", project.id), *version),
            Self::Note { resident, name, version } => (format!("note/{resident}/{name}"), *version),
            Self::Plan { resident, version } => (format!("plan/{resident}"), *version),
        }
    }
}

/// Deltas can also arrive while the archivist is working. Queue only
/// changes to documents currently waiting, without polling every old plan.
#[derive(Default)]
pub(super) struct Arrivals {
    wanted: Option<BTreeSet<ResidentId>>,
    excluded: BTreeSet<ResidentId>,
    waiting: BTreeSet<ResidentId>,
    returned: BTreeSet<ResidentId>,
}

impl Arrivals {
    pub fn changed(&mut self, id: &ResidentId) {
        if self.waiting.remove(id) {
            self.returned.insert(id.clone());
        }
    }
    pub fn available(&mut self, id: &ResidentId) {
        self.excluded.remove(id);
        self.changed(id);
    }

    pub fn excluded(&mut self, id: &ResidentId) {
        if self.wanted.as_ref().is_some_and(|ids| !ids.contains(id)) {
            return;
        }
        self.excluded.insert(id.clone());
        self.changed(id);
    }
}

#[derive(Default)]
pub(super) struct Import {
    ready: VecDeque<Document>,
    offline: BTreeMap<ResidentId, Vec<Document>>,
    waiting: usize,
    current: Option<Document>,
    grouped: Vec<Ticket>,
}

impl Import {
    pub async fn open(
        library: &Library,
        feed: &mut Feed,
        tracker: &mut Tracker,
        report: &mut Report,
    ) -> Result<Self, String> {
        let mut jobs = Self::default();
        let Some(requested) = library.settings.import else { return Ok(jobs) };
        if report.status.import == Some(requested) && report.status.import_complete && report.status.remaining == 0 {
            return Ok(jobs);
        }
        let account = &library.account().account;
        for project in memories::projects(&library.link.view(), account) {
            let catalog = library.link.shared_history_catalog(account, &project.id).await?;
            for revision in catalog.documents.iter().rev().filter(|r| !r.retired && !r.deleted) {
                jobs.ready.push_back(Document::Topic {
                    project: project.clone(),
                    name: revision.name.clone(),
                    version: revision.version,
                });
            }
        }
        let mut after = String::new();
        loop {
            let request = Request::MemoryIntake { notes_after: Some(after.clone()) };
            let Response::Listed { entries } = library.link.account_records(account, request).await? else {
                return Err("the history catalog is unavailable".into());
            };
            if entries.is_empty() {
                break;
            }
            for meta in entries {
                if meta.key <= after || meta.kind != history::RECORD_KIND || meta.deleted {
                    return Err("the history catalog changed".into());
                }
                let (id, name) = meta.key.split_once('/').ok_or("invalid conversation note key")?;
                let resident = id.parse().map_err(|_| "invalid conversation note owner")?;
                jobs.ready.push_back(Document::Note { resident, name: name.into(), version: meta.version });
                after = meta.key;
            }
        }
        for (resident, plan) in &feed.versions {
            if !plan.deleted && plan.at <= requested && plan.at < library.settings.since {
                jobs.ready.push_back(Document::Plan { resident: resident.clone(), version: plan.version });
            }
        }
        if let Some(observed) = &mut feed.arrivals {
            let wanted = jobs.ready.iter().filter_map(Document::resident).cloned().collect::<BTreeSet<_>>();
            observed.excluded.retain(|id| wanted.contains(id));
            observed.wanted = Some(wanted);
        }
        // The last report may have been interrupted after a batch reached
        // the archive. Restore completed documents before displaying the
        // counter, even if no more model turns are available today.
        let mut done = BTreeSet::new();
        if report.status.import.is_some() {
            let mut by_shard = jobs
                .ready
                .iter()
                .map(|doc| {
                    let (name, version) = doc.identity();
                    (fastctx_types::memories::Progress::key(&name).0, name, version)
                })
                .collect::<Vec<_>>();
            by_shard.sort_unstable();
            for (_, name, version) in by_shard {
                if tracker.get(library, &name).await?.imported.as_deref() == Some(&version.to_string()) {
                    done.insert(name);
                }
            }
            jobs.ready.retain(|doc| !done.contains(&doc.identity().0));
        }
        report.status.import = Some(requested);
        report.status.import_complete = false;
        report.status.imported = done.len() as u32;
        report.status.skipped = 0;
        jobs.describe(report);
        Ok(jobs)
    }

    pub fn describe(&self, report: &mut Report) {
        report.status.remaining =
            (self.ready.len() + self.waiting + self.grouped.len() + usize::from(self.current.is_some())) as u32;
    }

    pub fn available(&mut self, feed: &mut Feed) {
        let Some(observed) = &mut feed.arrivals else { return };
        for id in std::mem::take(&mut observed.returned) {
            if let Some(docs) = self.offline.remove(&id) {
                self.waiting -= docs.len();
                self.ready.extend(docs);
            }
        }
    }

    pub fn pending(&self) -> bool {
        !self.ready.is_empty()
    }

    pub async fn settled(
        &mut self,
        library: &Library,
        tracker: &mut Tracker,
        report: &mut Report,
        more: bool,
    ) -> Result<(), String> {
        for ticket in self.grouped.drain(..) {
            tracker.save(library, &ticket.name, ticket.checkpoint).await?;
            report.status.imported += 1;
        }
        if let Some(item) = self.current.take() {
            if more {
                self.ready.push_front(item)
            } else {
                report.status.imported += 1;
            }
        }
        self.describe(report);
        Ok(())
    }

    /// A source file is a citation boundary, not a topic boundary. Show
    /// short notes from one project together, oldest first. Never mix
    /// conversation permissions, or advance any ticket before publication.
    pub async fn next(
        &mut self,
        node: &Arc<Node>,
        library: &Library,
        feed: &mut Feed,
        tracker: &mut Tracker,
        report: &mut Report,
    ) -> Result<Option<Wake>, String> {
        let Some(mut first) = self.read_one(node, library, feed, tracker, report).await? else {
            return Ok(None);
        };
        if first.ticket.more || first.source.is_some() {
            return Ok(Some(first));
        }
        let original = self.current.take();
        let mut bytes = first.passages[0].text.len();
        for _ in 1..8 {
            if bytes >= 12 * 1024
                || !matches!(self.ready.front(), Some(Document::Topic { project, .. }) if Some(project) == first.project.as_ref())
            {
                break;
            }
            let Some(next) = self.read_one(node, library, feed, tracker, report).await? else { continue };
            let item = self.current.take().expect("read a project note");
            if next.ticket.more {
                self.ready.push_front(item);
                break;
            }
            bytes += next.passages[0].text.len();
            self.grouped.push(next.ticket);
            first.passages.extend(next.passages);
        }
        self.current = original;
        self.describe(report);
        Ok(Some(first))
    }

    async fn read_one(
        &mut self,
        node: &Arc<Node>,
        library: &Library,
        feed: &mut Feed,
        tracker: &mut Tracker,
        report: &mut Report,
    ) -> Result<Option<Wake>, String> {
        let Some(mut doc) = self.ready.pop_front() else { return Ok(None) };
        let account = &library.account().account;
        let (name, revision) = doc.identity();
        let mut version = revision.to_string();
        let mut checkpoint = tracker.get(library, &name).await?;
        if checkpoint.imported.as_ref() == Some(&version) {
            report.status.imported += 1;
            return Ok(None);
        }
        let source = doc.resident().and_then(|id| feed.sources.get(id)).cloned();
        if let Some(id) = doc.resident()
            && source.is_none()
        {
            let observed = feed.arrivals.as_mut().ok_or("the import stopped tracking its sources")?;
            let replaced = matches!(&doc, Document::Plan { .. } if feed.versions.get(id).is_some_and(|p|p.deleted||p.version!=revision));
            if observed.excluded.contains(id) || replaced {
                report.status.skipped += 1;
            } else {
                self.waiting += 1;
                observed.waiting.insert(id.clone());
                self.offline.entry(id.clone()).or_default().push(doc);
            }
            return Ok(None);
        }
        let (project, proof, text) = match &mut doc {
            Document::Topic { project, name, version: queued } => {
                if library.scope(Some(&project.name)) != Some(Some(project.clone())) {
                    report.status.skipped += 1;
                    return Ok(None);
                }
                let document = match library.link.history_current(account, &project.id, name).await {
                    Ok(document) => document,
                    Err(error) => {
                        let current = library.link.history_catalog(account, &project.id).await?;
                        if current.documents.iter().any(|r| r.name == *name && !r.deleted && !r.retired) {
                            return Err(error);
                        }
                        report.status.skipped += 1;
                        return Ok(None);
                    }
                };
                if document.revision.retired || document.revision.deleted {
                    report.status.skipped += 1;
                    return Ok(None);
                }
                // Other project members can keep editing their notes. The
                // checkpoint and the quotation must both name what we read.
                if document.revision.version < revision {
                    return Err("the history catalog changed".into());
                }
                *queued = document.revision.version;
                version = queued.to_string();
                if checkpoint.imported.as_ref() == Some(&version) {
                    report.status.imported += 1;
                    return Ok(None);
                }
                (Some(project.clone()), history_proof(&document, None), document.text)
            }
            Document::Note { name, .. } => {
                let source = source.as_ref().expect("present source");
                let document = library.link.conversation_history_read(account, &source.address, name, None).await?;
                if document.revision.version != revision || document.revision.retired {
                    report.status.skipped += 1;
                    return Ok(None);
                }
                (source.project.clone(), history_proof(&document, Some(source.address.clone())), document.text)
            }
            Document::Plan { resident, .. } => {
                let source = source.as_ref().expect("present source");
                if feed.versions.get(resident).is_none_or(|head| head.version != revision || head.deleted) {
                    report.status.skipped += 1;
                    return Ok(None);
                }
                let (origin, text) = work::plan_text(library, source, revision).await?;
                (source.project.clone(), origin, text)
            }
        };
        if source.as_ref().is_some_and(|s| !s.still_owned(node, library)) {
            // Reclassify under the new source snapshot. A dropped connection
            // cannot establish that this document is ineligible.
            return Err("the source changed during migration".into());
        }
        if source.as_ref().is_some_and(|s| proof.at < s.entered) {
            report.status.skipped += 1;
            return Ok(None);
        }
        library.books.warm(library, project.clone()).await?;
        let book = library.books.held(project.as_ref()).ok_or("the archive was changed")?;
        if book.cleared.is_some_and(|at| proof.at <= at)
            || text.trim().is_empty()
            || evidence::private(&text)
            || evidence::opted_out(&text)
        {
            report.status.skipped += 1;
            return Ok(None);
        }
        let (part, more) = work::document(&mut checkpoint, &version, &text);
        if !more {
            checkpoint.imported = Some(version)
        }
        checkpoint.project = project.as_ref().map(|p| p.id.clone());
        self.current = Some(doc);
        Ok(Some(Wake {
            source,
            project,
            reason: "import",
            importing: true,
            ticket: Ticket { name, checkpoint, more },
            passages: vec![Passage { evidence: proof, text: part }],
        }))
    }
}

fn history_proof(document: &history::Document, address: Option<fastctx_types::Address>) -> Evidence {
    let revision = &document.revision;
    Evidence {
        place: None,
        address,
        turn: None,
        at: revision.author.stamp.at,
        user: matches!(revision.author.stamp.by, Writer::User),
        origin: Origin::History { name: revision.name.clone(), version: revision.version.to_string() },
        quote: String::new(),
    }
}
