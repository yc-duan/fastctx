//! Index into a live World without retaining its conversations. A blink,
//! a clock tick or an arrow key only needs the rows around the selection.

use super::{TalksPage, latest};
use crate::{app::Ctx, kit::find, who};
use fastctx_types::residents::Origin;
use fastctx_types::town::{MachineWho, ResidentNow};
use fastctx_types::world::WorldNow;
use std::cmp::Reverse;
use std::sync::{Arc, Weak};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Scope {
    #[default]
    All,
    Main,
    Colleagues,
}

impl Scope {
    pub(super) fn next(self) -> Self {
        match self {
            Self::All => Self::Main,
            Self::Main => Self::Colleagues,
            Self::Colleagues => Self::All,
        }
    }

    fn includes(self, origin: &Origin) -> bool {
        match self {
            Self::All => true,
            Self::Main => matches!(origin, Origin::User),
            Self::Colleagues => matches!(origin, Origin::Colleague { .. }),
        }
    }
}

#[derive(Default)]
pub(super) struct Directory {
    source: Weak<WorldNow>,
    scope: Scope,
    archived: bool,
    query: String,
    rows: Vec<(usize, usize)>,
}

impl Directory {
    pub(super) fn refresh(&mut self, ctx: &Ctx, scope: Scope, archived: bool, query: &str) -> bool {
        let Some(world) = &ctx.world else {
            *self = Self::default();
            return true;
        };
        let snapshot = Arc::downgrade(world);
        if self.source.ptr_eq(&snapshot) && self.scope == scope && self.archived == archived && self.query == query {
            return false;
        }
        let mut order = Vec::new();
        for (machine, answer) in world.who.machines.iter().enumerate() {
            let MachineWho::Answered { reply, .. } = answer else { continue };
            for (index, row) in reply.residents.iter().enumerate() {
                if row.removed.is_some() != archived
                    || row.about.side
                    || row.benched
                    || !scope.includes(&row.about.origin)
                {
                    continue;
                }
                if !query.is_empty() && !matches_query(ctx, row, query) {
                    continue;
                }
                order.push((Reverse(latest(row)), machine, index));
            }
        }
        order.sort_unstable();
        self.rows = order.into_iter().map(|(_, machine, index)| (machine, index)).collect();
        self.source = snapshot;
        self.scope = scope;
        self.archived = archived;
        query.clone_into(&mut self.query);
        true
    }

    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn get<'a>(&self, ctx: &'a Ctx, at: usize) -> Option<&'a ResidentNow> {
        let world = ctx.world.as_ref()?;
        if !std::ptr::eq(self.source.as_ptr(), Arc::as_ptr(world)) {
            return None;
        }
        let &(machine, index) = self.rows.get(at)?;
        let MachineWho::Answered { reply, .. } = world.who.machines.get(machine)? else { return None };
        reply.residents.get(index)
    }
}

fn matches_query(ctx: &Ctx, row: &ResidentNow, query: &str) -> bool {
    let assignment = match &row.about.origin {
        Origin::Colleague { label, asked_by } => format!("{label} {}", asked_by.resident),
        Origin::User => String::new(),
    };
    let said = format!(
        "{assignment} {} {} {} {} {} {}",
        who::talk_name(row),
        row.about.id,
        row.about.host.agent,
        row.about.machine,
        row.about.model.as_deref().unwrap_or_default(),
        TalksPage::project(ctx, row.town.as_ref()).unwrap_or_default()
    );
    find::score(query, &said).is_some()
}
