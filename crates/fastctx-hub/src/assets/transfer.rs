//! A device-held stream is handed over at a checkpoint signed by the old
//! writer and countersigned only after the recipient has the complete data.
//! No transcript or object upload to the hub is required.
use super::{
    Assets,
    scopes::{self, Scope},
    serve,
};
use crate::{Hub, account_records::residence::Permit};
use fastctx_content::v2::{self, Cutoff, EpochKind, Successor};
use fastctx_net::{
    directory_index::Indexed,
    sign::{Domain, PublicKey, Signature},
};
use fastctx_types::{
    MachineName,
    assets::{self as wire, Bytes, Holders, Readers},
};
use std::sync::Arc;

fn proof(bytes: &Bytes) -> Result<Signature, String> {
    <[u8; 64]>::try_from(bytes.0.as_slice())
        .map(Signature::from_bytes)
        .map_err(|_| "invalid checkpoint signature".into())
}

pub(super) fn checkpoint(
    assets: &Assets,
    directory: &Indexed<'_>,
    kept: &Scope,
    key: &PublicKey,
    machine: &MachineName,
    stream: &str,
    given: &wire::Release,
) -> Result<v2::Signed, String> {
    let scope = &kept.descriptor.scope;
    if !wire::of_conversation(scope)
        || assets.sync_version() < wire::DIRECT
        || v2::hub_orders(stream)
        || stream.starts_with("sentinel-runs/")
        || kept.descriptor.class(stream).is_none()
    {
        return Err("a received checkpoint requires a device-held conversation stream".into());
    }
    let library = scopes::library(assets, kept)?;
    let (epoch, predecessor) =
        library.last_epoch(scope, stream).map_err(|e| e.to_string())?.ok_or("no signed predecessor epoch")?;
    let prior = PublicKey::from_bytes(predecessor);
    let source = directory.by_key(&prior).ok_or("the source is no longer registered")?;
    let target = directory.by_key(key).ok_or("the destination is not registered")?;
    let device = *key.as_bytes();
    if source.managed
        || target.managed
        || source.home.is_none()
        || source.home != target.home
        || target.name != *directory.canonical(machine)
        || given.to != target.name.as_str()
        || given.to_key.0 != device
        || given.epoch != epoch
        || given.next > i64::MAX as u64
    {
        return Err("the checkpoint is for a different device, owner or epoch".into());
    }
    let head = given.head.array().ok_or("invalid checkpoint head")?;
    let release = v2::Release {
        hub: assets.id.clone(),
        scope: scope.clone(),
        stream: stream.to_owned(),
        epoch,
        to: given.to.clone(),
        to_key: device,
        next: given.next,
        head,
    };
    let statement = release.statement();
    prior
        .verify(Domain::StreamDeparture, &statement, &proof(&given.signature)?)
        .map_err(|_| "the original writer did not release this checkpoint")?;
    key.verify(Domain::StreamArrival, &statement, &proof(given.accepted.as_ref().ok_or("missing acceptance")?)?)
        .map_err(|_| "the destination has not confirmed this checkpoint")?;
    let bounds = library.last_epoch_bounds(scope, stream).map_err(|e| e.to_string())?.ok_or("missing predecessor")?;
    if bounds.epoch != epoch
        || bounds.key != predecessor
        || given.next < bounds.start
        || (given.next == bounds.start && head != bounds.follows)
    {
        return Err("the predecessor or its starting checkpoint changed".into());
    }
    let successor = Successor { device, key: device, kind: EpochKind::Source };
    let (descriptor, _) = library
        .handover_from(
            scope,
            stream,
            successor,
            Cutoff { next: given.next, head },
            Some(epoch),
            serve::kinds(),
            assets.signer(),
        )
        .map_err(|e| e.to_string())?;
    witness(assets, kept, stream, &descriptor)?;
    Ok(descriptor)
}

