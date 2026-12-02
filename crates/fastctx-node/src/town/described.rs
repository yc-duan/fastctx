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
}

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
    /// looked for again, where no computer was found and that is not asked
    /// for already.
    fn keep(&self, id: &ResidentId, town: &TownName, told: Told) -> Option<Duration> {
        let mut places = self.0.lock();
        let before = places.get(id);
        let moved = before.is_some_and(|place| place.moved || place.town != *town || place.told != told);
        let (mut missed, mut again) = before.map_or((0, false), |place| (place.missed, place.again));
        let after = match told {
            Told::Nowhere if !again => {
                let after = AGAIN_FIRST.saturating_mul(1 << missed.min(5)).min(AGAIN_AT_MOST);
                missed = missed.saturating_add(1);
                again = true;
                Some(after)
            }
            Told::Nowhere => None,
            Told::There(_) => {
                missed = 0;
                None
            }
        };
        places.insert(id.clone(), Place { town: town.clone(), told, moved, missed, again });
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
    let placed = place(node, id, town, origin, acting).await;
    if node.said.changed(id, "description", placed.as_ref().err().map(|failure| failure.message.as_str()))
        && let Err(failure) = &placed
    {
        node.log.line(format_args!("finding where {id} changes {town}'s description: {}", failure.message));
    }
    let told = match placed {
        Ok(Some(location)) => Told::There(location),
        Ok(None) | Err(_) => Told::Nowhere,
    };
    if let Some(after) = node.contexts.described.keep(id, town, told) {
        let (node, id) = (node.clone(), id.clone());
        drop(fastctx_platform::task::spawn(async move {
            tokio::time::sleep(after).await;
            if let Some(place) = node.contexts.described.0.lock().get_mut(&id) {
                place.again = false;
            }
            node.contexts.request_project(&id);
        }));
    }
}

async fn place(
    node: &Arc<Node>,
    id: &ResidentId,
    town: &TownName,
    origin: &Origin,
    acting: &Acting,
) -> Result<Option<Location>, Failure> {
    // Asked on the project's own network, as this machine keeps its record,
    // by an account of the session there: the account of its plan where it
    // is on that network, else one of its accounts there in the project. A
    // project of the same name on another network is never the one found.
    let (world, name) = (node.world.clone(), town.clone());
    let Some(kept) = fastctx_platform::task::blocking(move || crate::ledger::names::place(&world, &name))
        .await
        .map_err(|error| Failure::new(format!("reading where the project {town} is kept: {error}")))?
    else {
        return Ok(None);
    };
    let Some(link) = node.link_of(&kept.hub) else { return Ok(None) };
    let planned =
        crate::plan::load_account(node, id, acting).await.ok().flatten().filter(|account| account.hub == kept.hub);
    let view = link.view();
    let account = planned.or_else(|| {
        node.accounts_on(&link, acting)
            .into_iter()
            .find(|account| view.in_project(account, &kept.town))
            .map(|account| HubAccount { hub: kept.hub.clone(), account })
    });
    let Some(account) = account else { return Ok(None) };
    crate::replicas::location::prepare(
        node,
        id,
        origin,
        acting,
        &account,
        Resource::Description { project: town.clone() },
    )
    .await
}

/// `text`, the project block of `town` as the session of `id` reads it, with
/// its own place for the description; and whether that place moved since
/// the session was last told it, which tells it again whoever wrote the
/// record last.
pub(crate) fn told(node: &Node, id: &ResidentId, town: &TownName, text: &str) -> (String, bool) {
    let marker = super::instructions::ELSEWHERE.as_str();
    if !text.contains(marker) {
        return (text.to_string(), false);
    }
    let found = node
        .contexts
        .described
        .0
        .lock()
        .get(id)
        .filter(|place| place.town == *town)
        .map(|place| (place.told.clone(), place.moved));
    let (at, moved) = match found {
        Some((Told::There(location), moved)) => (format!("{} on {}", location.path, location.machine), moved),
        Some((Told::Nowhere, moved)) => (NOWHERE.to_string(), moved),
        None => {
            node.contexts.request_project(id);
            (LOOKING.to_string(), false)
        }
    };
    (text.replace(marker, &at), moved)
}

/// The session of `id` was told its place as it stands.
pub(crate) fn written(node: &Node, id: &ResidentId) {
    if let Some(place) = node.contexts.described.0.lock().get_mut(id) {
        place.moved = false;
    }
}
