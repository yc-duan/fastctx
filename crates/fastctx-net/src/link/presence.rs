//! Full presence and answer counters can wait in separate queue slots.
//! Each has its own watermark. A counters-only notice never brings a
//! machine online, even when it arrives before the initial directory.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use fastctx_types::MachineName;
use fastctx_types::numbers::Numbers;

use super::Inner;
use crate::directory::{Member, Presence, View};

pub(super) enum Update {
    Full(Presence),
    Numbers(Option<Numbers>),
}

#[derive(Default)]
pub(super) struct Latest {
    full: Option<(u64, Presence)>,
    numbers: Option<(u64, Option<Numbers>)>,
}

impl Latest {
    fn record(&mut self, rev: u64, update: Update) -> bool {
        if self.full.as_ref().is_some_and(|(seen, _)| *seen >= rev) {
            return false;
        }
        match update {
            Update::Full(full) => {
                self.full = Some((rev, full));
                self.numbers = self.numbers.filter(|(seen, _)| *seen > rev);
            }
            Update::Numbers(numbers) => {
                if self.numbers.is_some_and(|(seen, _)| seen >= rev) {
                    return false;
                }
                self.numbers = Some((rev, numbers));
            }
        }
        true
    }

    fn newer_than(&mut self, through: u64) -> bool {
        if self.full.as_ref().is_some_and(|(rev, _)| *rev <= through) {
            self.full = None;
        }
        self.numbers = self.numbers.filter(|(rev, _)| *rev > through);
        self.full.is_some() || self.numbers.is_some()
    }

    fn apply(&self, member: &mut Arc<Member>, full: bool) {
        if full && let Some((_, presence)) = &self.full {
            presence.apply(Arc::make_mut(member));
        }
        if member.online
            && let Some((_, numbers)) = self.numbers
            && member.numbers != numbers
        {
            Arc::make_mut(member).numbers = numbers;
        }
    }
}

impl Inner {
    pub(super) fn heard_presence(&self, generation: u64, machine: MachineName, mut update: Update, rev: u64) {
        let publishing = self.publishing_view.lock();
        if publishing.generation != generation {
            return;
        }
        let full = if let Update::Full(presence) = &mut update {
            presence.since = presence.since.map(|at| self.local(at));
            true
        } else {
            false
        };
        let mut view = self.view.lock();
        let synced = self.view_synced.load(Ordering::Acquire) == generation;
        if synced && rev <= view.presence {
            return;
        }
        let mut presences = self.presences.lock();
        let report = presences.entry(machine.clone()).or_default();
        if !report.record(rev, update) || !synced {
            return;
        }
        let Some(at) = view.members.iter().position(|member| member.name == machine) else { return };
        let before = &view.members[at];
        if !full && (!before.online || report.numbers.is_some_and(|(_, numbers)| before.numbers == numbers)) {
            return;
        }
        let mut after = before.clone();
        report.apply(&mut after, full);
        if before == &after {
            return;
        }
        let route = before.online != after.online || (after.online && before.since != after.since);
        let tools = route
            || before.workbench != after.workbench
            || before.desktop_target != after.desktop_target
            || before.through != after.through;
        let previous = Arc::downgrade(&view);
        Arc::make_mut(&mut view).directory.members[at] = after;
        self.history_catalogs.index.inherit(&previous, &view);
        drop(presences);
        drop(view);
        drop(publishing);
        if route {
            self.activity_route(&machine);
            self.ways_changed();
        }
        if tools {
            self.node.presence_changed();
        } else {
            self.node.numbers_changed();
        }
    }

    pub(super) fn with_presences(&self, view: &mut View) {
        let mut presences = self.presences.lock();
        presences.retain(|_, latest| latest.newer_than(view.presence));
        if !presences.is_empty() {
            for member in &mut view.directory.members {
                if let Some(report) = presences.get(&member.name) {
                    report.apply(member, true);
                }
            }
        }
    }
}
