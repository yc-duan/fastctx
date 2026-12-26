//! This member's view as the hub gives it: whole when asked
//! (`Inner::refresh`), and between asks, what changed in it
//! (`crate::view_delta`), put in the view held when that is the one the
//! change starts from. Either way it is taken in one place (`adopt`). The
//! view kept on disk is written at once after a quiet while, and the changes
//! that follow within `KEEPING` in one write at its end: a member of a
//! network of thousands is told of changes often, and what it reads after
//! starting again the hub corrects as soon as it answers.
//!
//! A change of how the account's machines stand in syncing alone (`synced`,
//! sampled by the hub each minute) moves numbers, not the directory: what
//! reads the view hears it as such (`Node::numbers_changed`), and nothing is
//! listed again for it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::{Inner, state};
use crate::directory::View;
use crate::view_delta::ViewDelta;

/// How long after one write of the view the next waits, gathering the
/// changes meanwhile.
const KEEPING: Duration = Duration::from_secs(5);

/// A base revision belongs to just one connection. A cached view remains
/// readable offline but must never become the base of a new hub's delta.
#[derive(Default)]
pub(super) struct Publication {
    pub(super) generation: u64,
    has_base: bool,
}

impl super::Link {
    /// Wait for the repair already in flight, without starting another
    /// directory read. The caller must still authorize the original action.
    pub async fn await_publication(&self) {
        if self.view_current() {
            return;
        }
        let Some(connection) = self.inner.connection() else { return };
        let mut state = self.subscribe();
        let repaired = async {
            loop {
                let new_view = self.inner.view_updates.notified();
                tokio::pin!(new_view);
                new_view.as_mut().enable();
                if self.view_current()
                    || !matches!(&*state.borrow_and_update(), super::Status::Online { .. })
                    || self.inner.connection().is_none_or(|c| c.generation != connection.generation)
                {
                    return;
                }
                tokio::select! {
                    () = new_view => {},
                    changed = state.changed() => if changed.is_err(){return}
                }
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(3), repaired).await;
    }
}

pub(super) enum Notice {
    Same,
    Numbers,
    Directory,
}

impl Inner {
    pub(super) fn announce_view(&self, notice: Notice) {
        match notice {
            Notice::Same => {}
            Notice::Numbers => self.node.numbers_changed(),
            Notice::Directory => self.node.directory_changed(),
        }
    }

    pub(super) fn begin_view(&self, generation: u64) {
        let mut publication = self.publishing_view.lock();
        if generation > publication.generation {
            *publication = Publication { generation, has_base: false };
            self.presences.lock().clear();
        }
    }

    pub(super) fn request_view(&self, generation: u64) {
        let mut publication = self.publishing_view.lock();
        if publication.generation == generation {
            // Older hubs restart their numbering after a change too large
            // for a delta. Only a complete view can establish the new base.
            publication.has_base = false;
            self.view_synced.store(0, Ordering::Release);
            self.view_requested.notify_one();
        }
    }

