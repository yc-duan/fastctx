//! What watches the logins this machine's conversations work in, kept from
//! one pass to the next: each login's watch, and the events it holds. An
//! event changed in a pass is kept before any mark of how far a file was
//! read, so a node stopped between the two reads the records again and
//! finds the event by them; an event that could not be kept holds every
//! mark back until it is.

use super::events::{self, Event};
use super::join;
use super::watch::{Watch, count};
use crate::Node;
use fastctx_types::layout::WorldDir;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The most a pass reads of every file together.
const PASS_BYTES: u64 = 64 << 20;
/// The most events of no known conversation held at once; the rest stay in
/// the ledger, looked at again now and then.
const UNNAMED_HELD: usize = 1024;
/// How often the events not done yet are read again from the ledger.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);

/// The events the observer holds between passes.
#[derive(Default)]
pub(super) struct Held {
    /// Events not done yet, by name.
    pub(super) pending: HashMap<String, Event>,
    /// Events changed and not kept yet, by name.
    pub(super) unsaved: BTreeMap<String, Event>,
    /// The event each trace record taken and not kept yet is of.
    pub(super) taken: HashMap<String, String>,
}

impl Held {
    /// The event `id`, as held or kept.
    pub(super) fn found(&self, world: &WorldDir, id: &str) -> io::Result<Option<Event>> {
        match self.unsaved.get(id).or_else(|| self.pending.get(id)) {
            Some(event) => Ok(Some(event.clone())),
            None => events::event(world, id),
        }
    }

    /// The event the trace record `record` is of, where it was taken.
    pub(super) fn record_of(&self, world: &WorldDir, record: &str) -> io::Result<Option<String>> {
        match self.taken.get(record) {
            Some(id) => Ok(Some(id.clone())),
            None => events::record_of(world, record),
        }
    }

    /// Holds `event` as changed, to be kept.
    pub(super) fn changed(&mut self, event: Event) {
        if event.done() {
            self.pending.remove(&event.id);
        } else {
            self.pending.insert(event.id.clone(), event.clone());
        }
        let fresh = match self.unsaved.remove(&event.id) {
            // Taken since it was last kept, in an earlier pass and in this.
            Some(earlier) if earlier.fresh != event.fresh => {
                let mut fresh = earlier.fresh;
                fresh.extend(event.fresh.iter().filter(|record| !fresh.contains(record)).cloned().collect::<Vec<_>>());
                fresh
            }
            _ => event.fresh.clone(),
        };
        self.unsaved.insert(event.id.clone(), Event { fresh, ..event });
    }
}

/// What watches the logins, kept from one pass to the next.
#[derive(Default)]
pub(crate) struct Observer {
    logins: HashMap<String, Watch>,
    pub(super) held: Held,
    loaded: bool,
    looked_again: Option<Instant>,
    /// Counts the passes: each begins one login later than the one before,
    /// so what a pass may read goes round them all.
    turn: usize,
}

impl Observer {
    /// Reads what the watched logins' record files hold that was not read
    /// yet, and keeps how far once every event found is kept: the events to
    /// act on, of a known conversation and not done yet. Call on a thread
    /// that may block.
    pub(crate) fn pass(&mut self, node: &Node) -> Vec<Event> {
        let world = node.world.clone();
        if !self.loaded {
            if let Err(error) = self.load(node, &world) {
                node.log.line(format_args!("reading the classifier's events: {error}; read again soon"));
                return Vec::new();
            }
            self.loaded = true;
        }
        self.redo(node, &world);
        if self.looked_again.is_none_or(|at| at.elapsed() >= LOOK_AGAIN) {
            self.look_again(node, &world);
        }
        let wanted = logins(node);
        // A login watched no more keeps how far its files were read, once
        // every event found in them is kept.
        if self.held.unsaved.is_empty() {
            let dropped: Vec<String> = self.logins.keys().filter(|key| !wanted.contains_key(*key)).cloned().collect();
            for key in dropped {
                if let Some(mut watch) = self.logins.remove(&key)
                    && let Err(error) = watch.keep_marks(&world)
                {
                    node.log.line(format_args!("keeping how far the records were read: {error}"));
                }
            }
        }
        let now = Instant::now();
        let mut budget = PASS_BYTES;
        let changed_before = self.held.unsaved.len();
        let mut order: Vec<(String, PathBuf)> = wanted.into_iter().collect();
        if !order.is_empty() {
            let first = self.turn % order.len();
            order.rotate_left(first);
        }
        self.turn = self.turn.wrapping_add(1);
        let Self { logins, held, .. } = self;
        for (key, dir) in order {
            let watch = logins.entry(key).or_insert_with(|| Watch::new(dir, now));
            if let Err(error) = watch.pass(node, &world, now, held, &mut budget) {
                node.log.line(format_args!(
                    "watching {} for what Claude's safety classifier did: {error}",
                    watch.dir.display()
                ));
            }
        }
        let found = self.held.unsaved.len() > changed_before;
        self.name(node);
        self.keep(node, &world);
        if self.held.unsaved.is_empty() {
            for watch in self.logins.values_mut() {
                if watch.due(now, found)
                    && let Err(error) = watch.keep_marks(&world)
                {
                    node.log.line(format_args!("keeping how far the records were read: {error}"));
                }
            }
        }
        // Only events kept as they stand are done for: one whose keeping
        // failed is done for once it is kept, and judged as it is.
        self.held
            .pending
            .values()
            .filter(|event| event.resident.is_some() && !event.done() && !self.held.unsaved.contains_key(&event.id))
            .cloned()
            .collect()
    }

