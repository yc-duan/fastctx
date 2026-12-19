//! Forks inherit World turn metadata for the context the host actually copied.

use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet};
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
) -> Result<Retained, Failure> {
    if !node.residents.knows(resident) {
        return Err(Failure::new("unknown resident"));
    }
    let source = node.world.conversation(resident);
    let (mut starts, mut ends, mut removed) = (Vec::new(), HashMap::new(), HashSet::new());
    let sequence = crate::session_record::each_through(&source, None, &mut |event| {
        match event.happened {
            Happened::TurnStarted { turn } => starts.push((turn, event.at)),
            Happened::TurnEnded { turn, .. } => {
                ends.insert(turn, event.at);
            }
            Happened::Changed { change: SessionChange::HistoryCut { removed_turns }, .. } => {
                removed.extend(removed_turns)
            }
            _ => {}
        }
        Ok(())
    })
    .map_err(failure)?;
    starts.retain(|(turn, _)| !removed.contains(turn));
    let directory = exchange::sessions(node.world.path()).join(session);
    let path = exchange::transcript(&directory)
        .map_err(failure)?
        .ok_or_else(|| Failure::new("Claude did not identify the source history file"))?;
    let read = transcript::read_context(&path, &super::rewind::cuts(&directory).map_err(failure)?).map_err(failure)?;
    if !read.problems.is_empty() {
        return Err(Failure::new(read.problems.join("; ")));
    }
    let turns = super::history::placement::Turns::kept(
        starts.iter().map(|(turn, at)| (*at, ends.get(turn).copied(), turn.clone())).collect(),
        &|_, _| false,
    );
    let mut spots = super::history::placement::Spots::default();
    for &at in &read.context_times {
        spots.push(super::history::placement::Spot { at, hidden: false, heard: true });
    }
    let retained: HashSet<_> =
        super::history::placement::decide(&spots, &turns).filter_map(|(_, index)| Some(turns.name(index?))).collect();
    let mut beyond = false;
    let mut allowed = HashSet::new();
    for (turn, _) in starts {
        if !beyond && retained.contains(turn.as_str()) {
            allowed.insert(turn.clone());
        }
        beyond |= Some(turn.as_str()) == through;
    }
    if through.is_some() && !beyond {
        return Err(Failure::new("the World has not retained the selected turn's metadata"));
    }
    Ok(Retained { source, sequence, allowed })
}

/// Only the turn set and a fixed upper sequence are needed while the
/// native fork is starting. No model request bodies are held across it.
pub(super) struct Retained {
    source: ConversationDir,
    sequence: u64,
    allowed: HashSet<String>,
}

pub(super) fn seed(
    node: &Arc<Node>,
    resident: &ResidentId,
    recorded: Retained,
    copied: &transcript::Transcript,
) -> Result<(), Failure> {
    let mut seeding = Seeding::new(node, resident)?;
    let prompts: HashSet<_> = copied.user_prompts().collect();
    let deliveries: HashSet<_> = prompts
        .iter()
        .filter_map(|text| Some(fastctx_types::session::attachments::Envelope::read(text)?.0.delivery))
        .collect();
    let notices: Vec<_> = prompts.iter().copied().filter(|text| fastctx_hosts::claude::is_framed(text)).collect();
    let answers: HashSet<_> = copied
        .context_messages
        .iter()
        .filter(|m| m["role"] == "assistant")
        .filter_map(|m| m["text"].as_str())
        .collect();
    seeding.inherit(&recorded.source, recorded.sequence, |event| {
        if turn(&event.happened).is_none_or(|turn| !recorded.allowed.contains(turn)) {
            return false;
        }
        match &mut event.happened {
            Happened::Heard { text, delivery, .. } => {
                delivery.as_ref().is_some_and(|id| deliveries.contains(id))
                    || prompts.contains(text.as_str())
                    || notices.iter().any(|stored| stored.contains(&fastctx_hosts::claude::framed(text)))
            }
            Happened::TurnEnded { end, .. } => {
                if end.last_message.as_ref().is_some_and(|answer| !answers.contains(answer.as_str())) {
                    end.last_message = None;
                }
                true
            }
            _ => true,
        }
    })?;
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

    /// End each source read before appending to the same database.
    pub(crate) fn inherit(
        &mut self,
        source: &ConversationDir,
        sequence: u64,
        mut keep: impl FnMut(&mut SessionEvent) -> bool,
    ) -> Result<(), Failure> {
        let mut after = 0;
        while after < sequence {
            let page = crate::session_record::page(source, after, Some(sequence), 32).map_err(failure)?;
            if page.events.is_empty() {
                break;
            }
            after = page.next;
            for (_, mut event) in page.events {
                if keep(&mut event) {
                    self.take(&event)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn take(&mut self, event: &SessionEvent) -> Result<(), Failure> {
        let key = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(event).map_err(|error| Failure::new(error.to_string()))?)
        );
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
                now.last_end = None;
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