    /// Run once per connection, coalescing missed changes even while a
    /// previous read is outstanding. A failed repair is retried on this line.
    pub(super) async fn follow_directory(&self, generation: u64) {
        loop {
            self.view_requested.notified().await;
            loop {
                if self.connection.lock().as_ref().is_none_or(|current| current.generation != generation) {
                    return;
                }
                match self.refresh().await {
                    Ok(()) => break,
                    Err(error) => {
                        self.node.log(format!("asking the hub for the view: {error}; trying again"));
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                }
            }
        }
    }

    /// The hub told what changed in this member's view: put in the view
    /// held when that is the one it starts from; else the whole view is
    /// asked for again.
    pub(super) fn heard_view(&self, generation: u64, delta: ViewDelta) {
        // The view the change starts from is read and replaced under one hold,
        // so a whole view taken meanwhile is never overwritten by a change made
        // to the view it replaced.
        let publishing = self.publishing_view.lock();
        if publishing.generation != generation {
            return;
        }
        let current = self.view();
        if publishing.has_base && delta.revision <= current.revision {
            return;
        }
        let applied =
            (publishing.has_base && current.revision == delta.base).then(|| crate::view_delta::apply(&current, &delta));
        let error = match applied {
            Some(Ok((mut view, members))) => {
                // What came new from the hub, by this machine's clock.
                for member in
                    view.directory.members.iter_mut().filter(|member| members.contains(&member.name.to_string()))
                {
                    let member = std::sync::Arc::make_mut(member);
                    member.since = member.since.map(|at| self.local(at));
                    member.settled = member.settled.map(|at| self.local(at));
                }
                match self.adopt_held(view, &publishing) {
                    Ok(notice) => {
                        drop(publishing);
                        self.announce_view(notice);
                        return;
                    }
                    Err(error) => error,
                }
            }
            Some(Err(error)) => error,
            None => String::new(),
        };
        drop(publishing);
        if !error.is_empty() {
            self.node.log(format!("putting in what changed in the view: {error}; asking for it whole"));
        }
        self.request_view(generation);
    }

    /// Takes `view`, its times by this machine's clock, as this member's
    /// view now.
    pub(super) fn adopt(&self, generation: u64, view: View) -> Result<Notice, String> {
        let mut publishing = self.publishing_view.lock();
        if publishing.generation != generation
            || self.connection.lock().as_ref().is_none_or(|current| current.generation != generation)
        {
            return Err("the connection that supplied the directory ended".into());
        }
        if publishing.has_base && view.revision > 0 && view.revision < self.view().revision {
            return Ok(Notice::Same);
        }
        let first = !publishing.has_base;
        let notice = self.adopt_held(view, &publishing)?;
        publishing.has_base = true;
        self.view_synced.store(generation, Ordering::Release);
        // A requested snapshot can be identical to the last one on disk.
        self.view_updates.notify_waiters();
        Ok(if first { Notice::Directory } else { notice })
    }

    /// `adopt`, by one who already holds the view's publishing.
    fn adopt_held(
        &self,
        mut view: View,
        _publishing: &std::sync::MutexGuard<'_, Publication>,
    ) -> Result<Notice, String> {
        // Who came or went since the hub made it.
        self.with_presences(&mut view);
        if view.hub != self.hub {
            return Err(format!("the hub gave a view of {}, not of {}", view.hub, self.hub));
        }
        let me = self.me();
        if view.me != me {
            // The hub renamed this machine: it says so of this machine's key.
            let renamed = view.me().is_some_and(|member| member.key == self.key.public() && member.named(&me));
            if !renamed {
                return Err(format!("the hub gave the view of {}, not of {me}", view.me));
            }
            self.follow_name(view.me.clone());
        }
        // Its number alone is no change.
        let current = self.view();
        let revision = std::mem::replace(&mut view.revision, current.revision);
        let changed = *current != view;
        let notice = if !changed {
            Notice::Same
        } else if synced_alone(&current, &view) {
            Notice::Numbers
        } else {
            Notice::Directory
        };
        view.revision = revision;
        if changed {
            self.follow_addresses(&view);
            let mut current = self.view.lock();
            // Who came or went while it was being taken goes in with it: a
            // change told meanwhile went into the view it replaces.
            self.with_presences(&mut view);
            let records_changed = view.records_changed(&current);
            let ways_changed = view.ways_changed(&current);
            let previous = std::mem::replace(&mut *current, Arc::from(view));
            let catalog_view = current.clone();
            drop(current);
            self.keep_view();
            self.view_updates.notify_waiters();
            if records_changed {
                self.history_catalogs.view(&catalog_view);
                let _ = self.record_changes.send(None);
            }
            if let Some(this) = self.this.upgrade() {
                this.follow_view();
            }
            self.prune_afoot(&previous, &catalog_view);
            if ways_changed {
                self.ways_changed();
            }
        } else if revision != current.revision {
            // The same view under the hub's new number, which its next
            // change starts from.
            let mut current = self.view.lock();
            let mut next = View::clone(&current);
            next.revision = revision;
            *current = Arc::new(next);
        }
        self.reroute_if_changed();
        Ok(notice)
    }

    /// Writes the view held to disk: at once when none was written within
    /// `KEEPING`, else when that has passed, unless a write is due already.
    pub(super) fn keep_view(&self) {
        if self.keeping.swap(true, Ordering::SeqCst) {
            return;
        }
        let wait = self.kept_at.lock().map_or(Duration::ZERO, |at| KEEPING.saturating_sub(at.elapsed()));
        let this = self.this.clone();
        fastctx_platform::task::spawn(async move {
            tokio::time::sleep(wait).await;
            let Some(inner) = this.upgrade() else { return };
            inner.keeping.store(false, Ordering::SeqCst);
            *inner.kept_at.lock() = Some(std::time::Instant::now());
            let view = inner.view();
            let path = inner.dir.view();
            match fastctx_platform::task::spawn_blocking(move || state::write(&path, &*view)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => inner.node.log(format!("keeping the view: {error}")),
                Err(error) => inner.node.log(format!("keeping the view: {error}")),
            }
        });
    }
}

/// Whether `after` differs from `before` in how the account's machines stand
/// in syncing alone, its number aside.
fn synced_alone(before: &View, after: &View) -> bool {
    if before.synced == after.synced {
        return false;
    }
    let mut probe = after.clone();
    probe.synced.clone_from(&before.synced);
    probe.revision = before.revision;
    probe == *before
}
