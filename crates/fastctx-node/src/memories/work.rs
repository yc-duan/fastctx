//! Only changes wake an organizer. Delivery cursors prevent replay on
//! reconnect and never describe what the organizer chose to read.
use super::{Library, Node, feed::Candidate, progress::Tracker, source::Source};
use fastctx_types::memories::{Checkpoint, PERSONAL, Progress, Project};

pub(super) struct Ticket {
    pub name: String,
    pub checkpoint: Checkpoint,
}

pub(super) struct Wake {
    pub source: Option<Source>,
    pub project: Option<Project>,
    pub reason: &'static str,
    pub ticket: Option<Ticket>,
    pub importing: bool,
    pub owner: Option<super::mail::Incoming>,
    pub suggestions: Vec<fastctx_types::memories::dialogue::Suggestion>,
    pub plan_changed: bool,
}

impl Wake {
    pub fn activity(&self) -> fastctx_types::memories::WorkSource {
        use fastctx_types::memories::{SourceKind, WorkSource};
        let kind =
            if self.importing || !self.suggestions.is_empty() { SourceKind::Note } else { SourceKind::Conversation };
        WorkSource { project: self.project.as_ref().map(|p| p.id.clone()), kind, direct: self.owner.is_some() }
    }

    pub fn key(&self) -> &str {
        self.project.as_ref().map_or(PERSONAL, |p| p.id.as_str())
    }

    pub fn valid(&self, node: &Node, library: &Library) -> bool {
        library.current(node)
            && library.runner()
            && library.assigned(self.key())
            && library.scope(self.project.as_ref().map(|p| &p.name)) == Some(self.project.clone())
            && self.source.as_ref().is_none_or(|s| s.still_owned(node, library))
    }
}

pub(super) async fn current(
    node: &Node,
    library: &Library,
    tracker: &mut Tracker,
    candidate: Candidate,
    staged: Option<Checkpoint>,
) -> Result<Option<Wake>, String> {
    let Candidate { source, plan_changed } = candidate;
    if !source.current(node, library) {
        return Err("the conversation changed".into());
    }
    let name = Progress::conversation(&source.address.resident);
    let mut checkpoint = match staged {
        Some(c) => c,
        None => tracker.get(library, &name).await?,
    };
    let project = source.project.clone();
    let project_id = project.as_ref().map(|p| p.id.clone());
    let since = source.entered.max(library.settings.since);
    if checkpoint.entered != Some(source.entered) || checkpoint.project != project_id || checkpoint.since != Some(since)
    {
        checkpoint =
            Checkpoint { entered: Some(source.entered), project: project_id, since: Some(since), ..Default::default() };
    }
    let Some((id, at)) = source.input.as_ref().filter(|(_, at)| *at >= since) else { return Ok(None) };
    let new_input = checkpoint.position.input.as_ref() != Some(id);
    let ended = source.ended.as_ref().is_some_and(|(turn, end)| {
        end.as_second() >= at.as_second() && checkpoint.position.ended.as_ref() != Some(turn)
    });
    if !new_input && !ended && !plan_changed {
        return Ok(None);
    }
    checkpoint.position.input = Some(id.clone());
    checkpoint.position.ended = source.ended.as_ref().map(|(id, _)| id.clone());
    checkpoint.position.plan = None;
    checkpoint.cursor = Default::default();
    checkpoint.document = None;
    checkpoint.document_offset = 0;
    let reason = if new_input {
        "message"
    } else if ended {
        "reply"
    } else {
        "plan_changed"
    };
    Ok(Some(Wake {
        source: Some(source),
        project,
        reason,
        ticket: Some(Ticket { name, checkpoint }),
        importing: false,
        owner: None,
        suggestions: Vec::new(),
        plan_changed,
    }))
}
