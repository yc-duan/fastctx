//! A legacy file is reclaimable only after its publisher has independently
//! read and verified the original. Historical frames stay intact. A current
//! reference in another scope, a local publisher, an outstanding write or
//! an active reader always wins over a release.

use super::items::{Applying, IS};
use super::objects::{TOMBSTONE, now};
use super::{Collected, ConversationAttachment, Kind as _, KindRecord, Library};
use crate::{ObjectRef, Result, State};
use fastctx_storage::{
    Priority,
    rusqlite::{Connection, params},
};

pub(super) fn replaced(
    db: &Connection,
    at: Applying,
    record: &KindRecord,
    old: &ObjectRef,
    local: i64,
) -> fastctx_storage::Result<()> {
    if record.kind != ConversationAttachment::KIND {
        return Ok(());
    }
    let State::Is { body, objects } = &record.record.state else { return Ok(()) };
    if !objects.is_empty() {
        return Ok(());
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else { return Ok(()) };
    if value["verified_original"] != true || value["size"] != old.size {
        return Ok(());
    }
    let digest: String = old.hash.iter().map(|b| format!("{b:02x}")).collect();
    if value["sha256"] != digest {
        return Ok(());
    }
    db.prepare_cached(
        "INSERT OR REPLACE INTO verified_originals (hash,stream,holding,item,local)
        SELECT ?1,?2,?3,?4,?5 WHERE EXISTS (SELECT 1 FROM objects WHERE hash=?1 AND state=1)",
    )?
    .execute(params![&old.hash[..], at.stream, at.holding, &record.record.item, local])?;
    Ok(())
}

type Candidate = (Vec<u8>, i64, u64);

fn mark(db: &Connection, device: &[u8; 32]) -> fastctx_storage::Result<Vec<Candidate>> {
    // Releasing or rebuilding a holding invalidates its authorizations.
    db.prepare_cached("DELETE FROM verified_originals AS v WHERE NOT EXISTS
        (SELECT 1 FROM items i WHERE i.stream=v.stream AND i.item=v.item AND i.holding=v.holding AND i.local=v.local AND i.state=?1)
        OR NOT EXISTS (SELECT 1 FROM objects o WHERE o.hash=v.hash AND o.state=1)")?.execute([IS])?;
    let mut candidates = db.prepare_cached(
        "SELECT DISTINCT v.hash,o.life,o.size FROM verified_originals v JOIN objects o ON o.hash=v.hash
         WHERE o.state=1 AND o.unreferenced IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM object_refs r WHERE r.hash=v.hash AND r.count>0)
           AND NOT EXISTS (SELECT 1 FROM object_holds h WHERE h.hash=v.hash)
           AND NOT EXISTS (SELECT 1 FROM parked_objects p WHERE p.hash=v.hash)
           AND NOT EXISTS (SELECT 1 FROM refused_objects x WHERE x.hash=v.hash)
           AND NOT EXISTS (SELECT 1 FROM leases l WHERE l.hash=v.hash AND l.expires>=?1)
           AND NOT EXISTS (SELECT 1 FROM frame_objects f WHERE f.hash=v.hash AND NOT EXISTS
                (SELECT 1 FROM verified_originals q WHERE q.hash=f.hash AND q.stream=f.stream AND q.holding=f.holding))
         LIMIT 128",
    )?;
    let mut doomed = Vec::new();
    let rows = candidates
        .query_map([now()], |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)))?;
    for row in rows {
        let (hash, life, size) = row?;
        let mut references = db.prepare_cached(
            "SELECT DISTINCT s.id,s.name,v.holding FROM verified_originals v
             JOIN streams s ON s.id=v.stream WHERE v.hash=?1",
        )?;
        let mut refs = references.query([&hash])?;
        let mut safe = true;
        while let Some(r) = refs.next()? {
            let stream = r.get(0)?;
            let holding = r.get(2)?;
            let publisher = super::device::orderer(db, stream, holding)?;
            if r.get::<_, String>(1)? != ConversationAttachment::STREAM || publisher.is_none_or(|id| id == *device) {
                safe = false;
                break;
            }
        }
        if !safe {
            // No replica can claim bytes that this device may still owe.
            // Retire the hint so it cannot starve a later bounded batch.
            db.prepare_cached("DELETE FROM verified_originals WHERE hash=?1")?.execute([&hash])?;
        } else {
            db.prepare_cached("UPDATE objects SET state=?1 WHERE hash=?2 AND life=?3 AND state=1")?
                .execute(params![TOMBSTONE, hash, life])?;
            doomed.push((hash, life, size as u64));
        }
    }
    Ok(doomed)
}

impl Library {
    /// Reclaim superseded automatic copies on a device, never on a hub.
    pub fn release_legacy_files(&self, device: [u8; 32]) -> Result<Collected> {
        if self.0.hub
            || !self.database().read_background_now(|db| {
                Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM verified_originals)", [], |row| row.get::<_, bool>(0))?)
            })?
        {
            return Ok(Collected::default());
        }
        let doomed = self.database().write_now_at(Priority::Background, 4096, move |db| mark(db, &device))?;
        let mut result = Collected::default();
        for (hash, life, size) in doomed {
            let hash = hash.try_into().map_err(|_| crate::Error::Invalid("malformed attachment digest".into()))?;
            self.delete_life(&hash, life, size)?;
            result.objects += 1;
            result.bytes += size;
        }
        Ok(result)
    }
}
