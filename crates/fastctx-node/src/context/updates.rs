//! Coalesced refreshes of changed sources. Each conversation keeps its own
//! refresh lock and shared management gate; at most two background refreshes run.

use super::{
    dependencies,
    parts::{self, COUNT, Part, Parts},
};
use crate::Node;
use fastctx_platform::sync::Mutex;
use fastctx_types::{ResidentId, ipc::Failure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);
const BACKGROUND: usize = 2;
/// An unchanged failure stops after four attempts, until its inputs change.
const SAME_FAILURES: u32 = 4;

pub(crate) struct Updates {
    pending: Mutex<BTreeMap<ResidentId, Pending>>,
    wake: tokio::sync::Notify,
    pub(crate) routes: super::routes::Routes,
    pub(crate) projects: super::projects::Projects,
    pub(crate) reading: super::reading::Reading,
    pub(crate) history_changes: crate::history::watch::Changes,
    pub(crate) history_catalogs: crate::history::context::catalog::Catalogs,
    /// Where each session not told its project's description where it lives
    /// was last found to be told it (`town::described`).
    pub(crate) described: crate::town::described::Places,
    refreshing: crate::leases::Registry<ResidentId, fastctx_platform::doing::Mutex<()>>,
    background: tokio::sync::Semaphore,
    /// The readings afresh of a conversation's context for a turn about to
    /// start, one at a time for each, and how each ended (`afresh`).
    afresh: Mutex<std::collections::HashMap<ResidentId, Reading>>,
}

/// How a reading afresh ended, once it did: a failure's words.
pub(super) type Reading = tokio::sync::watch::Receiver<Option<Result<(), String>>>;

impl Default for Updates {
    fn default() -> Self {
        Self {
            pending: Mutex::default(),
            routes: super::routes::Routes::default(),
            projects: super::projects::Projects::default(),
            reading: super::reading::Reading::default(),
            history_changes: crate::history::watch::Changes::default(),
            history_catalogs: crate::history::context::catalog::Catalogs::default(),
            described: crate::town::described::Places::default(),
            wake: tokio::sync::Notify::new(),
            refreshing: crate::leases::Registry::default(),
            background: tokio::sync::Semaphore::new(BACKGROUND),
            afresh: Mutex::default(),
        }
    }
}

impl Updates {
    pub(crate) fn refreshing(
        &self,
        id: &ResidentId,
    ) -> crate::leases::Lease<ResidentId, fastctx_platform::doing::Mutex<()>> {
        self.refreshing.get_or_insert_with(id, || crate::ranked::refreshing(id))
    }

    pub(super) fn request(&self, id: &ResidentId, parts: Parts) {
        if parts.empty() {
            return;
        }
        self.pending.lock().entry(id.clone()).or_default().invalidate(parts);
        self.wake.notify_one();
    }

    /// The project block of `id` is written again, finding first where its
    /// description is (`town::described`).
    pub(crate) fn request_project(&self, id: &ResidentId) {
        self.request(id, Parts::of(&[Part::Project]));
    }

    /// The plan's guide of `id` is read again once its turn ended: it is read
    /// between turns alone (`sources::plan_guide`).
    pub(crate) fn owe_guide(&self, id: &ResidentId) {
        self.pending.lock().entry(id.clone()).or_default().guide_owed = true;
    }
}

/// The revision of each part of `id`'s context as its sources stand now,
/// taken in as `refresh_later` takes it in: what a reading of them begun now
/// brings up to date (`read_through`).
pub(super) fn revision_now(node: &Arc<Node>, id: &ResidentId) -> Option<[u64; COUNT]> {
    let (about, town) = node.residents.about(id)?;
    let observed = observation(node, &about, town.as_ref());
    let inputs = dependencies::Scan::default().inputs(node, &about, town.as_ref());
    let mut pending = node.contexts.pending.lock();
    let pending = pending.entry(id.clone()).or_default();
    pending.observe(inputs, observed);
    Some(pending.revision)
}

/// `part` of `id`'s context was read as `revision` stood: unless its sources
/// changed since, it waits for no other reading.
pub(super) fn read_through(node: &Node, id: &ResidentId, part: Part, revision: &[u64; COUNT]) {
    if let Some(pending) = node.contexts.pending.lock().get_mut(id) {
        let index = part as usize;
        pending.loaded[index] = pending.loaded[index].max(revision[index]);
    }
}

/// Whether `part` of `id`'s context was not read since its sources last
/// changed, as the background reads it (`refresh_later`).
pub(super) fn stale(node: &Node, id: &ResidentId, part: Part) -> bool {
    node.contexts
        .pending
        .lock()
        .get(id)
        .is_none_or(|pending| pending.revision[part as usize] != pending.loaded[part as usize])
}

