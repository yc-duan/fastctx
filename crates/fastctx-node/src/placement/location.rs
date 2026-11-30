//! The host chooses one place between turns. The account record is the
//! authority; a local receipt pins the coordinates already told this turn.

pub(crate) mod selection;

use crate::Node;
use fastctx_types::{
    Address, MachineName, ResidentId,
    access::{Acting, HubAccount, Purpose},
    account_records::{Request, Response},
    ipc::Failure,
    placement::{KIND, Location, Place},
    remote::{RemoteCall, RemoteReply},
    residents::Origin,
};
use std::sync::Arc;

/// Why there is no plan file: the working computer, or the hub, runs an
/// older Fastctx that cannot keep one.
pub(crate) const OLD_COMPUTER: &str = "update the working computer to synchronize plan copies";
pub(crate) const OLD_HUB: &str = "update the hub to place and synchronize this conversation's plan";

#[derive(Default)]
pub(crate) struct Locations {
    chosen: fastctx_platform::sync::Mutex<std::collections::HashMap<ResidentId, String>>,
    /// Computers found unable to keep plan copies, by when they came online:
    /// asked again only once they connect anew, as after an update.
    outdated: fastctx_platform::sync::Mutex<
        std::collections::HashMap<(fastctx_types::access::HubId, MachineName), Option<jiff::Timestamp>>,
    >,
    /// What was last logged of each conversation's placement failing.
    told: fastctx_platform::sync::Mutex<std::collections::HashMap<ResidentId, String>>,
}
impl Locations {
    pub(crate) fn invalidate(&self, id: &ResidentId) {
        self.chosen.lock().remove(id);
    }

    /// Whether `failure` (none once placing works) is news for `id`, worth a
    /// line in the log.
    pub(crate) fn tell(&self, id: &ResidentId, failure: Option<&str>) -> bool {
        let mut told = self.told.lock();
        match failure {
            Some(failure) if told.get(id).is_some_and(|said| said == failure) => false,
            Some(failure) => {
                told.insert(id.clone(), failure.to_string());
                true
            }
            None => {
                told.remove(id);
                false
            }
        }
    }
}

/// Where the user speaks to `id` from. The same machine as the last words,
/// as nearly always, costs a read, not a sync and a rename on each.
pub(crate) fn speaking(node: &Node, id: &ResidentId, machine: &MachineName) -> Result<(), Failure> {
    let room = node.world.conversation(id);
    fastctx_platform::ensure_private_dir(room.path()).map_err(failure)?;
    let path = room.path().join("working-from.json");
    let changed = fastctx_platform::publish_changed(
        &path,
        &serde_json::to_vec(machine).map_err(failure)?,
        fastctx_platform::Permissions::Private,
    )
    .map_err(failure)?;
    // Where the plan is kept may follow: it is placed again, between turns.
    if changed {
        node.locations.invalidate(id);
        crate::context::request_plan(node, id);
    }
    Ok(())
}

fn read<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<Option<T>, Failure> {
    match fastctx_platform::disk::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(failure),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failure(error)),
    }
}
fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new(error.to_string())
}

pub(crate) async fn read_place(
    link: &fastctx_net::link::Link,
    scope: &HubAccount,
    owner: &Address,
) -> Result<(Option<u64>, Option<Place>), Failure> {
    let Response::Read { record } = link
        .account_records(&scope.account, Request::Read { kind: KIND.into(), key: owner.resident.to_string() })
        .await
        .map_err(failure)?
    else {
        return Err(failure("the hub did not return working-copy placement"));
    };
    let Some(record) = record else { return Ok((None, None)) };
    if record.metadata.deleted {
        return Ok((Some(record.metadata.version), None));
    }
    let place: Place = serde_json::from_value(record.body).map_err(failure)?;
    if place.owner.resident != owner.resident || !link.view().same(&place.owner.machine, &owner.machine) {
        return Err(failure("another conversation already owns this working-copy record"));
    }
    Ok((Some(record.metadata.version), Some(place)))
}

