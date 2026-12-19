//! Background replicas need authored text, including long messages. The
//! signed stream still names every object so an explicit read can fetch it.

use super::{ConversationArtifact, ConversationAttachment, JobOutput, Kind, OVERSIZED, Timeline};
use crate::record::ObjectRef;
use fastctx_storage::rusqlite::{Connection, params};

pub(super) fn consider(
    db: &Connection,
    scope: i64,
    key: &str,
    kind: u16,
    body: &[u8],
    object: &ObjectRef,
    priority: i64,
) -> fastctx_storage::Result<()> {
    let role = match kind {
        ConversationAttachment::KIND | ConversationArtifact::KIND | JobOutput::KIND => return Ok(()),
        Timeline::KIND if reading(body) => "reading",
        Timeline::KIND => return Ok(()),
        _ => "record",
    };
    db.prepare_cached(
        "INSERT INTO wanted (hash, size, role, priority, hint) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(hash) DO UPDATE SET role = 'reading' WHERE excluded.role = 'reading' AND wanted.role != excluded.role",
    )?
    .execute(params![&object.hash[..], object.size as i64, role, priority, key])?;
    db.prepare_cached("INSERT OR IGNORE INTO wanted_in (scope, hash) VALUES (?1, ?2)")?
        .execute(params![scope, &object.hash[..]])?;
    Ok(())
}

fn reading(body: &[u8]) -> bool {
    body.strip_prefix(&[OVERSIZED])
        .and_then(|json| serde_json::from_slice::<serde_json::Value>(json).ok())
        .is_some_and(|info| info["reading"] == true)
}

/// An object can disappear after a successful fetch removed its demand.
/// Only current, authored timeline items can restore the reading role.
pub(super) fn restore(db: &Connection, object: ObjectRef) -> fastctx_storage::Result<()> {
    let hash = &object.hash[..];
    let mut statement = db.prepare_cached(
        "SELECT i.body FROM object_refs r
         JOIN scopes s ON s.id = r.scope AND s.holding = r.holding
         JOIN streams n ON n.id = r.stream AND n.name = ?2
         JOIN items i ON i.stream = r.stream AND i.holding = r.holding
         WHERE r.hash = ?1 AND r.count > 0 AND i.state = ?3 AND i.kind = ?4 AND i.objects = ?5",
    )?;
    let mut rows = statement.query(params![
        hash,
        Timeline::STREAM,
        super::items::IS,
        Timeline::KIND,
        crate::record::pack(&[object])
    ])?;
    let mut role = "lost";
    while let Some(row) = rows.next()? {
        if reading(&row.get::<_, Vec<u8>>(0)?) {
            role = "reading";
            break;
        }
    }
    db.prepare_cached(
        "INSERT INTO wanted (hash, size, role, priority, hint) VALUES (?1, ?2, ?3, 0, NULL)
         ON CONFLICT(hash) DO UPDATE SET role = 'reading' WHERE excluded.role = 'reading' AND wanted.role != excluded.role",
    )?
    .execute(params![hash, object.size as i64, role])?;
    db.prepare_cached(
        "INSERT OR IGNORE INTO wanted_in (scope, hash)
         SELECT r.scope, r.hash FROM object_refs r JOIN scopes s ON s.id = r.scope AND s.holding = r.holding
         WHERE r.hash = ?1 AND r.count > 0
         UNION
         SELECT t.scope, f.hash FROM frame_objects f JOIN streams t ON t.id = f.stream
         JOIN scopes s ON s.id = t.scope AND s.holding = f.holding
         WHERE f.hash = ?1",
    )?
    .execute(params![hash])?;
    Ok(())
}