fn witness(assets: &Assets, kept: &Scope, stream: &str, descriptor: &v2::Signed) -> Result<(), String> {
    let scope = &kept.descriptor.scope;
    let opened = v2::EpochFact::decode(&descriptor.fact)?.epoch;
    assets
        .witness_facts(&kept.owner, scope, stream, std::slice::from_ref(descriptor), &[])
        .map_err(|e| e.to_string())?;
    assets.opened_epoch(&kept.owner, scope, stream, opened, &descriptor.fact).map_err(|e| e.to_string())?;
    assets.changed(kept.owner.clone(), scope);
    Ok(())
}

/// Assign an existing guest room to the receiving computer. This gives it
/// no access to other records and does not turn on ActFor. It receives no
/// data from the hub; an ordinary read still needs the normal holding gate.
pub(crate) fn guest(hub: &Arc<Hub>, permit: &Permit, streams: &[(String, wire::Release)]) -> Result<(), String> {
    let (ticket, room) = (&permit.ticket, &permit.room);
    let assets = &hub.assets;
    let seal = assets.seal_held();
    if seal.is_some() {
        return Err("the hub is sealed".into());
    }
    let store = hub.store();
    let directory = store.indexed();
    ticket.check(&store.hub.id, &store.book.directory)?;
    let Some(kept) = scopes::scope(assets, &room.scope)? else {
        return if streams.is_empty() && !assets.was_deleted(&room.scope) {
            Ok(())
        } else {
            Err("the original conversation scope is unavailable".into())
        };
    };
    let from = scopes::machine_now(&directory, &ticket.source.name).ok_or("unknown source")?;
    let to = scopes::machine_now(&directory, &ticket.target.name).ok_or("unknown destination")?;
    if !matches!(&kept.descriptor.readers,Readers::Conversation{openers,born_on:None} if openers.as_slice()==std::slice::from_ref(&room.account))
        || kept.descriptor.born.get(&format!("account:{}", room.account))
            != Some(&room.opened.as_millisecond().to_string())
        || !kept.source.as_ref().is_some_and(|s| s == &from || s == &to)
    {
        return Err("the guest scope does not belong to this handoff".into());
    }
    let library = scopes::library(assets, &kept)?;
    for (name, release) in streams {
        if !kept.descriptor.class(name).is_some_and(|c| c.holders == Holders::Readers) || v2::hub_orders(name) {
            return Err("the login does not hold this class of records".into());
        }
        let (_, writer) =
            library.last_epoch(&room.scope, name).map_err(|e| e.to_string())?.ok_or("missing guest stream")?;
        if writer == *ticket.target.key.as_bytes() {
            let (epochs, _) = library.succession(&room.scope, name).map_err(|e| e.to_string())?;
            let prior = epochs.last().ok_or("missing epoch")?;
            let fact = v2::EpochFact::decode(&prior.fact)?;
            if fact.predecessor != Some(release.epoch)
                || fact.start != release.next
                || Some(fact.follows) != release.head.array()
            {
                return Err("the receiving epoch is not this handoff".into());
            }
            witness(assets, &kept, name, prior)?;
        } else if writer == *ticket.source.key.as_bytes() {
            checkpoint(assets, &directory, &kept, &ticket.target.key, &ticket.target.name, name, release)?;
        } else {
            return Err("the guest stream is ordered elsewhere".into());
        }
    }
    if kept.source.as_ref() == Some(&to) {
        return Ok(());
    }
    let scope = room.scope.clone();
    let before = kept.fact.fact.0.clone();
    let update = hub.clone();
    let ticket = ticket.clone();
    let changed = assets
        .control
        .write_now(512 + before.len(), move |db| {
            let state = update.catalog.for_publication();
            ticket.check(&state.hub.id, &state.book.directory).map_err(fastctx_storage::Error::new)?;
            let n = db.execute(
                "UPDATE asset_scopes SET source=?1 WHERE key=?2 AND source=?3 AND descriptor=?4",
                (&to, &scope, &from, &before),
            )?;
            Ok(n == 1)
        })
        .map_err(|e| e.to_string())?;
    if !changed {
        return Err("the guest source changed during handoff".into());
    }
    assets.changed(kept.owner, &room.scope);
    Ok(())
}