/// The reading afresh of `id`'s context for a turn: the one under way, or
/// one begun now with `read`, whose end is told on what is returned.
pub(super) fn afresh(
    node: &Arc<Node>,
    id: &ResidentId,
    read: impl FnOnce(
        Arc<Node>,
        ResidentId,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), Failure>> + Send>>,
) -> Reading {
    let mut readings = node.contexts.afresh.lock();
    if let Some(reading) = readings.get(id) {
        return reading.clone();
    }
    let (tell, reading) = tokio::sync::watch::channel(None);
    readings.insert(id.clone(), reading.clone());
    drop(readings);
    let (future, under_way) = (read(node.clone(), id.clone()), UnderWay { node: node.clone(), id: id.clone() });
    fastctx_platform::task::spawn(async move {
        // However the reading ends, the next turn begins another.
        let _under_way = under_way;
        let read = future.await;
        let _ = tell.send(Some(read.map_err(|failure| failure.message)));
    });
    reading
}

/// A reading afresh under way, which the next turn's words wait for.
struct UnderWay {
    node: Arc<Node>,
    id: ResidentId,
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        self.node.contexts.afresh.lock().remove(&self.id);
    }
}

struct Pending {
    inputs: Option<[u64; COUNT]>,
    observed: Option<(u64, u64, u64)>,
    revision: [u64; COUNT],
    loaded: [u64; COUNT],
    working: bool,
    stopped: bool,
    failed: Option<(String, u32)>,
    /// The plan's guide was passed by while a turn ran: it is read again
    /// once the turn ended (`owe_guide`).
    guide_owed: bool,
}

impl Default for Pending {
    fn default() -> Self {
        Self {
            inputs: None,
            observed: None,
            revision: [1; COUNT],
            loaded: [0; COUNT],
            working: false,
            stopped: false,
            failed: None,
            guide_owed: false,
        }
    }
}

impl Pending {
    fn current(&self, observed: (u64, u64, u64)) -> bool {
        self.revision == self.loaded && self.observed == Some(observed)
    }

    fn observe(&mut self, now: [u64; COUNT], observed: (u64, u64, u64)) {
        if let Some(before) = self.inputs {
            let changed = Parts::changed(&before, &now);
            if !changed.empty() {
                self.invalidate(changed);
            }
        }
        self.inputs = Some(now);
        // What a refresh sees changed: one stopped on a failure that came
        // back each time tries again, as the hub it waited for may answer now.
        if self.observed != Some(observed) {
            self.stopped = false;
        }
        self.observed = Some(observed);
    }

    fn invalidate(&mut self, changed: Parts) {
        for part in parts::ALL {
            if changed.contains(part) {
                self.revision[part as usize] = self.revision[part as usize].wrapping_add(1);
            }
        }
        self.stopped = false;
    }
    fn completed(&mut self, revision: [u64; COUNT], failure: Option<String>) -> bool {
        let failed = failure.is_some();
        if self.revision == revision {
            self.failed = match (failure, self.failed.take()) {
                (None, _) => None,
                (Some(now), Some((before, times))) if now == before => Some((now, times.saturating_add(1))),
                (Some(now), _) => Some((now, 1)),
            };
            self.stopped = self.failed.as_ref().is_some_and(|(_, times)| *times >= SAME_FAILURES);
        }
        if self.stopped || (!failed && self.loaded == self.revision) {
            self.working = false;
            return true;
        }
        false
    }
}

// Directory counters avoid repeated scans; each part still decides whether its inputs changed.
fn observation(
    node: &Node,
    about: &fastctx_types::residents::About,
    town: Option<&fastctx_types::TownName>,
) -> (u64, u64, u64) {
    (*node.views.borrow(), *node.ways.borrow(), dependencies::hash(&(about, town)))
}

/// Notes what changed in the sources of `id`'s context and leaves bringing
/// it up to date to the refresh in the background, which tells it with a
/// later answer: what calls this waits for no hub or other machine, nor for
/// a refresh under way. What is read from this machine alone is brought up
/// to date where it is told (`crate::town::notes`).
pub(crate) fn refresh_later(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    node.residents.active(id)?;
    let (about, town) = node.residents.about(id).ok_or_else(|| Failure::new(super::words::UNKNOWN))?;
    let observed = observation(node, &about, town.as_ref());
    if node.contexts.pending.lock().get(id).is_some_and(|pending| pending.current(observed)) {
        return Ok(());
    }
    // What changed is taken in even while a refresh is under way: its next
    // pass reads it, and what an answer leaves out meanwhile is current
    // (`context::withheld`).
    let inputs = dependencies::Scan::default().inputs(node, &about, town.as_ref());
    node.contexts.pending.lock().entry(id.clone()).or_default().observe(inputs, observed);
    start_pending(node, id);
    Ok(())
}

