//! Sealing a conversation for good: in memory, the sidecar, the ledger and
//! its own records, in that order, and never loosened. What follows a seal
//! follows it whether or not every way could be written: its hold, which
//! stops its turn; its archive and the stopping of its work, begun; and what
//! waits for it refused. What could not be done is done again each pass
//! (`make_good`). Its originals are kept until its archive is whole; a
//! deletion past its last look and a seal are ordered by the change, so a
//! seal made as originals go knows it (`Deleting`).

use super::{Risk, Seal, archive, ledger, sidecar, stops};
use crate::Node;
use fastctx_types::ipc::Failure;
use fastctx_types::logins::LoginId;
use fastctx_types::residents::PendingState;
use fastctx_types::{NoticeId, ResidentId};
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The longest what could not be done for a seal waits to be tried again.
const AGAIN_AT_MOST: Duration = Duration::from_secs(300);

/// What is to be done again for a seal, and when.
#[derive(Clone, Copy)]
pub(super) struct Again {
    at: Instant,
    wait: Duration,
}

impl Again {
    fn first() -> Self {
        Self { at: Instant::now(), wait: Duration::from_secs(2) }
    }

    fn after(self) -> Self {
        let wait = (self.wait * 2).min(AGAIN_AT_MOST);
        Self { at: Instant::now() + wait, wait }
    }
}

/// Held while a deletion that went past its last look takes a conversation's
/// originals away: a seal made meanwhile says its archive holds what was
/// left (`Seal::deleting`).
pub(crate) struct Deleting<'a> {
    risk: &'a Risk,
    resident: ResidentId,
}

impl Drop for Deleting<'_> {
    fn drop(&mut self) {
        let mut deleting = self.risk.deleting.lock();
        if let Some(count) = deleting.get_mut(&self.resident) {
            *count -= 1;
            if *count == 0 {
                deleting.remove(&self.resident);
            }
        }
    }
}

impl Risk {
    /// Seals in memory every conversation the sidecar keeps sealed, among
    /// those read at start: called once they are, before any is recovered.
    pub(crate) fn seal_loaded(&self, residents: &crate::residents::Residents) {
        for seal in self.view().sealed.values() {
            residents.mark_sealed(&seal.resident, &seal.how());
        }
    }

    /// The seal of `resident`, where it was sealed.
    pub(crate) fn sealed(&self, resident: &ResidentId) -> Option<Seal> {
        self.view().sealed.get(resident.as_str()).cloned()
    }

    /// Why `resident`'s originals may not go now: it is sealed and its
    /// archive is not whole, or its own records say it is sealed where no
    /// other way does yet.
    pub(crate) fn keeps(&self, residents: &crate::residents::Residents, resident: &ResidentId) -> Option<String> {
        let kept = match self.sealed(resident) {
            Some(seal) => !seal.archived,
            None => residents.sealed(resident).is_some(),
        };
        kept.then(|| {
            format!("{resident} is sealed and its archive is being made; it may be deleted once the archive is whole")
        })
    }

