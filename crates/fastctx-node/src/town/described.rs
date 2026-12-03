//! Where a session working in a project changes the project's description
//! when it is not told it where it lives here, as only a session that can
//! work on a computer keeping the project is (`town::description`). Each
//! session has its own place, chosen as a copy of the project's history is
//! (`replicas::location`): a computer of this release it works on, that
//! keeps the project's records and has written the description from them. The place is found again whenever what chose it
//! changes, and a session is told again when it moved.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use fastctx_platform::sync::Mutex;
use fastctx_types::access::{Acting, HubAccount};
use fastctx_types::ipc::Failure;
use fastctx_types::placement::{Location, Resource};
use fastctx_types::residents::Origin;
use fastctx_types::{ResidentId, TownName};

use crate::Node;

/// What a session is told while no computer it works on gives the
/// description.
const NOWHERE: &str = "on no computer you can change it from now: none you work on that keeps the project is online \
     (you are told where once one is)";

/// What a session is told before its place is first found.
const LOOKING: &str = "being looked up (you are told where once it is found)";

#[derive(Clone, PartialEq, Eq)]
enum Told {
    There(Location),
    Nowhere,
}

struct Place {
    town: TownName,
    told: Told,
    /// The place changed since the session was last told it.
    moved: bool,
    /// How many times running no computer was found, and whether it is to
    /// be looked for again: what a computer not ready yet, or an answer
    /// that did not come, says now is not taken for good.
    missed: u32,
    again: bool,
    /// Which looking again is the one waited for: one asked for before is
    /// let go.
    wake: u64,
}

/// The last looking again asked for.
static WAKES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long after no computer was found it is looked for again, the first
/// time; twice as long each time after, to `AGAIN_AT_MOST`.
const AGAIN_FIRST: Duration = Duration::from_secs(30);
const AGAIN_AT_MOST: Duration = Duration::from_secs(10 * 60);

/// The place each session was last found to be told.
#[derive(Default)]
pub(crate) struct Places(Mutex<BTreeMap<ResidentId, Place>>);

impl Places {
    pub(crate) fn retain(&self, live: &BTreeSet<ResidentId>) {
        self.0.lock().retain(|id, _| live.contains(id));
    }

    fn forget(&self, id: &ResidentId) {
        self.0.lock().remove(id);
    }

    /// Keeps `told` as the place of `id` in `town`: how long until it is
    /// looked for again, and which looking again that is, where no computer
    /// was found and that is not asked for already. A place first found, as
    /// after the node started, is told as one that moved: what the session
    /// was told before is not known.
    fn keep(&self, id: &ResidentId, town: &TownName, told: Told) -> Option<(Duration, u64)> {
        let mut places = self.0.lock();
        let before = places.get(id);
        let moved = before.is_none_or(|place| place.moved || place.town != *town || place.told != told);
        // The waits of another project are not this one's.
        let (mut missed, mut again) =
            before.filter(|place| place.town == *town).map_or((0, false), |place| (place.missed, place.again));
        let mut wake = before.map_or(0, |place| place.wake);
        let after = match told {
            Told::Nowhere if !again => {
                let after = AGAIN_FIRST.saturating_mul(1 << missed.min(5)).min(AGAIN_AT_MOST);
                missed = missed.saturating_add(1);
                again = true;
                // Numbered across every session's places, so that a looking
                // again asked for an entry since forgotten is never this one.
                wake = WAKES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                Some((after, wake))
            }
            Told::Nowhere => None,
            // Found, it waits for nothing: a computer gone after is looked
            // for again from the first wait.
            Told::There(_) => {
                (missed, again) = (0, false);
                None
            }
        };
        places.insert(id.clone(), Place { town: town.clone(), told, moved, missed, again, wake });
        after
    }
}

