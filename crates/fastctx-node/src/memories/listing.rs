//! Only headings are delivered unsolicited. A foreground turn never asks
//! an organizer to decide which of the user's earlier claims matter.

use super::{Library, Node};
use fastctx_platform::sync::Mutex;
use fastctx_types::{
    ResidentId,
    access::Acting,
    memories::{
        Project,
        directory::{self, Scope, Style},
    },
};
use jiff::Timestamp;
use std::{collections::BTreeMap, time::Instant};

#[derive(Default)]
pub(super) struct Listings(Mutex<BTreeMap<ResidentId, Layout>>);

#[derive(Clone, Copy, Default)]
struct Layout {
    last: Option<Instant>,
    private: Style,
}

impl Listings {
    fn previous(&self, id: &ResidentId) -> Layout {
        self.0.lock().get(id).copied().unwrap_or_default()
    }

    fn save(&self, id: &ResidentId, update: impl FnOnce(&mut Layout)) {
        let mut layouts = self.0.lock();
        if layouts.len() >= 256
            && !layouts.contains_key(id)
            && let Some(old) = layouts.iter().min_by_key(|(_, v)| v.last).map(|(id, _)| id.clone())
        {
            layouts.remove(&old);
        }
        let layout = layouts.entry(id.clone()).or_default();
        update(layout);
        layout.last = Some(Instant::now());
    }
}

fn allowance(node: &Node, id: &ResidentId, acting: &Acting) -> usize {
    let agent = crate::here::agent_of(node, id);
    match agent.as_deref() {
        Some("claude") => directory::NORMAL,
        Some("codex") => {
            let profile = crate::profile::session::get(node, acting);
            match profile.codex.get("model_context_window").and_then(|n| n.as_u64()) {
                Some(0..=32_768) => 4096,
                Some(32_769..=127_999) => directory::SHORT,
                _ => directory::NORMAL,
            }
        }
        _ => directory::SHORT,
    }
}

pub(super) fn private(
    node: &Node,
    id: &ResidentId,
    acting: &Acting,
    library: &Library,
    scope: Option<&Project>,
) -> String {
    let mut scopes = Vec::new();
    let mut incomplete = false;
    let now = Timestamp::now();
    for place in std::iter::once(None).chain(scope.map(Some)) {
        if let Some(book) = library.books.held(place) {
            let mut collection = Scope::book(&book, now);
            if let Some(current) = place {
                collection.name = Scope::project_name(current);
            }
            scopes.push(collection);
        } else {
            incomplete = true;
        }
    }
    let prior = library.listings.previous(id);
    let budget = allowance(node, id, acting);
    let note =
        if incomplete { "Directory incomplete. Use fastctx memory search to browse the current titles.\n" } else { "" };
    let result = directory::render(&scopes, budget.saturating_sub(note.len()), prior.private);
    if !incomplete {
        library.listings.save(id, |layout| layout.private = result.style);
    }
    result.text + note
}
