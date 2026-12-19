//! One unit of authored source material. A receipt is meaningful only for
//! this version, project stay and assignment. It can be replayed safely.

use super::{Library, Node, evidence, feed::Candidate, progress::Tracker, source::Source};
use fastctx_types::{
    memories::{
        Checkpoint, Evidence, Origin, PERSONAL, Progress, Project,
        source::{Passage, Told},
    },
    plan,
};
use jiff::Timestamp;
use std::sync::Arc;

const DOCUMENT_BYTES: usize = 36 * 1024;

#[derive(Clone)]
pub(super) struct Ticket {
    pub name: String,
    pub checkpoint: Checkpoint,
    pub more: bool,
}

pub(super) struct Wake {
    pub source: Option<Source>,
    pub project: Option<Project>,
    pub reason: &'static str,
    pub ticket: Ticket,
    pub passages: Vec<Passage>,
    pub importing: bool,
}

impl Wake {
    pub fn activity(&self) -> fastctx_types::memories::WorkSource {
        use fastctx_types::memories::{SourceKind, WorkSource};
        let kind = match self.passages.first().map(|p| &p.evidence.origin) {
            Some(Origin::History { .. } | Origin::Note) => SourceKind::Note,
            Some(Origin::Plan { .. }) => SourceKind::Plan,
            _ => SourceKind::Conversation,
        };
        WorkSource { project: self.project.as_ref().map(|p| p.id.clone()), kind }
    }

    pub fn key(&self) -> &str {
        self.project.as_ref().map_or(PERSONAL, |p| p.id.as_str())
    }

    pub fn valid(&self, node: &Node, library: &Library) -> bool {
        library.current(node)
            && library.runner()
            && library.scope(self.project.as_ref().map(|p| &p.name)) == Some(self.project.clone())
            && self.source.as_ref().is_none_or(|s| s.still_owned(node, library))
    }
}

/// Read a long note or plan over several ordinary background turns. A new
/// document revision invalidates any offset in the previous one.
pub(super) fn document(checkpoint: &mut Checkpoint, version: &str, text: &str) -> (String, bool) {
    let from = if checkpoint.document.as_deref() == Some(version) && text.is_char_boundary(checkpoint.document_offset) {
        checkpoint.document_offset
    } else {
        0
    };
    let mut end = text.floor_char_boundary((from + DOCUMENT_BYTES).min(text.len()));
    if end < text.len()
        && let Some(line) = text[from..end].rfind('\n')
        && line > DOCUMENT_BYTES / 2
    {
        end = from + line + 1;
    }
    let more = end < text.len();
    checkpoint.document_offset = if more { end } else { 0 };
    checkpoint.document = more.then(|| version.to_owned());
    (text[from..end].to_owned(), more)
}

pub(super) async fn plan_text(library: &Library, source: &Source, version: u64) -> Result<(Evidence, String), String> {
    let page = library.link.watched_plan(&library.account().account, &source.address).await?;
    if library.link.plan_of_another(&page, &source.address).is_some() || page.version() != Some(version) {
        return Err("the plan changed during reading".into());
    }
    let at = page.changed_at().ok_or("the plan was removed")?;
    let body = page.body.ok_or("the plan was removed")?;
    let evidence = Evidence {
        place: None,
        address: Some(source.address.clone()),
        turn: None,
        at,
        user: matches!(body.author, plan::Author::User),
        origin: Origin::Plan { version },
        quote: String::new(),
    };
    Ok((evidence, body.markdown))
}