/// Finds where the session of `id`, working for `acting` in `town`, changes
/// the project's description, before its project block is written.
pub(crate) async fn find(node: &Arc<Node>, id: &ResidentId, town: Option<&TownName>, origin: &Origin, acting: &Acting) {
    let Some(town) = town else {
        node.contexts.described.forget(id);
        return;
    };
    let here = {
        let (looking, acting, town) = (node.clone(), acting.clone(), town.clone());
        fastctx_platform::task::blocking(move || super::description::told_here(&looking, &acting, &town)).await
    };
    if here {
        node.contexts.described.forget(id);
        node.contexts.routes.forget_description(id);
        return;
    }
    // Computers slow to answer hold what refreshes the session's context no
    // longer than this; none found, it is looked for again.
    let placed = tokio::time::timeout(PLACING_AT_MOST, place(node, id, town, origin, acting))
        .await
        .unwrap_or_else(|_| Err(Failure::new("no computer that keeps the project answered in time")));
    if node.said.changed(id, "description", placed.as_ref().err().map(|failure| failure.message.as_str()))
        && let Err(failure) = &placed
    {
        node.log.line(format_args!("finding where {id} changes {town}'s description: {}", failure.message));
    }
    let told = match placed {
        Ok(Some(location)) => Told::There(location),
        Ok(None) | Err(_) => Told::Nowhere,
    };
    if let Some((after, wake)) = node.contexts.described.keep(id, town, told) {
        let (node, id, town) = (node.clone(), id.clone(), town.clone());
        drop(fastctx_platform::task::spawn(async move {
            tokio::time::sleep(after).await;
            // Only the looking again still waited for, of this project, and
            // while it is still found nowhere.
            let still = match node.contexts.described.0.lock().get_mut(&id) {
                Some(place) if place.town == town && place.wake == wake => {
                    place.again = false;
                    place.told == Told::Nowhere
                }
                _ => false,
            };
            if still {
                node.contexts.request_project(&id);
            }
        }));
    }
}

/// How long finding a session's place waits at most.
const PLACING_AT_MOST: Duration = Duration::from_secs(30);

async fn place(
    node: &Arc<Node>,
    id: &ResidentId,
    town: &TownName,
    origin: &Origin,
    acting: &Acting,
) -> Result<Option<Location>, Failure> {
    // Asked on the project's own network, as this machine keeps its record,
    // by each account of the session there in the project in turn, the
    // account of its plan first, until one finds a computer. A project of
    // the same name on another network is never the one found.
    let (world, name) = (node.world.clone(), town.clone());
    let Some(kept) = fastctx_platform::task::blocking(move || crate::ledger::names::place(&world, &name))
        .await
        .map_err(|error| Failure::new(format!("reading where the project {town} is kept: {error}")))?
    else {
        return Ok(None);
    };
    let Some(link) = node.link_of(&kept.hub) else { return Ok(None) };
    let planned = crate::plan::load_account(node, id, acting)
        .await
        .ok()
        .flatten()
        .filter(|account| account.hub == kept.hub)
        .map(|account| account.account);
    let view = link.view();
    let mut accounts: Vec<_> =
        node.accounts_on(&link, acting).into_iter().filter(|account| view.in_project(account, &kept.town)).collect();
    if let Some(first) = planned.and_then(|planned| accounts.iter().position(|account| *account == planned)) {
        accounts[..=first].rotate_right(1);
    }
    let mut failed = None;
    for account in accounts {
        let account = HubAccount { hub: kept.hub.clone(), account };
        match crate::replicas::location::prepare(
            node,
            id,
            origin,
            acting,
            &account,
            Resource::Description { project: town.clone() },
        )
        .await
        {
            Ok(Some(location)) => return Ok(Some(location)),
            Ok(None) => {}
            Err(failure) => failed = Some(failure),
        }
    }
    failed.map_or(Ok(None), Err)
}

/// `text`, the project block of `town` as the session of `id` reads it, with
/// its own place for the description; whether that place moved since the
/// session was last told it, which tells it again whoever wrote the record
/// last; and whether it is not found yet but looked for.
pub(crate) fn told(node: &Node, id: &ResidentId, town: &TownName, text: &str) -> (String, bool, bool) {
    let marker = super::instructions::ELSEWHERE.as_str();
    if !text.contains(marker) {
        return (text.to_string(), false, false);
    }
    let found = node
        .contexts
        .described
        .0
        .lock()
        .get(id)
        .filter(|place| place.town == *town)
        .map(|place| (place.told.clone(), place.moved));
    let (at, moved, looking) = match found {
        Some((Told::There(location), moved)) => (format!("{} on {}", location.path, location.machine), moved, false),
        Some((Told::Nowhere, moved)) => (NOWHERE.to_string(), moved, false),
        None => {
            node.contexts.request_project(id);
            (LOOKING.to_string(), false, true)
        }
    };
    (text.replace(marker, &at), moved, looking)
}

/// The session of `id` was told its place as it stands.
pub(crate) fn written(node: &Node, id: &ResidentId) {
    if let Some(place) = node.contexts.described.0.lock().get_mut(id) {
        place.moved = false;
    }
}
