//! Removal is recorded in the conversation's own directory and survives
//! host reconnects. Nothing moves: running jobs keep the paths they hold, and
//! the records stay where they are until the user deletes the conversation.
//!
//! A deletion first marks the resident as being deleted, in memory: from
//! then on it takes nothing new, while its turn and commands are stopped.
//! When its records go, a tombstone stays (`tombstones`).

use std::io;

use fastctx_platform::{Permissions, publish_new};
use fastctx_types::ResidentId;
use fastctx_types::ipc::Failure;
use fastctx_types::layout::WorldDir;
use jiff::Timestamp;

use super::Residents;

pub fn removal(world: &WorldDir, id: &ResidentId) -> io::Result<Option<Timestamp>> {
    super::records::read_removed(&world.conversation(id))
}

pub(super) fn refused(id: &ResidentId) -> Failure {
    Failure::not_run(format!(
        "{id} was removed from the World; this session can no longer use World tools or be woken; open a new session to become a resident"
    ))
}

/// What a sealed conversation answers whatever is asked of it: for good.
pub(crate) fn sealed_refusal(id: &ResidentId) -> Failure {
    Failure::refused(format!("{id} {}", crate::risk::SEALED))
}

/// What a conversation whose work stopped for good answers whatever is
/// asked of it.
pub(crate) fn stopped_refusal(id: &ResidentId) -> Failure {
    Failure::refused(format!("{id} {}", crate::risk::STOPPED))
}

/// What a resident takes now (`Residents::takes`).
pub(crate) enum Takes {
    /// Something new, as `Residents::active` allows.
    Now,
    /// Nothing while a deletion under way may yet leave it as it was.
    Later,
    /// Nothing ever again: it is gone, removed or deleted for good.
    Never,
}

/// Held while a deletion of a resident is under way.
pub struct Deleting<'a> {
    residents: &'a Residents,
    id: ResidentId,
}

impl Drop for Deleting<'_> {
    fn drop(&mut self) {
        let mut state = self.residents.lock();
        if let Some(count) = state.deleting.get_mut(&self.id) {
            *count -= 1;
            if *count == 0 {
                state.deleting.remove(&self.id);
            }
        }
    }
}

impl Residents {
    /// Whether the resident `id` takes something new: words, a turn, a
    /// command, a call of its session. What it refuses was not done.
    pub fn active(&self, id: &ResidentId) -> Result<(), Failure> {
        // A refusal for good is said before one that passes, so whatever
        // takes a refusal for good as final takes it whatever else holds.
        if self.sealed(id).is_some() {
            return Err(sealed_refusal(id));
        }
        if self.stopped(id).is_some() {
            return Err(stopped_refusal(id));
        }
        self.stoppable(id)?;
        if self.is_deleting(id) {
            return Err(Failure::not_run(format!("{id} is being deleted")));
        }
        Ok(())
    }

    /// Whether what `id` was handed before may still be settled: a receipt,
    /// a result, the end of work begun before. A sealed conversation, or one
    /// whose work stopped, settles what it was handed before it was; one
    /// removed settles nothing.
    pub(crate) fn settles(&self, id: &ResidentId) -> Result<(), Failure> {
        self.stoppable(id)
    }

    /// Whether the work of `id` stopped for good, and how.
    pub(crate) fn stopped(&self, id: &ResidentId) -> Option<fastctx_types::risk::Stopped> {
        self.lock_for(id).live.get(id).and_then(|live| live.stopped.clone())
    }

    /// Stops the work of `id` for good in memory, where it lives here: from
    /// now on it takes nothing new. Whether it was stopped by this.
    pub(crate) fn mark_stopped(&self, id: &ResidentId, how: &fastctx_types::risk::Stopped) -> bool {
        let mut state = self.lock();
        let Some(live) = state.live.get_mut(id) else { return false };
        if live.stopped.is_some() {
            return false;
        }
        live.stopped = Some(how.clone());
        true
    }