    /// A deletion of `resident` goes past its last look: refused, where
    /// `look`, while its originals are kept (`keeps`), and where its archive
    /// is said to be whole but does not hold what it says, when its originals
    /// are kept again and it is made anew; else held so, under the change,
    /// until what is returned is dropped. The archive is looked at before the
    /// change is taken, which no reading of it holds up, and the seal held
    /// to be the one looked at under it. A deletion begun before is carried
    /// on unlooked.
    pub(crate) async fn deleting<'a>(
        &'a self,
        node: &Arc<Node>,
        resident: &ResidentId,
        look: bool,
    ) -> Result<Deleting<'a>, Failure> {
        let looked = match self.sealed(resident).filter(|seal| look && seal.archived) {
            Some(seal) => {
                let (world, checked) = (node.world.clone(), seal.clone());
                let holds = fastctx_platform::task::blocking(move || archive::verified(&world, &checked)).await;
                Some((seal, holds))
            }
            None => None,
        };
        let _changing = self.changing.lock().await;
        if look && let Some(why) = self.keeps(&node.residents, resident) {
            return Err(Failure::not_run(why));
        }
        if look && let Some(seal) = self.sealed(resident).filter(|seal| seal.archived) {
            let holds = match looked {
                // Looked at as it stands now: of the same event, made as often.
                Some((checked, holds)) if checked.event == seal.event && checked.remade == seal.remade => holds,
                _ => {
                    return Err(Failure::not_run(format!(
                        "{resident} was sealed anew as it was looked at; it is asked again"
                    )));
                }
            };
            if !holds.as_ref().is_ok_and(|holds| *holds) {
                let seal = self.unarchived(node, &seal).await;
                if self.archiving.lock().insert(resident.clone()) {
                    archive::begin(node, seal);
                }
                let why = match holds {
                    Err(error) => format!("its archive could not be read ({error})"),
                    Ok(_) => "its archive does not hold what it says".to_string(),
                };
                return Err(Failure::not_run(format!(
                    "{resident} is sealed and {why}; it is being made again, and it may be deleted once it is whole"
                )));
            }
        }
        *self.deleting.lock().entry(resident.clone()).or_default() += 1;
        Ok(Deleting { risk: self, resident: resident.clone() })
    }

    /// The archive of `resident`, said to be whole, looked at again as a
    /// reading found it not to hold what it says: where it does not, made
    /// again as a deletion that finds so makes it.
    pub(crate) async fn look_again(&self, node: &Arc<Node>, resident: &ResidentId) {
        let Some(seal) = self.sealed(resident).filter(|seal| seal.archived) else { return };
        let (world, checked) = (node.world.clone(), seal.clone());
        let holds = fastctx_platform::task::blocking(move || archive::verified(&world, &checked)).await;
        if holds.as_ref().is_ok_and(|holds| *holds) {
            return;
        }
        let _changing = self.changing.lock().await;
        if self.sealed(resident).as_ref() != Some(&seal) {
            return;
        }
        let seal = self.unarchived(node, &seal).await;
        if self.archiving.lock().insert(resident.clone()) {
            archive::begin(node, seal);
        }
    }

    /// The archive of `seal` does not hold what it says: its originals are
    /// kept again until it is made anew, kept so in memory, the sidecar and
    /// the ledger, in that order, counted as made again once more so that a
    /// way still keeping it as made counts less at a start. The seal as it
    /// stands now. Called holding the change.
    async fn unarchived(&self, node: &Arc<Node>, seal: &Seal) -> Seal {
        let Some(mut kept) = self.sealed(&seal.resident).filter(|kept| kept.event == seal.event && kept.archived)
        else {
            return self.sealed(&seal.resident).unwrap_or_else(|| seal.clone());
        };
        kept.archived = false;
        kept.remade += 1;
        self.apply(|view| {
            view.sealed.insert(kept.resident.as_str().to_string(), kept.clone());
        });
        if let Err(failure) = self.publish(&node.world).await {
            node.log.line(format_args!("keeping that {}'s archive is made again: {}", kept.resident, failure.message));
        }
        let (world, written) = (node.world.clone(), kept.clone());
        if let Err(error) = fastctx_platform::task::blocking(move || ledger::seal(&world, &written)).await {
            node.log.line(format_args!("keeping that {}'s archive is made again: {error}", kept.resident));
        }
        kept
    }

    /// Seals the conversation `resident`, of `login`, for the event `event`:
    /// in memory, then the sidecar, then the ledger, then its own records;
    /// then what follows a seal, whether or not each way could be written.
    /// One sealed before stays sealed as it was, each way written again.
    /// Whether every way was written.
    pub(crate) async fn seal(
        &self,
        node: &Arc<Node>,
        resident: &ResidentId,
        login: &LoginId,
        event: &str,
    ) -> Result<(), Failure> {
        let (seal, kept) = {
            let _changing = self.changing.lock().await;
            let seal = self.sealed(resident).unwrap_or_else(|| Seal {
                resident: resident.clone(),
                login: login.clone(),
                event: event.to_string(),
                at: jiff::Timestamp::now(),
                archived: false,
                remade: 0,
                deleting: self.deleting.lock().contains_key(resident),
                acting: node.residents.about(resident).map(|(about, _)| about.acting),
                name: node.residents.now(resident).and_then(|now| now.title.or(now.first_words)),
            });
            node.residents.mark_sealed(resident, &seal.how());
            self.apply(|view| {
                view.sealed.entry(resident.as_str().to_string()).or_insert_with(|| seal.clone());
            });
            let kept = self.keep_seal(node, &seal).await;
            if kept.is_err() {
                self.unkept.lock().entry(resident.clone()).or_insert_with(Again::first);
            }
            (seal, kept)
        };
        self.changed.send_modify(|count| *count += 1);
        self.sealed_now(node, &seal).await;
        kept
    }

    /// Writes `seal` to the sidecar, the ledger and its own records, holding
    /// the change.
    async fn keep_seal(&self, node: &Arc<Node>, seal: &Seal) -> Result<(), Failure> {
        self.publish(&node.world).await?;
        let (writing, kept) = (node.world.clone(), seal.clone());
        fastctx_platform::task::blocking(move || {
            ledger::seal(&writing, &kept)?;
            crate::residents::write_sealed(&writing.conversation(&kept.resident), &kept.how())
        })
        .await
        .map_err(|error| Failure::new(format!("keeping that {} is sealed: {error}", seal.resident)))
    }

    /// What follows a seal, once at it and again at every start: its hold
    /// published, which stops its turn; its archive made where it is not
    /// yet, and its work stopped, both begun; and what waits for it refused.
    pub(super) async fn sealed_now(&self, node: &Arc<Node>, seal: &Seal) {
        let resident = &seal.resident;
        if let Some((about, _)) = node.residents.about(resident) {
            match crate::usage::login_dir(node, &about) {
                Some(dir) => crate::usage::recheck(node, &about.host.agent, &dir).await,
                None => node.log.line(format_args!(
                    "{resident} is sealed; its login is not known here, so no hold of it is published"
                )),
            }
        }
        if !seal.archived && self.archiving.lock().insert(resident.clone()) {
            archive::begin(node, seal.clone());
        }
        stops::begin(node, resident);
        crate::timeline::described(node, resident);
        crate::desk::removed(node, resident);
        node.watchers.changed.tell(resident);
        node.shown_changed();
        if let Err(error) = sweep(node, resident, crate::residents::sealed_refusal(resident)).await {
            node.log.line(format_args!("refusing what waits for sealed {resident}: {error}; refused again soon"));
            self.sweep_again(resident);
        }
    }

    /// Every seal's following made good at start: holds published, archives
    /// not whole made, work stopped, what waits refused; and the work other
    /// machines told of stopped where it was not all yet.
    pub(crate) async fn resume_seals(&self, node: &Arc<Node>) {
        for seal in self.view().sealed.values() {
            self.sealed_now(node, seal).await;
        }
        keep_gone_made(node);
        stops::resume(node).await;
    }

    /// The making of each archive the ledger keeps as not made whose
    /// conversation is gone, as one whose making ended before it was kept as
    /// made, begun where none goes on: it takes up what was made, or makes
    /// the archive of what is left. Whether the ledger could be read.
    async fn gone_made(&self, node: &Arc<Node>) -> bool {
        let world = node.world.clone();
        let seals = match fastctx_platform::task::blocking(move || ledger::seals(&world)).await {
            Ok(seals) => seals,
            Err(error) => {
                node.log.line(format_args!("reading which archives of conversations gone are made: {error}"));
                return false;
            }
        };
        for seal in seals {
            if !seal.archived
                && self.sealed(&seal.resident).is_none()
                && self.archiving.lock().insert(seal.resident.clone())
            {
                archive::begin(node, seal);
            }
        }
        true
    }

    /// What waits for the sealed or stopped `resident` is to be refused
    /// again: what took some of it let it go unsent, or refusing it failed.
    pub(crate) fn sweep_again(&self, resident: &ResidentId) {
        self.unswept.lock().entry(resident.clone()).or_insert_with(Again::first);
    }

    /// Refusing the words `id` for the sealed or stopped `resident` failed,
    /// maybe after it was kept: made again by the next sweep, wherever they
    /// stand then.
    pub(crate) fn refuse_again(&self, resident: &ResidentId, id: &NoticeId) {
        self.unfinished.lock().insert((resident.clone(), id.clone()));
        self.sweep_again(resident);
    }

    /// The words `id` for `resident` stand refused, whole.
    fn finished(&self, resident: &ResidentId, id: &NoticeId) {
        self.unfinished.lock().remove(&(resident.clone(), id.clone()));
    }

    fn unfinished_of(&self, resident: &ResidentId) -> Vec<NoticeId> {
        self.unfinished.lock().iter().filter(|(of, _)| of == resident).map(|(_, id)| id.clone()).collect()
    }

    /// Does again, as each comes due, what could not be done for a seal: a
    /// seal not kept in every way is kept, and what waits for a sealed or
    /// stopped conversation is refused.
    pub(crate) async fn make_good(&self, node: &Arc<Node>) {
        let now = Instant::now();
        let due: Vec<(ResidentId, Again)> = {
            let mut unkept = self.unkept.lock();
            let due: Vec<(ResidentId, Again)> =
                unkept.iter().filter(|(_, again)| again.at <= now).map(|(id, again)| (id.clone(), *again)).collect();
            for (id, _) in &due {
                unkept.remove(id);
            }
            due
        };
        for (resident, again) in due {
            let Some(seal) = self.sealed(&resident) else { continue };
            let kept = {
                let _changing = self.changing.lock().await;
                self.keep_seal(node, &seal).await
            };
            if let Err(failure) = kept {
                node.log.line(format_args!("{}; kept again in {} s", failure.message, again.after().wait.as_secs()));
                self.unkept.lock().insert(resident, again.after());
            }
        }
        let due: Vec<(ResidentId, Again)> = {
            let mut unswept = self.unswept.lock();
            let due: Vec<(ResidentId, Again)> =
                unswept.iter().filter(|(_, again)| again.at <= now).map(|(id, again)| (id.clone(), *again)).collect();
            for (id, _) in &due {
                unswept.remove(id);
            }
            due
        };
        for (resident, again) in due {
            let refusal = if node.residents.sealed(&resident).is_some() {
                crate::residents::sealed_refusal(&resident)
            } else if node.residents.stopped(&resident).is_some() {
                crate::residents::stopped_refusal(&resident)
            } else {
                continue;
            };
            if let Err(error) = sweep(node, &resident, refusal).await {
                node.log.line(format_args!(
                    "refusing what waits for {resident}: {error}; refused again in {} s",
                    again.after().wait.as_secs()
                ));
                self.unswept.lock().insert(resident, again.after());
            }
        }
    }

    /// The archive of `made`'s conversation was made whole for its event: its
    /// originals may go. Kept in the ledger, then the sidecar, then memory,
    /// as letting go is; one not kept is kept again by the archive's own
    /// task. Made for an event the seal no longer names, or before the seal
    /// was found not to hold what it says, it lets nothing go, and the
    /// archive of the seal as it stands is begun.
    pub(super) async fn archived(&self, node: &Arc<Node>, made: &Seal) -> Result<(), Failure> {
        let _changing = self.changing.lock().await;
        let resident = &made.resident;
        let Some(mut seal) = self.sealed(resident) else {
            // Its conversation deleted meanwhile, the seal lives in the ledger
            // alone: kept there as made, for a holder to find it; one the
            // ledger keeps for another event, or to be made again since, has
            // its making begun as it stands.
            let (world, made) = (node.world.clone(), made.clone());
            let kept = fastctx_platform::task::blocking(move || -> std::io::Result<Option<Seal>> {
                match ledger::seal_of(&world, &made.resident)? {
                    Some(mut kept) if !kept.archived && kept.event == made.event && kept.remade == made.remade => {
                        kept.archived = true;
                        ledger::seal(&world, &kept)?;
                        Ok(None)
                    }
                    Some(kept) if !kept.archived => Ok(Some(kept)),
                    Some(_) => Ok(None),
                    // The ledger never kept it, its writing failing as it was
                    // sealed: kept now, as made, for a holder to find it.
                    None => {
                        let mut kept = made.clone();
                        kept.archived = true;
                        ledger::seal(&world, &kept)?;
                        Ok(None)
                    }
                }
            })
            .await;
            // Its making is done only once that is kept: kept again till then,
            // no other making begins.
            return match kept {
                Ok(Some(next)) => {
                    archive::begin(node, next);
                    Ok(())
                }
                Ok(None) => {
                    self.archiving.lock().remove(resident);
                    Ok(())
                }
                Err(error) => Err(Failure::new(format!("keeping that {resident}'s archive is made: {error}"))),
            };
        };
        // Sealed for another event, or found not to hold what it says and to
        // be made again since this making began: what it made counts for
        // nothing, and the making goes on for the seal as it stands.
        if seal.event != made.event || seal.remade != made.remade {
            if !seal.archived {
                archive::begin(node, seal);
            } else {
                self.archiving.lock().remove(resident);
            }
            return Ok(());
        }
        seal.archived = true;
        let (world, kept) = (node.world.clone(), seal.clone());
        fastctx_platform::task::blocking(move || ledger::seal(&world, &kept))
            .await
            .map_err(|error| Failure::new(format!("keeping that {resident}'s archive is made: {error}")))?;
        let mut next = (*self.view()).clone();
        next.sealed.insert(resident.as_str().to_string(), seal.clone());
        let writing = node.world.clone();
        fastctx_platform::task::blocking(move || sidecar::publish(&writing, &next))
            .await
            .map_err(|error| Failure::new(format!("keeping what is sealed: {error}")))?;
        self.apply(|view| {
            view.sealed.insert(resident.as_str().to_string(), seal);
        });
        self.archiving.lock().remove(resident);
        Ok(())
    }

    /// Forgets the seal of `resident`, deleted once its archive was whole:
    /// the ledger keeps it. The sidecar goes first; one not written keeps it
    /// in memory too, until a start finds its conversation gone.
    pub(crate) async fn forget(&self, node: &Arc<Node>, resident: &ResidentId) {
        let _changing = self.changing.lock().await;
        if self.sealed(resident).is_none() {
            return;
        }
        let mut next = (*self.view()).clone();
        next.sealed.remove(resident.as_str());
        let writing = node.world.clone();
        match fastctx_platform::task::blocking(move || sidecar::publish(&writing, &next)).await {
            Ok(()) => self.apply(|view| {
                view.sealed.remove(resident.as_str());
            }),
            Err(error) => node.log.line(format_args!("forgetting that {resident} was sealed: {error}")),
        }
    }
}

