//! Forks inherit World turn metadata for the context the host actually copied.

use std::collections::HashSet;
use std::sync::Arc;

use fastctx_hosts::claude::{exchange, transcript};
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::layout::ConversationDir;
use fastctx_types::session::{Happened, SessionChange, SessionEvent};

use crate::Node;

pub(super) fn retained(
    node: &Node,
    resident: &ResidentId,
    session: &str,
    through: Option<&str>,
) -> Result<Vec<SessionEvent>, Failure> {
    if !node.residents.knows(resident) {
        return Err(Failure::new("unknown resident"));
    }
    let mut recorded = crate::delivery::history(&node.world.conversation(resident)).map_err(failure)?;
    let removed: HashSet<_> = recorded
        .iter()
        .flat_map(|event| match &event.happened {
            Happened::Changed { change: SessionChange::HistoryCut { removed_turns }, .. } => removed_turns.clone(),
            _ => Vec::new(),
        })
        .collect();
    recorded.retain(|event| turn(&event.happened).is_none_or(|turn| !removed.contains(turn)));
    let directory = exchange::sessions(node.world.path()).join(session);
    let path = exchange::transcript(&directory)
        .map_err(failure)?
        .ok_or_else(|| Failure::new("Claude did not identify the source history file"))?;
    let read = transcript::read_context(&path, &super::rewind::cuts(&directory).map_err(failure)?).map_err(failure)?;
    if !read.problems.is_empty() {
        return Err(Failure::new(read.problems.join("; ")));
    }
    let context: Vec<_> = read
        .context_times
        .iter()
        .map(|&at| SessionEvent {
            at,
            happened: Happened::Heard {
                delivery: None,
                turn: None,
                from: None,
                text: String::new(),
                message: None,
                notice: None,
            },
        })
        .collect();
    let retained: HashSet<_> = super::history::place(context, &recorded)
        .iter()
        .filter_map(|event| turn(&event.happened).map(str::to_owned))
        .collect();
    let mut beyond = false;
    let mut allowed = HashSet::new();
    for event in &recorded {
        if let Happened::TurnStarted { turn } = &event.happened {
            if !beyond && retained.contains(turn) {
                allowed.insert(turn.clone());
            }
            if Some(turn.as_str()) == through {
                beyond = true;
            }
        }
    }
    if through.is_some() && !beyond {
        return Err(Failure::new("the World has not retained the selected turn's metadata"));
    }
    Ok(recorded
        .into_iter()
        .filter(|event| {
            turn(&event.happened).is_some_and(|turn| allowed.contains(turn))
                && match &event.happened {
                    Happened::Heard { text, .. } => read.context_messages.iter().any(|message| {
                        message["role"] == "user"
                            && message["text"].as_str().is_some_and(|stored| {
                                stored == text
                                    || fastctx_hosts::claude::as_said(stored) == text
                                    || stored.contains(&fastctx_hosts::claude::framed(text))
                            })
                    }),
                    _ => true,
                }
        })
        .map(|mut event| {
            if let Happened::TurnEnded { end, .. } = &mut event.happened
                && let Some(answer) = &end.last_message
                && !read
                    .context_messages
                    .iter()
                    .any(|message| message["role"] == "assistant" && message["text"].as_str() == Some(answer.as_str()))
            {
                end.last_message = None;
            }
            event
        })
        .collect())
}

/// Seeds a fork's own record with what its source recorded.
pub(crate) fn seed(node: &Arc<Node>, resident: &ResidentId, recorded: &[SessionEvent]) -> Result<(), Failure> {
    let mut seeding = Seeding::new(node, resident)?;
    for event in recorded {
        seeding.take(event)?;
    }
    seeding.finish()
}

/// A fork's own record seeded an event at a time, in its source's order, so
/// that a record kept whole by the World alone (an Antigravity fork's) need
/// not be held whole: of what it took, only what the fork's listing shows,
/// the latest words said and the user's first.
pub(crate) struct Seeding<'a> {
    node: &'a Arc<Node>,
    resident: &'a ResidentId,
    directory: ConversationDir,
    last: Option<String>,
    first: Option<String>,
}

impl<'a> Seeding<'a> {
    pub(crate) fn new(node: &'a Arc<Node>, resident: &'a ResidentId) -> Result<Self, Failure> {
        if !node.residents.knows(resident) {
            return Err(Failure::new("unknown fork resident"));
        }
        Ok(Self { node, resident, directory: node.world.conversation(resident), last: None, first: None })
    }

    pub(crate) fn take(&mut self, event: &SessionEvent) -> Result<(), Failure> {
        let key = serde_json::to_string(event).map_err(|error| Failure::new(error.to_string()))?;
        crate::delivery::event(&self.directory, &format!("inherited:{key}"), event).map_err(failure)?;
        match &event.happened {
            Happened::TurnEnded { end, .. } if end.last_message.is_some() => self.last.clone_from(&end.last_message),
            Happened::Heard { from: Some(fastctx_types::session::Speaker::User { .. }), text, .. }
                if self.first.is_none() =>
            {
                self.first = Some(text.clone());
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<(), Failure> {
        let (last, first) = (self.last, self.first);
        self.node
            .residents
            .change_now(&self.node.world, self.resident, |now| {
                now.last_said =
                    last.as_deref().map(|text| crate::turns::opening(text, fastctx_types::residents::LAST_SAID_CHARS));
                now.first_words = first
                    .as_deref()
                    .map(|text| crate::turns::opening(text, fastctx_types::residents::FIRST_WORDS_CHARS));
            })
            .map_err(failure)
    }
}

fn turn(happened: &Happened) -> Option<&str> {
    match happened {
        Happened::TurnStarted { turn } | Happened::TurnEnded { turn, .. } => Some(turn),
        Happened::Heard { turn: Some(turn), .. } => Some(turn),
        Happened::Changed {
            turn: Some(turn),
            change: SessionChange::ModelRequest { .. } | SessionChange::ModelResponse { .. },
        } => Some(turn),
        _ => None,
    }
}

fn failure(error: std::io::Error) -> Failure {
    Failure::new(error.to_string())
}