/// A colleague starts with the requester's working computer as its speaking
/// location. It still selects and authorizes a place independently thereafter.
pub(crate) async fn inherit(
    node: &Arc<Node>,
    id: &ResidentId,
    acting: &Acting,
    requester: &Address,
) -> Result<(), Failure> {
    let Some(scope) = super::account(node, acting, None)? else {
        return Ok(());
    };
    let link = node.link_of(&scope.hub).ok_or_else(|| failure("the colleague's account hub is unavailable"))?;
    if !link.view().plan_copies {
        return Ok(());
    }
    if link.view().shared_records {
        if node.is_me(&requester.machine)
            && let Some(location) = read::<Option<Location>>(
                &node.world.conversation(&requester.resident).path().join("working-place.json"),
            )?
            .flatten()
        {
            speaking(node, id, &location.machine)?;
        }
        return Ok(());
    }
    if let Some(machine) = read_place(&link, &scope, requester).await?.1.and_then(|place| place.machine) {
        speaking(node, id, &machine)?;
    }
    Ok(())
}

pub(crate) async fn prepare(
    node: &Arc<Node>,
    id: &ResidentId,
    origin: &Origin,
    acting: &Acting,
) -> Result<Option<Location>, Failure> {
    let room = node.world.conversation(id);
    let receipt = room.path().join("working-place.json");
    if node.residents.now(id).is_some_and(|now| now.turn.is_some()) {
        let receipt = receipt.clone();
        return Ok(fastctx_platform::task::blocking(move || read(&receipt)).await?.flatten());
    }
    let Some(scope) = crate::plan::load_account(node, id, acting).await? else {
        if node.links().is_empty() && matches!(acting, Acting::Here) {
            return Ok(Some(here(node, id).await));
        }
        return Ok(None);
    };
    prepare_for(node, id, origin, acting, &scope).await
}

async fn here(node: &Node, id: &ResidentId) -> Location {
    let (machine, room) = (node.machine(), node.world.conversation(id).path().to_path_buf());
    Location { machine, path: fastctx_platform::task::blocking(move || crate::world::native(&room)).await }
}

