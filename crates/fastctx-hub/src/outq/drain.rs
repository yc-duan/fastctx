//! A single writer advances each cursor. Producers only swap or enqueue
//! snapshots. Diffing a view or splitting a status frame never holds the
//! lock needed to enqueue an interactive reply.

use std::sync::Arc;
use std::time::Instant;

use fastctx_net::directory::View;
use fastctx_net::wire::{Down, Refusal};

use super::{BURST, NOTICES, Next, Notice, Outq, Pending, Queued, State, afoot, versions};

enum Work {
    Ready(Next),
    ReadyQueued(Next, Instant),
    Afoot(afoot::Pending),
    Versions(versions::Pending),
    View,
}

impl State {
    fn work(&mut self) -> Option<Work> {
        if self.shut {
            return None;
        }
        if let Some(welcome) = self.welcome.take() {
            return Some(Work::frame(welcome));
        }
        if let Some(why) = &self.overflowed {
            return Some(Work::Ready(Next::Overflowed(why.clone())));
        }
        if self.afoot_started && self.initial_afoots == 0 && !self.afoot_ready {
            self.afoot_ready = true;
            return Some(Work::frame(Down::Pong { n: 0, at: None, took: None, afoot_ready: true }));
        }
        let others = !self.letters.is_empty() || !self.notices.is_empty() || self.spilled.is_some();
        if (self.in_a_row < BURST || !others)
            && let Some(Queued { next, bytes, queued, .. }) = self.first_lane()
        {
            self.release(bytes);
            self.in_a_row += 1;
            return Some(Work::ReadyQueued(next, queued));
        }
        self.in_a_row = 0;
        self.letters_next = !self.letters_next;
        if self.letters_next
            && let Some(letter) = self.letters.pop_front()
        {
            return Some(Work::frame(letter));
        }
        if let Some(spilled) = self.spilled.take() {
            return Some(Work::Afoot(spilled));
        }
        if let Some((_, pending)) = self.notices.pop_front() {
            return Some(match pending {
                Pending::Frame(frame) => Work::frame(frame),
                Pending::View => {
                    self.view_queued = false;
                    Work::View
                }
                Pending::Versions(pending) => Work::Versions(pending),
                Pending::Afoot(pending) => Work::Afoot(pending),
            });
        }
        self.letters.pop_front().map(Work::frame)
    }
}

impl Work {
    fn frame(frame: Down) -> Self {
        Self::Ready(Next::Frames(vec![frame]))
    }
}

impl Outq {
    pub(super) fn take(&self) -> Option<Next> {
        loop {
            let work = self.0.state.lock().work()?;
            let frame = match work {
                Work::Ready(next) => return Some(next),
                Work::ReadyQueued(next, queued) => {
                    fastctx_platform::readings::timing("hub.control.priority_queue").record(queued.elapsed());
                    return Some(next);
                }
                Work::View => match self.view_frame() {
                    Some(frame) => frame,
                    None => continue,
                },
                Work::Afoot(mut pending) => {
                    let (frame, done) = match pending.take() {
                        Ok(taken) => taken,
                        Err(why) => return Some(Next::Overflowed(why)),
                    };
                    let mut state = self.0.state.lock();
                    if state.shut {
                        return None;
                    }
                    if done {
                        state.initial_afoots -= usize::from(pending.initial);
                        state.afoot_bytes -= afoot::HEADER;
                    } else {
                        state.spilled = Some(pending);
                    }
                    frame
                }
                Work::Versions(mut pending) => match pending.take() {
                    Ok((frame, done)) => {
                        if !done {
                            let mut state = self.0.state.lock();
                            if state.shut {
                                return None;
                            }
                            // A newer snapshot supersedes the remaining parts.
                            if !state.notices.iter().any(|(key, _)| *key == Notice::Versions) {
                                if state.notices.len() >= NOTICES {
                                    return Some(Next::Overflowed("too many pending notices".into()));
                                }
                                state.notices.push_back((Notice::Versions, Pending::Versions(pending)));
                            }
                        }
                        frame
                    }
                    Err(reason) => Down::Refused { reason: Refusal::Broken { reason } },
                },
            };
            return Some(Next::Frames(vec![frame]));
        }
    }

    fn view_frame(&self) -> Option<Down> {
        loop {
            let (given, target, read) = {
                let state = self.0.state.lock();
                let (next, read) = state.view_target.as_ref()?;
                let (given, given_at) = state.view_given.as_ref()?;
                if read <= given_at {
                    return None;
                }
                (given.clone(), next.clone(), *read)
            };
            let mut next = crate::views::Projection::clone(&target);
            next.view.presence = given.view.presence;
            next.view.revision = given.view.revision + 1;
            let start = Instant::now();
            let frame =
                if next.needs_baseline(&given) { Some(Down::DirectoryChanged) } else { delta(&given.view, &next.view) };
            fastctx_platform::readings::timing("hub.control.view_delta").record(start.elapsed());
            let mut state = self.0.state.lock();
            // A whole answer can race the writer. Rebase on it unless that
            // answer has already covered the target and cleared it.
            if !state.view_given.as_ref().is_some_and(|(base, _)| Arc::ptr_eq(base, &given)) {
                continue;
            }
            if state.view_target.as_ref().is_none_or(|(_, at)| *at != read) {
                // The newer target has its own queued notice.
                return None;
            }
            if matches!(frame, Some(Down::DirectoryChanged)) {
                state.view_given = None;
            } else {
                state.view_target = None;
                if frame.is_some() {
                    state.view_revision = next.view.revision;
                    state.view_given = Some((Arc::new(next), read));
                } else {
                    state.view_given = Some((given.clone(), read));
                }
            }
            drop(state);
            return frame;
        }
    }
}

fn delta(given: &View, next: &View) -> Option<Down> {
    let Ok(delta) = fastctx_net::view_delta::between(given, next, given.revision, next.revision) else {
        return Some(Down::DirectoryChanged);
    };
    let frame = Down::View { delta: Box::new(delta?) };
    if serde_json::to_vec(&frame).is_ok_and(|bytes| bytes.len() <= crate::VIEW_CHANGE_AT_MOST) {
        Some(frame)
    } else {
        Some(Down::DirectoryChanged)
    }
}