/// Called while the conversation's management gate is held, shared or alone.
pub(crate) async fn refresh(node: &Arc<Node>, id: &ResidentId) -> Result<(), Failure> {
    refresh_giving_way(node, id, &|| false).await
}

/// As `refresh`, ending before the next part where `give_way` says so: what
/// it did not read yet is read by its next pass.
async fn refresh_giving_way(
    node: &Arc<Node>,
    id: &ResidentId,
    give_way: &(dyn Fn() -> bool + Sync),
) -> Result<(), Failure> {
    let refreshing = node.contexts.refreshing(id);
    let _refreshing = refreshing.lock().await;
    node.residents.active(id)?;
    let (about, town) = node.residents.about(id).ok_or_else(|| Failure::new(super::words::UNKNOWN))?;
    let observed = observation(node, &about, town.as_ref());
    if node.contexts.pending.lock().get(id).is_some_and(|pending| pending.current(observed)) {
        return Ok(());
    }
    let inputs = dependencies::Scan::default().inputs(node, &about, town.as_ref());
    let (revision, loaded) = {
        let mut pending = node.contexts.pending.lock();
        let pending = pending.entry(id.clone()).or_default();
        pending.observe(inputs, observed);
        (pending.revision, pending.loaded)
    };
    if revision == loaded {
        return Ok(());
    }
    // A drill makes each refresh take long, as one waiting for a hub that
    // answers slowly does: in the background sharing the conversation's gate,
    // or within an answer that holds it alone (`collect_held`).
    if let Some(took) = fastctx_platform::lab::slow_at("context-refresh") {
        tokio::time::sleep(took).await;
    }
    let mut deferred = None;
    for part in parts::ALL {
        let index = part as usize;
        if revision[index] == loaded[index] {
            continue;
        }
        if give_way() {
            return Ok(());
        }
        let reading = node.contexts.reading.start(node, &about, town.as_ref(), part);
        part.record();
        match part {
            Part::Focus => {
                crate::focus::refresh(node, id).await?;
                super::blocking::with(node, id, |node, id| super::sources::refresh_part_now(node, id, Part::Focus))
                    .await
                    .map_err(crate::record_migration::failure)?;
            }
            Part::User | Part::Project => {
                // Where its project's description is, found before the block
                // is written, which reads it without waiting.
                if matches!(part, Part::Project) {
                    crate::town::described::find(node, id, town.as_ref(), &about.origin, &about.acting).await;
                }
                super::blocking::with(node, id, move |node, id| super::sources::refresh_part_now(node, id, part))
                    .await
                    .map_err(crate::record_migration::failure)?;
            }
            Part::Guide => {
                if !super::sources::plan_guide(node, id, &about.origin, &about.acting)
                    .await
                    .map_err(crate::record_migration::failure)?
                {
                    node.contexts.owe_guide(id);
                }
            }
            Part::Plan => {
                if let crate::plan::Projection::Deferred(why) = crate::plan::project(node, id, &about.acting).await? {
                    // An unavailable plan must not hold up skills and history.
                    deferred = Some(Failure::new(why));
                    continue;
                }
            }
            Part::Skills => super::sources::skills(node, id, &about.acting).await?,
            Part::History => super::map(node, id, town.as_ref(), &about.origin, &about.acting).await?,
        }
        if !reading.current(node) {
            continue;
        }
        // A later source may fail; the successful ones need not run again.
        // A change arriving during this source retains its newer revision.
        if let Some(pending) = node.contexts.pending.lock().get_mut(id) {
            pending.loaded[index] = revision[index];
        }
    }
    deferred.map_or(Ok(()), Err)
}