/// Refuses what waits for the sealed or stopped conversation `resident`,
/// with `refusal`, as a host's refusal is reported (`lifecycle::refused`), so
/// those who sent it stop asking; what goes with a next turn is dropped.
/// What a tool's answer is taking is left to it; what went on toward its
/// host meanwhile is left to its own receipt. Each is refused as not known
/// to have been read rather than as not sent: one waiting may have been
/// written out to its session before, by an answer whose receipt never
/// came, here or before this node started. A refusal whose following failed
/// before is made again, so it is followed whole. Fails where some could
/// not be refused.
pub(crate) async fn sweep(node: &Arc<Node>, resident: &ResidentId, refusal: Failure) -> io::Result<()> {
    let directory = node.world.conversation(resident);
    let waiting = fastctx_platform::task::blocking(move || {
        crate::inbox::those(&directory, |row| row.state == PendingState::Waiting)
    })
    .await?;
    let mut failed = None;
    let mut ids: Vec<NoticeId> = node.risk.unfinished_of(resident);
    for row in waiting {
        let id = row.delivery.id.clone();
        if node.taking.lock().contains(&(resident.clone(), id.clone())) {
            continue;
        }
        if row.delivery.notice.along().is_some() {
            let directory = node.world.conversation(resident);
            let dropped =
                crate::delivery::local(&directory, move |directory| crate::inbox::withdraw(directory, &id)).await;
            // One gone on toward its host meanwhile is its host's.
            if let Err(error) = dropped {
                match crate::inbox::read(&node.world.conversation(resident), &row.delivery.id) {
                    Ok(Some(kept)) if kept.state != PendingState::Waiting => {}
                    Ok(None) => {}
                    Ok(Some(_)) => failed = Some(error),
                    Err(read) => failed = Some(read),
                }
            }
            continue;
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    for id in ids {
        if node.taking.lock().contains(&(resident.clone(), id.clone())) {
            continue;
        }
        match crate::lifecycle::refused::reject_unsure(node, resident, &id, refusal.clone()).await {
            Ok(_) => node.risk.finished(resident, &id),
            Err(failure) => {
                node.risk.unfinished.lock().insert((resident.clone(), id.clone()));
                failed = Some(io::Error::other(format!("refusing {id}: {}", failure.message)));
            }
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Begins the making of the archives of conversations gone (`Risk::gone_made`)
/// apart from what else starts, the ledger read again a while later where
/// it could not be.
fn keep_gone_made(node: &Arc<Node>) {
    let weak = Arc::downgrade(node);
    drop(fastctx_platform::lasting::spawn(move || {
        let weak = weak.clone();
        async move {
            let mut again = crate::again::Again::default();
            loop {
                let Some(node) = weak.upgrade() else { return };
                if node.risk.gone_made(&node).await {
                    return;
                }
                drop(node);
                tokio::time::sleep(again.next()).await;
            }
        }
    }));
}

/// Refuses to move the conversation `conversation` off this stopped node,
/// whole or as an export, where it is sealed by its own records, the
/// sidecar or the ledger, or where any of them cannot be read to say it is
/// not. Called holding the node's lock.
pub(crate) fn not_moved_sealed(world: &fastctx_types::layout::WorldDir, conversation: &str) -> io::Result<()> {
    let Ok(id) = conversation.parse::<ResidentId>() else { return Ok(()) };
    let unclear = |what: &str, error: io::Error| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("whether {id} is sealed could not be told from {what} ({error}); it is not moved"),
        )
    };
    let sealed = crate::residents::read_sealed(&world.conversation(&id))
        .map_err(|error| unclear("its own records", error))?
        .is_some()
        || sidecar::read(world)
            .map_err(|error| unclear("what is paused here", error))?
            .sealed
            .contains_key(id.as_str())
        || super::offline::sealed(world, &id).map_err(|error| unclear("the pauses' ledger", error))?;
    if sealed {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{id} {}; a sealed conversation is not moved to another machine", super::SEALED),
        ));
    }
    Ok(())
}
