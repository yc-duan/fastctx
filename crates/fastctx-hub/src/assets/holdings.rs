//! What a machine may hold (design §6.6): the scopes it may hold, listed a
//! page at a time in the order they were described, each with the hub's word
//! on its descriptor; the machine installs those it lacks. A page looks at a
//! bounded number of scopes, so a machine that holds few of many never makes
//! one answer go through them all.

use super::scopes;
use super::{
    Assets,
    bodies::{Membership, Snapshot},
};
use fastctx_net::directory_index::Indexed;
use fastctx_storage::rusqlite::params;
use fastctx_types::MachineName;
use fastctx_types::assets::{Held, Holders, HoldingsAt, Readers, Reply};

/// Scopes one answer looks at, and gives, at most.
const LOOKED_AT_ONCE: i64 = 1024;
const GIVEN_AT_ONCE: usize = 256;

/// The scopes `machine` may hold described after `after`, judged by the
/// directory as it stands, whose `basis` (`shares::basis`) the answer
/// carries: a machine that heard another lists them all again, a scope
/// described long ago being perhaps its to hold now. Call on a thread that
/// may block.
pub(crate) fn list(
    assets: &Assets,
    directory: &Indexed<'_>,
    machine: &MachineName,
    after: Option<HoldingsAt>,
    basis: String,
) -> Result<Reply, String> {
    let (seq, key) = after.map_or((-1, String::new()), |at| (at.seq as i64, at.scope));
    let rows: Vec<(String, i64)> = assets
        .control
        .read_now(move |c| {
            let mut statement = c.prepare_cached(
                "SELECT key, seq FROM asset_scopes WHERE (seq, key) > (?1, ?2) ORDER BY seq, key LIMIT ?3",
            )?;
            let rows = statement.query_map(params![seq, key, LOOKED_AT_ONCE], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok(rows.collect::<std::result::Result<_, _>>()?)
        })
        .map_err(|error| error.to_string())?;
    let looked = rows.len() as i64;
    let (mut scopes, mut through) = (Vec::new(), None);
    'listing: for batch in rows.chunks(scopes::Page::BATCH) {
        let page = scopes::Page::read(assets, batch.iter().map(|(key, _)| key.as_str()))?;
        for (key, seq) in batch {
            through = Some(HoldingsAt { seq: (*seq).max(0) as u64, scope: key.clone() });
            let Some(scope) = page.get(assets, key).filter(|scope| !super::retired::whole(scope)) else { continue };
            if let Readers::Body { body, .. } = &scope.descriptor.readers {
                page.bodies
                    .members(directory, body)
                    .map_err(|error| format!("who may hold {key} cannot be told now: {error}"))?;
            }
            let access = page.access(directory, machine, scope)?;
            if !access.readable() {
                continue;
            }
            assets.holds(key, machine);
            let holds = scope
                .descriptor
                .classes
                .iter()
                .filter(|class| access.class(class))
                .map(|class| class.prefix.clone())
                .collect();
            let readers = readers_here(directory, machine, scope, &page.bodies);
            let frozen = frozen(directory, scope, &page.bodies);
            scopes.push(Held { scope: key.clone(), descriptor: scope.fact.clone(), holds, readers, frozen });
            if scopes.len() >= GIVEN_AT_ONCE {
                break 'listing;
            }
        }
    }
    let next = if looked == LOOKED_AT_ONCE || scopes.len() >= GIVEN_AT_ONCE { through.clone() } else { None };
    Ok(Reply::Holdings { scopes, next, through, basis, epoch: assets.listing_epoch() })
}

/// Those logged in on `machine` who read `scope` by the hub's own gate, as
/// `account@opened`: the machine reads its copy only for them, as they stay
/// (AV01, AV02, AV09). None for a scope no class of which only those logged
/// in hold.
fn readers_here(
    directory: &Indexed<'_>,
    machine: &MachineName,
    scope: &scopes::Scope,
    bodies: &Snapshot,
) -> Vec<String> {
    let descriptor = &scope.descriptor;
    if !descriptor.classes.iter().any(|class| class.holders == Holders::Logged) {
        return Vec::new();
    }
    let Some(member) = directory.member(machine) else { return Vec::new() };
    member
        .logins
        .iter()
        .filter(|account| scopes::reads(directory, account, &descriptor.readers, &descriptor.born, Some(bodies)))
        .filter_map(|account| {
            directory.account(account).map(|found| format!("{account}@{}", found.opened.as_millisecond()))
        })
        .collect()
}

/// Whether `scope` is a body's whose machine is gone from the network now, its
/// members as they were frozen.
fn frozen(directory: &Indexed<'_>, scope: &scopes::Scope, bodies: &Snapshot) -> bool {
    let Readers::Body { body, .. } = &scope.descriptor.readers else { return false };
    let Some(machine) = bodies.machine(body) else { return false };
    directory.member(&machine).is_none_or(|member| directory.body_of(&member.name).as_deref() != Some(body.as_str()))
}

/// An answer of what `machine` may hold, made by the directory as it stood
/// when the request began, judged again by the directory as it stands now
/// (AD05): a scope it may no longer hold is left out. The basis stays the
/// one the listing went by (AE03); judged again by another directory than
/// that, it is none (AF05): what the listing passed by may be this
/// machine's now, though what decides holding come back to how it was, and
/// a machine told no basis lists all again. Sealed, nothing is given.
pub(crate) fn recheck(
    assets: &Assets,
    directory: &Indexed<'_>,
    now: &str,
    machine: &MachineName,
    reply: Reply,
) -> Result<Reply, String> {
    if let Some(why) = assets.sealed() {
        return Ok(assets.sealed_reply(why));
    }
    let Reply::Holdings { scopes, next, through, basis, epoch } = reply else { return Ok(reply) };
    let basis = if basis == now { basis } else { String::new() };
    let mut kept = Vec::with_capacity(scopes.len());
    let mut pending = scopes.into_iter();
    while !pending.as_slice().is_empty() {
        let size = pending.len().min(scopes::Page::BATCH);
        let page = scopes::Page::read(assets, pending.as_slice()[..size].iter().map(|row| row.scope.as_str()))?;
        for mut held in pending.by_ref().take(size) {
            if let Some(scope) = page.get(assets, &held.scope).filter(|scope| !super::retired::whole(scope)) {
                let access = page.access(directory, machine, scope)?;
                if access.readable() {
                    held.holds.retain(|prefix| {
                        scope.descriptor.classes.iter().any(|class| class.prefix == *prefix && access.class(class))
                    });
                    let readers = readers_here(directory, machine, scope, &page.bodies);
                    held.readers.retain(|reader| readers.contains(reader));
                    held.frozen &= frozen(directory, scope, &page.bodies);
                    kept.push(held);
                    continue;
                }
            }
            assets.gone(&held.scope, machine);
        }
    }
    Ok(Reply::Holdings { scopes: kept, next, through, basis, epoch })
}