    /// Takes in the events not done yet, and holds again those lately told
    /// one way to be joined by the other.
    fn load(&mut self, node: &Node, world: &WorldDir) -> io::Result<()> {
        let open = events::open_events(world)?;
        join::held_again(&mut node.risk.reported.lock(), &open);
        for event in open {
            self.held.pending.insert(event.id.clone(), event);
        }
        self.looked_again = Some(Instant::now());
        Ok(())
    }

    /// Takes up again the events the host's word did not do all for.
    fn redo(&mut self, node: &Node, world: &WorldDir) {
        let redo: Vec<String> = std::mem::take(&mut *node.risk.redo.lock()).into_iter().collect();
        for id in redo {
            match self.held.found(world, &id) {
                Ok(Some(event)) if !event.done() => {
                    self.held.pending.insert(id, event);
                }
                Ok(_) => {}
                Err(error) => {
                    node.log.line(format_args!("reading the classifier's event {id}: {error}"));
                    node.risk.redo.lock().insert(id);
                }
            }
        }
    }

    /// Reads again the events not done yet that are not held, as many as
    /// may be.
    fn look_again(&mut self, node: &Node, world: &WorldDir) {
        self.looked_again = Some(Instant::now());
        let open = match events::open_events(world) {
            Ok(open) => open,
            Err(error) => {
                node.log.line(format_args!("reading the classifier's events: {error}"));
                return;
            }
        };
        let mut unnamed = self.held.pending.values().filter(|event| event.resident.is_none()).count();
        for event in open {
            if self.held.pending.contains_key(&event.id) || self.held.unsaved.contains_key(&event.id) {
                continue;
            }
            if event.resident.is_none() {
                if unnamed >= UNNAMED_HELD {
                    continue;
                }
                unnamed += 1;
            }
            self.held.pending.insert(event.id.clone(), event);
        }
    }

    /// Names the conversation of each event held of none, where its session
    /// is one's now and that one was not found to be of another login; past
    /// a bound, the oldest are held no more and stay in the ledger.
    fn name(&mut self, node: &Node) {
        let mut named = Vec::new();
        for event in self.held.pending.values().filter(|event| event.resident.is_none()) {
            if let Some(resident) = crate::claude::resident_of_session(node, &event.session)
                && !event.not_of.contains(&resident)
            {
                let mut event = event.clone();
                event.resident = Some(resident);
                named.push(event);
            }
        }
        for event in named {
            self.held.changed(event);
        }
        let mut unnamed: Vec<(jiff::Timestamp, String)> = self
            .held
            .pending
            .values()
            .filter(|event| event.resident.is_none())
            .map(|event| (event.first, event.id.clone()))
            .collect();
        if unnamed.len() > UNNAMED_HELD {
            unnamed.sort();
            for (_, id) in unnamed.drain(..unnamed.len() - UNNAMED_HELD) {
                if !self.held.unsaved.contains_key(&id) {
                    count("unnamed_set_aside");
                    self.held.pending.remove(&id);
                }
            }
        }
    }

    /// Keeps the events changed, in parts, as far as the ledger takes them.
    fn keep(&mut self, node: &Node, world: &WorldDir) {
        if self.held.unsaved.is_empty() {
            return;
        }
        let events: Vec<Event> = self.held.unsaved.values().cloned().collect();
        for part in events::in_parts(&events) {
            let kept = match events::keep_events(world, part) {
                Ok(kept) => kept,
                Err(error) => {
                    node.log.line(format_args!("keeping the classifier's events: {error}; kept again next pass"));
                    return;
                }
            };
            for event in part {
                self.held.unsaved.remove(&event.id);
                for record in &event.fresh {
                    self.held.taken.remove(record);
                }
            }
            // Held on as kept, merged with what another way kept meanwhile
            // and judged as it was first kept: one done there is done here.
            for kept in kept {
                if kept.done() {
                    self.held.pending.remove(&kept.id);
                } else if self.held.pending.contains_key(&kept.id) {
                    self.held.pending.insert(kept.id.clone(), kept);
                }
            }
        }
    }

    /// What was done for `event` is kept; one all was done for is held no
    /// more. One that could not be kept is kept with the next pass.
    pub(super) fn finished(&mut self, world: &WorldDir, event: Event) -> io::Result<()> {
        match events::keep_events(world, std::slice::from_ref(&event)) {
            Ok(kept) => {
                // As it stands merged with what another way kept meanwhile:
                // not done there, it stays to be done here.
                let merged = kept.into_iter().next().unwrap_or(Event { fresh: Vec::new(), ..event });
                if merged.done() {
                    self.held.pending.remove(&merged.id);
                } else {
                    self.held.pending.insert(merged.id.clone(), merged);
                }
                Ok(())
            }
            Err(error) => {
                self.held.changed(event);
                Err(error)
            }
        }
    }
}

/// The Claude logins this machine's conversations work in, by their key.
fn logins(node: &Node) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    for record in node.residents.everyone() {
        if record.removed.is_some() || record.about.host.agent.as_str() != "claude" {
            continue;
        }
        if let Some(dir) = crate::usage::login_dir(node, &record.about) {
            found.entry(crate::homes::key(&dir)).or_insert(dir);
        }
    }
    found
}