pub(super) async fn current(
    node: &Arc<Node>,
    library: &Arc<Library>,
    tracker: &mut Tracker,
    candidate: Candidate,
    staged: Option<Checkpoint>,
) -> Result<Option<Wake>, String> {
    let Candidate { source, plan } = candidate;
    if !source.current(node, library) {
        return Err("the conversation changed while reading".into());
    }
    let name = Progress::conversation(&source.address.resident);
    let mut checkpoint = match staged {
        Some(c) => c,
        None => tracker.get(library, &name).await?,
    };
    let project = source.project.clone();
    let project_id = project.as_ref().map(|p| p.id.clone());
    if checkpoint.entered != Some(source.entered) || checkpoint.project != project_id {
        checkpoint = Checkpoint { entered: Some(source.entered), project: project_id, ..Default::default() };
    }
    let since = source.entered.max(library.settings.since);
    let changed = |since: Timestamp, cp: &Checkpoint| {
        let input =
            source.input.as_ref().is_some_and(|(id, at)| *at >= since && cp.position.input.as_ref() != Some(id));
        let ended = source
            .ended
            .as_ref()
            .is_some_and(|(id, at)| at.as_second() >= since.as_second() && cp.position.ended.as_ref() != Some(id))
            && source.input.as_ref().is_some_and(|(_, at)| *at >= since);
        let written = plan.as_ref().is_some_and(|p| p.at >= since && Some(p.version) != cp.position.plan);
        (input, ended, written)
    };
    if changed(since, &checkpoint) == (false, false, false) {
        return Ok(None);
    }
    library.books.warm(library, project.clone()).await?;
    let book = library.books.held(project.as_ref()).ok_or("the memory collection changed")?;
    let since = book.cleared.map_or(since, |t| since.max(t));
    // A cursor also holds the current speaker's turn. A fresh consent
    // boundary must forget that turn even when the project did not change.
    if checkpoint.since != Some(since) {
        checkpoint = Checkpoint {
            entered: Some(source.entered),
            project: checkpoint.project,
            since: Some(since),
            ..Default::default()
        };
    }
    let (input, ended, written) = changed(since, &checkpoint);
    if !(input || ended || written) {
        return Ok(None);
    }
    let plan_version = plan.as_ref().filter(|p| !p.deleted).map(|p| p.version);
    let target = source.target(library, plan_version);
    let mut passages = Vec::new();
    let mut more = false;
    let mut eligible = true;
    let mut current_input = false;
    if source.input.as_ref().is_some_and(|(_, at)| *at >= since) {
        let answer = source.ask(node, library, &target, checkpoint.cursor.clone(), since).await?;
        let Told::Page { batch } = answer else { return Err("the source returned no memory page".into()) };
        if !batch.more && ((input && !batch.input_found) || (ended && !batch.end_found)) {
            return Err("the timeline has not reached its latest receipt".into());
        }
        if batch.input_found && !batch.more {
            checkpoint.position.input = target.position.input.clone();
        }
        if batch.end_found && !batch.more {
            checkpoint.position.ended = target.position.ended.clone();
        }
        current_input = input && batch.input_found && checkpoint.cursor.input != target.position.input;
        more = batch.more;
        eligible = !batch.cursor.excluded;
        checkpoint.cursor = batch.cursor;
        passages = batch.passages;
    }
    let mut plan_event = false;
    if written && let Some(head) = plan {
        let version = head.version;
        if head.deleted || !eligible {
            checkpoint.position.plan = Some(version);
        } else if !more {
            let (origin, text) = plan_text(library, &source, version).await?;
            let revision = version.to_string();
            // An exclusion anywhere in a plan applies to the entire revision,
            // including slices on either side of the excluded words.
            let allowed = !evidence::private(&text) && !evidence::opted_out(&text);
            plan_event = allowed && checkpoint.document.as_deref() != Some(&revision);
            let (part, pending) = document(&mut checkpoint, &revision, if allowed { &text } else { "" });
            if !part.trim().is_empty() {
                passages.push(Passage { evidence: origin, text: part });
            }
            if !pending {
                checkpoint.position.plan = Some(version);
            }
            more |= pending;
        }
    }
    let reason = if current_input {
        "user"
    } else if plan_event {
        "plan"
    } else if ended {
        "end"
    } else {
        "continuation"
    };
    Ok(Some(Wake {
        source: Some(source),
        project,
        reason,
        ticket: Ticket { name, checkpoint, more },
        passages,
        importing: false,
    }))
}
