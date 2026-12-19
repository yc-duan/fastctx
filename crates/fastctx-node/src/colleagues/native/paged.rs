//! Keep only the facts needed to build a native-agent tree. Both a
//! materialized timeline and a fresh projection supply them incrementally.

use super::Fold;
use crate::Node;
use crate::timeline::viewed::{self, Next, Reader};
use crate::watch::Events;
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::session::{Happened, SessionChange, SessionEvent};
use jiff::Timestamp;
use std::sync::Arc;

/// What of one event a tree is folded from.
pub(super) enum Fact {
    /// A call began in the loop being read.
    Call(String, Timestamp),
    /// Its agents were said to start, act, end or stand somehow.
    Agents(Box<SessionEvent>),
}

/// What of `event` a tree is folded from, if anything.
fn fact(mut event: SessionEvent, child: bool) -> Option<Fact> {
    match &mut event.happened {
        Happened::Began { item, .. } | Happened::Finished { item, .. } | Happened::Updated { item, .. } => {
            return item.started_at.map(|started| Fact::Call(std::mem::take(&mut item.id), started));
        }
        Happened::TurnStarted { .. } if child => {}
        Happened::TurnEnded { end, .. } if child => {
            end.reason = None;
            end.error = None;
            end.facts = None;
            end.last_message = None;
        }
        // The parent can contain the full text of every assignment and
        // result. Tree rows use the task, label, times and outcome.
        Happened::Changed { change, .. } => match change {
            SessionChange::AgentStarted { agent } => agent.prompt = None,
            SessionChange::AgentEnded { end, .. } => {
                end.reason = None;
                end.answer = None;
            }
            SessionChange::Agents { agents } => {
                for agent in agents {
                    agent.detail.clear();
                }
            }
            SessionChange::AgentEvent { .. } => {}
            _ => return None,
        },
        _ => return None,
    }
    Some(Fact::Agents(Box::new(event)))
}

impl crate::agent_activity::Projection for Vec<Fact> {
    fn reset(&mut self) {
        self.clear();
    }

    fn receive(&mut self, _: u32, event: SessionEvent) -> Result<(), String> {
        self.extend(fact(event, true));
        Ok(())
    }
}

impl Fold {
    pub(super) fn facts(&mut self, facts: Vec<Fact>, parent: Option<&str>) {
        for fact in facts {
            match fact {
                Fact::Call(id, started) => self.call((parent.map(str::to_owned), id), started),
                Fact::Agents(event) => self.event(&event.happened, event.at, parent, false),
            }
        }
    }
}

/// The parent's history read for its tree.
pub(super) struct Parent {
    pub(super) facts: Vec<Fact>,
    /// How many events were read.
    pub(super) read: usize,
    pub(super) events: Events,
    pub(super) unread: bool,
    pub(super) unsettled: bool,
    pub(super) unavailable: Vec<String>,
}

/// The history of `resident`, the parent, read for its tree: off its
/// timeline where it is read here, otherwise from its working store. The
/// watch begins before either is read, so nothing falls between.
pub(super) async fn parent(node: &Arc<Node>, resident: &ResidentId) -> Result<Parent, Failure> {
    if let Some(parent) = paged(node, resident).await? {
        return Ok(parent);
    }
    let watch = node.watchers.watch_quietly(resident);
    let mut history = crate::timeline::source::read(node, resident).await?;
    let (events, _) = crate::talk::requested(node, resident, watch)?;
    let read = history.ids.len();
    let unread = history.unread;
    let unsettled = history.unsettled;
    let unavailable = std::mem::take(&mut history.unavailable);
    let facts = fastctx_platform::task::blocking(move || {
        let mut facts = Vec::new();
        history.each(|event| facts.extend(fact(event, false)))?;
        Ok::<_, Failure>(facts)
    })
    .await?;
    Ok(Parent { facts, read, events, unread, unsettled, unavailable })
}

/// How many times a reading begins again as the timeline is written under
/// it, before it holds the timeline still.
const TRIES: u32 = 3;

/// The history of `resident` off its timeline, a page at a time: none where
/// the timeline is not read here.
async fn paged(node: &Arc<Node>, resident: &ResidentId) -> Result<Option<Parent>, Failure> {
    if !node.residents.about(resident).is_some_and(|(about, _)| about.world_managed()) {
        return Ok(None);
    }
    let (events, _waiting) = crate::talk::requested(node, resident, node.watchers.watch(resident))?;
    let Some((held, unread)) = viewed::brought(node, resident).await? else { return Ok(None) };
    let (mut reader, mut facts, mut read) = (Reader::forward(held), Vec::new(), 0usize);
    let (mut tries, mut _steady) = (0, None);
    loop {
        let (back, next, taken, counted) = page(reader).await?;
        reader = back;
        match next {
            Next::Page(_) => {
                facts.extend(taken);
                read += counted;
            }
            Next::End => {
                return Ok(Some(Parent { facts, read, events, unread, unsettled: false, unavailable: Vec::new() }));
            }
            Next::Changed => {
                tries += 1;
                if tries >= TRIES {
                    return Err(viewed::kept_changing(resident));
                }
                if tries + 1 == TRIES {
                    _steady = Some(viewed::steady(resident).await);
                }
                facts.clear();
                read = 0;
                reader.restart();
            }
            Next::Missing => return Ok(None),
        }
    }
}

/// The next page of `reader`, taken down to its facts as it is read, on a
/// thread that may block.
async fn page(mut reader: Reader) -> Result<(Reader, Next<SessionEvent>, Vec<Fact>, usize), Failure> {
    fastctx_platform::task::spawn_blocking(move || {
        let (mut taken, mut counted) = (Vec::new(), 0usize);
        let next = reader.next_as(&mut |event| {
            counted += 1;
            taken.extend(fact(event, false));
            None
        })?;
        Ok((reader, next, taken, counted))
    })
    .await
    .map_err(|error| Failure::new(error.to_string()))?
}