    /// Whether `id` was sealed for good, and how.
    pub(crate) fn sealed(&self, id: &ResidentId) -> Option<fastctx_types::risk::Sealed> {
        self.lock_for(id).live.get(id).and_then(|live| live.sealed.clone())
    }

    /// Seals `id` in memory, where it lives here: from now on it takes
    /// nothing new. Whether it was sealed by this.
    pub(crate) fn mark_sealed(&self, id: &ResidentId, how: &fastctx_types::risk::Sealed) -> bool {
        let mut state = self.lock();
        let Some(live) = state.live.get_mut(id) else { return false };
        if live.sealed.is_some() {
            return false;
        }
        live.sealed = Some(how.clone());
        true
    }

    /// Whether the turn of the resident `id` can be stopped: it lives here
    /// and is not removed, though it may be being deleted.
    pub fn stoppable(&self, id: &ResidentId) -> Result<(), Failure> {
        let mut state = self.lock();
        let Some(live) = state.live.get(id) else {
            return Err(Failure::not_run(match state.tombstones.of(id) {
                Some(_) => format!("{id} was deleted"),
                None => format!("no resident {id} lives here"),
            }));
        };
        if live.removed.is_some() { Err(refused(id)) } else { Ok(()) }
    }

    /// Marks `id` as being deleted until what is returned is dropped.
    pub fn deleting(&self, id: &ResidentId) -> Deleting<'_> {
        *self.lock().deleting.entry(id.clone()).or_default() += 1;
        Deleting { residents: self, id: id.clone() }
    }

    pub fn is_deleting(&self, id: &ResidentId) -> bool {
        let state = self.lock();
        state.deleting.contains_key(id) || state.condemned.contains(id)
    }

    /// What `id` takes now, in one look. A deletion under way that has not
    /// gone past what can be undone leaves the conversation as it was when
    /// refused or given up on, so what waits to go to it waits on rather than
    /// ending.
    pub(crate) fn takes(&self, id: &ResidentId) -> Takes {
        let mut state = self.lock_for(id);
        if state.condemned.contains(id) {
            return Takes::Never;
        }
        let deleting = state.deleting.contains_key(id);
        match state.live.get(id) {
            None => Takes::Never,
            Some(live) if live.removed.is_some() || live.sealed.is_some() || live.stopped.is_some() => Takes::Never,
            Some(_) if deleting => Takes::Later,
            Some(_) => Takes::Now,
        }
    }

    /// Marks `id` as deleted for good: its deletion went past what can be
    /// undone, and it takes nothing new until the node has finished it.
    pub(crate) fn condemn(&self, id: &ResidentId) {
        self.lock().condemned.insert(id.clone());
    }

    /// When the conversation of `id` was deleted from this machine, if it
    /// was lately.
    pub fn deleted(&self, id: &ResidentId) -> Option<Timestamp> {
        self.lock().tombstones.of(id).map(|tombstone| tombstone.at)
    }

    /// The deleted conversation the host session `session` was, if any.
    pub fn deleted_session(&self, session: &str) -> Option<ResidentId> {
        self.lock().tombstones.holding(session).cloned()
    }

    /// Every conversation deleted from this machine lately.
    pub fn tombstones(&self) -> Vec<(ResidentId, super::Tombstone)> {
        self.lock().tombstones.all().map(|(id, tombstone)| (id.clone(), tombstone.clone())).collect()
    }

    pub(crate) fn archived_revision(&self, id: &ResidentId) -> Option<u64> {
        self.lock().live.get(id).filter(|live| live.removed.is_some()).map(|live| live.availability_revision)
    }

    /// How many times `id` was archived or brought back: what is read across
    /// a wait sees by it whether the conversation went away and came back
    /// meanwhile.
    pub(crate) fn availability(&self, id: &ResidentId) -> Option<u64> {
        self.lock().live.get(id).map(|live| live.availability_revision)
    }

    pub fn removed(&self, id: &ResidentId) -> Option<Timestamp> {
        self.lock().live.get(id).and_then(|live| live.removed)
    }

    pub fn management(
        &self,
        id: &ResidentId,
    ) -> Result<crate::leases::Lease<ResidentId, fastctx_platform::doing::RwLock<()>>, Failure> {
        self.lock()
            .live
            .contains_key(id)
            .then(|| self.management.get_or_insert_with(id, || crate::ranked::management(id)))
            .ok_or_else(|| Failure::not_run(format!("no resident {id} lives here")))
    }

    /// Records that the user removed `id`; a reconnect can never turn it
    /// back into an arrival. Returns its directory, where its records stay.
    pub fn remove(&self, world: &WorldDir, id: &ResidentId) -> io::Result<String> {
        let mut state = self.lock();
        let live = state.live.get_mut(id).ok_or_else(|| io::Error::other("unknown resident"))?;
        let directory = world.conversation(id);
        if live.removed.is_none() {
            let at = Timestamp::now();
            match publish_new(
                &directory.removed(),
                &serde_json::to_vec(&at).map_err(io::Error::other)?,
                Permissions::Private,
            ) {
                Ok(()) => live.removed = Some(at),
                // A removal that was recorded before the node last stopped.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    live.removed = super::records::read_removed(&directory)?;
                }
                Err(error) => return Err(error),
            }
            live.availability_revision =
                live.availability_revision.checked_add(1).expect("resident availability revision exhausted");
        }
        Ok(crate::world::native(directory.path()))
    }

    /// Brings back a resident the user archived: it is listed again, its
    /// session may use World tools and be woken again.
    pub fn restore(&self, world: &WorldDir, id: &ResidentId) -> io::Result<()> {
        if !self.knows(id) {
            return Err(io::Error::other("unknown resident"));
        }
        crate::books::resume(&world.conversation(id))?;
        let mut state = self.lock();
        let live = state.live.get_mut(id).ok_or_else(|| io::Error::other("unknown resident"))?;
        match fastctx_platform::disk::remove_file(world.conversation(id).removed()) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        if live.removed.take().is_some() {
            live.availability_revision =
                live.availability_revision.checked_add(1).expect("resident availability revision exhausted");
        }
        Ok(())
    }

    /// Forgets a resident whose conversation is being deleted from this
    /// machine: it is no longer on record, and a tombstone says it was, with
    /// the host sessions it had (`sessions`), before anything is forgotten.
    pub fn forget(&self, world: &WorldDir, id: &ResidentId, mut sessions: Vec<String>) -> io::Result<()> {
        let mut state = self.lock();
        let Some(live) = state.live.get(id) else { return Ok(()) };
        let session = live.about.session.clone();
        let inbox = live.inbox.clone();
        let asked_by = match &live.about.origin {
            fastctx_types::residents::Origin::Colleague { asked_by, .. } => Some(asked_by.clone()),
            fastctx_types::residents::Origin::User => None,
        };
        if let Some(session) = &session
            && !sessions.contains(session)
        {
            sessions.push(session.clone());
        }
        state.tombstones.bury(world, id, super::Tombstone { at: Timestamp::now(), sessions })?;
        state.condemned.remove(id);
        if let Some(session) = &session {
            if state.threads.get::<ResidentId>(session).as_ref() == Some(id) {
                state.threads.remove(session);
            }
            state.forget_session(session);
        }
        if let Some(inbox) = inbox
            && state.inboxes.get::<ResidentId>(&inbox).as_ref() == Some(id)
        {
            state.inboxes.remove(&inbox);
        }
        if let Some(asked_by) = asked_by
            && let Some(started) = state.colleagues.get_mut(&asked_by)
        {
            started.retain(|colleague| colleague != id);
        }
        state.live.remove(id);
        Ok(())
    }
}