pub(crate) async fn prepare_for(
    node: &Arc<Node>,
    id: &ResidentId,
    origin: &Origin,
    acting: &Acting,
    scope: &HubAccount,
) -> Result<Option<Location>, Failure> {
    let room = node.world.conversation(id);
    let receipt = room.path().join("working-place.json");
    let link = node.link_of(&scope.hub).ok_or_else(|| failure("the plan's hub is unavailable"))?;
    if link.view().shared_records {
        let location = crate::replicas::location::prepare(
            node,
            id,
            origin,
            acting,
            scope,
            fastctx_types::placement::Resource::Plan,
        )
        .await?;
        // A turn begun while it was read keeps the plan where it is.
        if node.residents.now(id).is_some_and(|now| now.turn.is_some()) {
            return Ok(fastctx_platform::task::blocking(move || read(&receipt)).await?.flatten());
        }
        let bytes = serde_json::to_vec(&location).map_err(failure)?;
        // Asked again as each turn begins, and the same nearly always.
        fastctx_platform::task::blocking(move || {
            fastctx_platform::publish_changed(&receipt, &bytes, fastctx_platform::Permissions::Private)
        })
        .await
        .map_err(failure)?;
        return Ok(location);
    }
    if !link.view().plan_copies {
        if crate::plan_file::allowed(node, id)? {
            crate::plan_file::request(node, id);
            return Ok(Some(here(node, id).await));
        }
        return Err(failure(OLD_HUB));
    }
    let choices = super::destinations(node, &Acting::one(scope.hub.clone(), scope.account.clone()))?;
    let focus = match node.residents.about(id) {
        Some((about, _)) => about.focus,
        None => crate::focus::opening(&room).await?.map(|opening| opening.focus).unwrap_or_default(),
    };
    let from: Option<MachineName> = read(&room.path().join("working-from.json"))?;
    let local = node.machine();
    let candidates: Vec<super::Destination> =
        super::ranked(&choices, &focus, Some(&local), from.as_ref()).into_iter().cloned().collect();
    let owner = Address { machine: node.machine(), resident: id.clone() };
    let names: Vec<&fastctx_types::access::Written> = candidates.iter().map(|choice| &choice.machine).collect();
    let signature = serde_json::to_string(&(&scope, &owner, names)).map_err(failure)?;
    let known = node.locations.chosen.lock().get(id) == Some(&signature);
    if known && let Some(location) = read::<Option<Location>>(&receipt)? {
        return Ok(location);
    }
    let (selected, settled) = usable(node, &link, scope, candidates).await?;
    // A turn begun while it was read keeps the plan where it is.
    if node.residents.now(id).is_some_and(|now| now.turn.is_some()) {
        return Ok(read::<Option<Location>>(&receipt)?.flatten());
    }
    let mut desired =
        Place { owner: owner.clone(), machine: selected.as_ref().map(|choice| choice.machine.name.clone()) };
    let mut placement = None;
    for _ in 0..8 {
        let (version, current) = read_place(&link, scope, &owner).await?;
        if let Some(current) = &current {
            desired.owner = current.owner.clone();
        }
        if current.as_ref() == Some(&desired) {
            placement = version;
            break;
        }
        match link
            .account_records(
                &scope.account,
                Request::Write {
                    kind: KIND.into(),
                    key: id.to_string(),
                    expected: version,
                    body: serde_json::to_value(&desired).map_err(failure)?,
                },
            )
            .await
            .map_err(failure)?
        {
            Response::Written { metadata } => {
                placement = Some(metadata.version);
                break;
            }
            Response::Conflict { .. } => {}
            _ => return Err(failure("the hub did not record the working-copy location")),
        }
    }
    let placement = placement.ok_or_else(|| failure("the working-copy location keeps changing"))?;
    let owner = desired.owner.clone();
    let resource = fastctx_types::placement::Resource::Plan;
    let location = if let Some(selected) = selected {
        if node.is_here(&selected.machine) {
            let asker = crate::admission::Asker {
                machine: node.machine(),
                hub: scope.hub.clone(),
                account: scope.account.clone(),
                hands: true,
                born: None,
            };
            Some(super::prepare_copy(node, &asker, owner, placement, resource.clone()).await?)
        } else {
            match crate::record_changes::transport::linked(
                &link,
                &selected.machine.name,
                &scope.account,
                Purpose::Hands,
                RemoteCall::WorkingCopy { owner, placement, resource: resource.clone() },
            )
            .await?
            {
                RemoteReply::WorkingCopy { location } => Some(location),
                _ => return Err(failure("the working computer did not return its plan path")),
            }
        }
    } else {
        None
    };
    if node.residents.now(id).is_some_and(|now| now.turn.is_some()) {
        return Ok(read::<Option<Location>>(&receipt)?.flatten());
    }
    fastctx_platform::publish_changed(
        &receipt,
        &serde_json::to_vec(&location).map_err(failure)?,
        fastctx_platform::Permissions::Private,
    )
    .map_err(failure)?;
    node.contexts.routes.observe(
        id,
        crate::context::routes::Route {
            account: scope.clone(),
            resource: fastctx_types::placement::Resource::Plan,
            ownership: None,
            speaking: from,
            selected: location.as_ref().map(|location| location.machine.clone()),
            legacy: true,
        },
    );
    if settled {
        node.locations.chosen.lock().insert(id.clone(), signature);
    }
    Ok(location)
}

/// The first of `candidates` that keeps synchronized plan copies: this
/// computer, or one that says it does. One that cannot, or does not answer,
/// is passed over for the next; the choice is then not settled, so the
/// passed-over one is asked again next time, once updated or back.
async fn usable(
    node: &Node,
    link: &fastctx_net::link::Link,
    scope: &HubAccount,
    candidates: Vec<super::Destination>,
) -> Result<(Option<super::Destination>, bool), Failure> {
    let mut passed: Option<Failure> = None;
    for candidate in candidates {
        if node.is_here(&candidate.machine) {
            return Ok((Some(candidate), passed.is_none()));
        }
        let known = (scope.hub.clone(), candidate.machine.name.clone());
        let since = link.view().member(&candidate.machine.name).and_then(|member| member.since);
        if node.locations.outdated.lock().get(&known) == Some(&since) {
            passed.get_or_insert(failure(OLD_COMPUTER));
            continue;
        }
        let failed = match link.call(&candidate.machine.name, &scope.account, Purpose::Look, RemoteCall::Facts).await {
            Ok(Ok(RemoteReply::Facts(facts))) if facts.plan_copies => {
                node.locations.outdated.lock().remove(&known);
                return Ok((Some(candidate), passed.is_none()));
            }
            Ok(Ok(_)) => {
                node.locations.outdated.lock().insert(known, since);
                failure(OLD_COMPUTER)
            }
            Ok(Err(error)) => error,
            Err(error) => failure(error),
        };
        passed.get_or_insert(failed);
    }
    match passed {
        Some(failed) => Err(failed),
        None => Ok((None, true)),
    }
}
