//! One assignment, with a catalogue the organizer can read in any order.
//! The organizer declares completion; the catalogue records no reading state.
mod original;

use super::{Library, feed::Feed, report::Report, work::Wake};
use fastctx_net::memories;
use fastctx_types::{
    ResidentId,
    account_records::{Request, Response},
    history,
    memories::{Evidence, Origin, Project},
    project::Writer,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
struct Original {
    project: Option<Project>,
    resident: Option<ResidentId>,
    name: String,
    description: String,
    version: u64,
    excluded: bool,
}

#[derive(Default)]
pub(super) struct Import {
    originals: BTreeMap<String, Original>,
}

impl Import {
    pub async fn open(library: &Library, report: &mut Report) -> Result<Self, String> {
        let mut catalog = Self::default();
        let Some(started) = library.settings.import else {
            return Ok(catalog);
        };
        if report.status.import == Some(started) && report.status.import_complete {
            return Ok(catalog);
        }
        let account = &library.account().account;
        let projects = memories::projects(&library.link.view(), account).collect::<Vec<_>>();
        for project in projects {
            let notes = library.link.shared_history_catalog(account, &project.id).await?;
            for doc in notes.documents.iter().filter(|r| !r.retired && !r.deleted) {
                let key = format!("topic/{}/{}", project.id, doc.name);
                catalog.originals.insert(
                    key,
                    Original {
                        project: Some(project.clone()),
                        name: doc.name.clone(),
                        description: doc.description.clone(),
                        version: doc.version,
                        excluded: !available(doc),
                        ..Default::default()
                    },
                );
            }
        }
        let mut after = String::new();
        loop {
            let request = Request::MemoryIntake { notes_after: Some(after.clone()) };
            let Response::Listed { entries } = library.link.account_records(account, request).await? else {
                return Err("the classic note inventory is unavailable".into());
            };
            if entries.is_empty() {
                break;
            }
            for meta in entries {
                if meta.key <= after || meta.kind != history::RECORD_KIND || meta.deleted {
                    return Err("the classic note inventory changed".into());
                }
                let (id, name) = meta.key.split_once('/').ok_or("invalid conversation note key")?;
                let resident = id.parse().map_err(|_| "invalid conversation note owner")?;
                catalog.originals.insert(
                    format!("note/{}", meta.key),
                    Original {
                        resident: Some(resident),
                        name: name.into(),
                        version: meta.version,
                        excluded: super::evidence::private(name),
                        ..Default::default()
                    },
                );
                after = meta.key;
            }
        }
        report.status.import = Some(started);
        report.status.import_complete = false;
        Ok(catalog)
    }

    pub fn start(&self) -> Wake {
        Wake {
            source: None,
            project: None,
            reason: "migration",
            ticket: None,
            importing: true,
            owner: None,
            plan_changed: false,
        }
    }

    pub fn directory(&self, feed: &Feed, start: usize, budget: usize) -> Value {
        let mut rows = Vec::new();
        let mut bytes = 0usize;
        let mut next = None;
        for (i, (key, doc)) in self.originals.iter().enumerate().skip(start) {
            if doc.excluded {
                continue;
            }
            let source = doc.resident.as_ref().and_then(|id| feed.sources.get(id));
            if doc.resident.is_some() && source.is_none() {
                continue;
            }
            let project = doc.project.as_ref().or_else(|| source.and_then(|s| s.project.as_ref()));
            let description = &doc.description[..doc.description.floor_char_boundary(600)];
            let row = json!({"key":key,"name":doc.name,"description":description,"version":doc.version.to_string(),
                "project":project});
            bytes += row.to_string().len() + 1;
            if !rows.is_empty() && bytes > budget {
                next = Some(i);
                break;
            }
            rows.push(row);
        }
        json!({"rows":rows,"next_start":next})
    }
}

pub(super) fn available(revision: &history::HistoryRevision) -> bool {
    !revision.deleted
        && !revision.retired
        && !super::evidence::private(&revision.name)
        && !super::evidence::private(&revision.description)
        && !super::evidence::opted_out(&revision.description)
}

pub(super) fn history_proof(document: &history::Document, address: Option<fastctx_types::Address>) -> Evidence {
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
