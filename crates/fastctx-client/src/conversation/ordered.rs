//! A fresh, chronological watch for one-pass readers. A Held request
//! with no cached segments and latest_first off returns each segment in
//! layout order. Older nodes can still answer with History.

use super::{Conversation, Error, ResidentId, Said, SessionEvent, Source, Watched, Watching, World, Written};
use fastctx_types::session::held::{Segment, SegmentId};

#[derive(Default)]
pub(super) struct Order {
    expected: Option<(String, Vec<SegmentId>)>,
    next: usize,
}

impl Order {
    pub(super) fn check(
        &mut self,
        version: &str,
        layout: &[SegmentId],
        segments: &[Segment],
        complete: bool,
    ) -> Result<(), Error> {
        if let Some((initial, ids)) = &self.expected {
            if initial != version || ids != layout {
                return Err(Error::Unexpected("the history changed between segments".into()));
            }
        } else if !complete {
            self.expected = Some((version.to_owned(), layout.to_vec()));
        }
        for segment in segments {
            if layout.get(self.next) != Some(&segment.id) {
                return Err(Error::Unexpected("a history segment arrived out of order".into()));
            }
            self.next += 1;
        }
        if complete && self.next != layout.len() {
            return Err(Error::Unexpected("the history ended before its last segment".into()));
        }
        Ok(())
    }
}

/// Fold a single complete history one page at a time. The consumer may
/// fail or hand off disk work before accepting the next page.
pub(super) async fn fold<T, F>(
    watching: &mut Watching,
    mut value: T,
    page: impl Fn(T, Vec<SessionEvent>) -> F,
) -> Result<T, Error>
where
    F: std::future::Future<Output = Result<T, Error>>,
{
    let mut order = Order::default();
    loop {
        match watching.next().await? {
            Some(Watched::Segments { version, layout, segments, complete }) => {
                order.check(&version, &layout, &segments, complete)?;
                for segment in segments {
                    value = page(value, segment.events).await?;
                }
                if complete {
                    return Ok(value);
                }
            }
            Some(Watched::Unchanged { .. }) if order.expected.is_none() => return Ok(value),
            Some(Watched::History { events }) if order.expected.is_none() => return page(value, events).await,
            Some(Watched::Now { .. }) => {}
            None => return Err(Error::Unexpected("the watch ended before the history arrived".into())),
            _ => return Err(Error::Unexpected("expected the next part of the conversation".into())),
        }
    }
}

impl Conversation {
    /// Pass the initial history to a terminal in order, without keeping
    /// the events in memory. If opening words are given, the second return
    /// value says whether the session took them for a turn.
    pub async fn stream(
        world: &World,
        resident: ResidentId,
        machine: Option<Written>,
        opening: Option<&Said>,
        mut show: impl FnMut(&[SessionEvent]),
    ) -> Result<(Self, bool), Error> {
        let source = Source { world: world.clone(), resident, machine, shown: false, ordered: true };
        let mut conversation = Self::reading_after(source.whole(), source);
        let taken = opening.is_some_and(|said| conversation.said(said, ""));
        let mut order = Order::default();
        loop {
            let (pages, complete) = match conversation.piece().await {
                Some(Ok(Some(Watched::Segments { version, layout, segments, complete }))) => {
                    order.check(&version, &layout, &segments, complete)?;
                    (segments, complete)
                }
                Some(Ok(Some(Watched::History { events }))) if order.expected.is_none() => {
                    show(&events);
                    conversation.remember(&events);
                    conversation.ended_among(&events);
                    break;
                }
                Some(Ok(Some(Watched::Unchanged { .. }))) if order.expected.is_none() => break,
                Some(Ok(Some(Watched::Now { .. }))) => continue,
                Some(Err(error)) => return Err(error),
                _ => return Err(Error::Unexpected("the watch ended before the history arrived".into())),
            };
            for segment in pages {
                show(&segment.events);
                conversation.remember(&segment.events);
                conversation.ended_among(&segment.events);
            }
            if complete {
                break;
            }
        }
        conversation.current_due = true;
        conversation.again.came();
        Ok((conversation, taken))
    }
}