fn start_pending(node: &Arc<Node>, id: &ResidentId) {
    if !node.residents.host_open(id) {
        return;
    }
    {
        let mut entries = node.contexts.pending.lock();
        let Some(pending) = entries.get_mut(id) else {
            return;
        };
        if pending.working || pending.stopped || pending.revision == pending.loaded {
            return;
        }
        pending.working = true;
    }
    let (node, id) = (node.clone(), id.clone());
    fastctx_platform::lasting::spawn(move || {
        let (id, node) = (id.clone(), node.clone());
        async move {
            let _doing = fastctx_platform::doing::doing(format!("refreshing {id}'s context"));
            let mut again = crate::again::Again::default();
            loop {
                let revision = node.contexts.pending.lock().get(&id).expect("worker owns entry").revision;
                let result = async {
                    let _turn = node.contexts.background.acquire().await.expect("never closed");
                    let gate = node.residents.management(&id)?;
                    let _using = gate.read().await;
                    // Brought up to date sharing the gate, by design.
                    let _through = fastctx_platform::doing::held_through("context");
                    if !node.residents.host_open(&id) {
                        return Ok(());
                    }
                    // Between its parts it gives way to what waits to hold the
                    // gate alone, as a deletion or archiving does: its next
                    // pass reads the rest.
                    let gives_way = !node.earlier.context_refresh_earlier();
                    refresh_giving_way(&node, &id, &|| gives_way && gate.writer_waits()).await
                }
                .await;
                let failure = result.err().map(|error| error.to_string());
                let failed = failure.is_some();
                let active = node.residents.active(&id).is_ok();
                if active {
                    told(&node, &id, failure.as_deref());
                }
                {
                    let mut entries = node.contexts.pending.lock();
                    if !active {
                        entries.remove(&id);
                        break;
                    }
                    let pending = entries.get_mut(&id).expect("worker owns its entry");
                    if !node.residents.host_open(&id) {
                        pending.working = false;
                        break;
                    }
                    if pending.completed(revision, failure) {
                        break;
                    }
                }
                // A refresh that failed is tried again, later each time. One that
                // a change outdated while it ran waits for changes to settle, so a
                // stream of them, as a replica's sync sends, runs it a few times
                // rather than back to back.
                if failed {
                    tokio::time::sleep(again.next()).await;
                } else {
                    again.reset();
                    tokio::time::sleep(SETTLE).await;
                }
            }
        }
    });
}

pub(crate) fn told(node: &Node, id: &ResidentId, failure: Option<&str>) {
    if node.said.changed(id, "context", failure) {
        node.log.line(format_args!("refreshing {id}'s context: {}", failure.unwrap_or_default()));
    }
}

fn scan(node: &Arc<Node>) {
    let generation = (*node.views.borrow(), *node.ways.borrow());
    let mut sources = dependencies::Scan::default();
    let mut live = BTreeSet::new();
    let mut projects = BTreeSet::new();
    for resident in node.residents.everyone().filter(|resident| resident.removed.is_none()) {
        live.insert(resident.id.clone());
        if let Some(town) = &resident.town {
            projects.insert((serde_json::to_string(&resident.about.acting).expect("acting serializes"), town.clone()));
        }
        if !node.residents.host_open(&resident.id) {
            continue;
        }
        // A guide passed by while a turn ran is read again once none runs.
        if resident.now.as_ref().is_none_or(|now| now.turn.is_none())
            && let Some(pending) = node.contexts.pending.lock().get_mut(&resident.id)
            && pending.guide_owed
        {
            pending.guide_owed = false;
            pending.invalidate(Parts::of(&[Part::Guide]));
        }
        let observed = (generation.0, generation.1, dependencies::hash(&(&resident.about, resident.town.as_ref())));
        if node.contexts.pending.lock().get(&resident.id).is_some_and(|pending| pending.current(observed)) {
            continue;
        }
        let now = sources.inputs(node, &resident.about, resident.town.as_ref());
        node.contexts.pending.lock().entry(resident.id.clone()).or_default().observe(now, observed);
        start_pending(node, &resident.id);
    }

    node.contexts.routes.retain(&live);
    node.contexts.described.retain(&live);
    node.contexts.projects.retain(&projects);
    node.contexts.pending.lock().retain(|id, pending| pending.working || live.contains(id));
}

pub(crate) fn start(node: &Arc<Node>) {
    super::records::start(node);
    let node = node.clone();
    fastctx_platform::lasting::spawn(move || {
        let node = node.clone();
        async move {
            let mut views = node.views.subscribe();
            let mut ways = node.ways.subscribe();
            let mut residents = node.residents.changes();
            loop {
                let working = node.clone();
                if let Err(error) = fastctx_platform::task::spawn_blocking(move || scan(&working)).await {
                    node.log.line(format_args!("refreshing conversation contexts: {error}"));
                }
                tokio::select! {
                    _ = views.changed() => {},
                    _ = ways.changed() => {},
                    _ = residents.changed() => {},
                    () = node.contexts.wake.notified() => {},
                }
                tokio::time::sleep(SETTLE).await;
                // Changes during the next scan stay pending for the following scan.
                views.mark_unchanged();
                ways.mark_unchanged();
                residents.mark_unchanged();
            }
        }
    });
}
