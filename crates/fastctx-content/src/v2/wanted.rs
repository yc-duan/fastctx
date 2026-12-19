//! Select one authorized scope per missing object. A shared digest can
//! have multiple sources even though its bytes are stored just once.

use super::{Library, device::orderer};
use crate::{Result, error::invalid};
use fastctx_storage::rusqlite::{Connection, params};

const ELIGIBLE: &str = "n.name NOT IN ('attachments','output','artifacts')
    AND (n.name != 'timeline' OR w.role = 'reading')
    AND (n.name IN ('plan','history','goals','sentinels','meta')
         OR s.key NOT IN (SELECT value FROM json_each(?4)))";

/// Called only for a hash wanted through more than one eligible scope.
/// Reuse the selection predicate, including the holding and pause checks.
fn preferred_scope(
    db: &Connection,
    hub: &str,
    hash: &[u8; 32],
    at_most: i64,
    paused: &str,
    prefer: &mut impl FnMut(&str, &str, Option<[u8; 32]>) -> bool,
) -> fastctx_storage::Result<Option<String>> {
    let sql = format!(
        "WITH candidates(stream, holding) AS (
             SELECT stream, holding FROM object_refs WHERE hash = ?2 AND count > 0
             UNION SELECT stream, holding FROM frame_objects WHERE hash = ?2
         )
         SELECT s.key, s.holding, n.id, n.name FROM candidates c
         JOIN streams n ON n.id = c.stream
         JOIN scopes s ON s.id = n.scope AND s.holding = c.holding
         JOIN wanted_in i ON i.scope = s.id AND i.hash = ?2
         JOIN wanted w ON w.hash = i.hash
         WHERE s.hub = ?1 AND w.size <= ?3 AND {ELIGIBLE}
         ORDER BY s.key, n.id"
    );
    let mut statement = db.prepare_cached(&sql)?;
    let mut rows = statement.query(params![hub, &hash[..], at_most, paused])?;
    while let Some(row) = rows.next()? {
        let scope: String = row.get(0)?;
        let name: String = row.get(3)?;
        if prefer(&scope, &name, orderer(db, row.get(2)?, row.get(1)?)?) {
            return Ok(Some(scope));
        }
    }
    Ok(None)
}

impl Library {
    /// A device's background demand within its object and history selection.
    pub fn wanted_where(
        &self,
        hub: &str,
        limit: usize,
        skipped: &[[u8; 32]],
        at_most: u64,
        but: &[String],
    ) -> Result<Vec<(String, crate::record::ObjectRef)>> {
        self.wanted_preferring(hub, limit, skipped, at_most, but, |_, _, _| true)
    }

    /// Prefer a reachable source for shared objects. The callback reads
    /// only an in-memory directory snapshot, never the library or network.
    pub fn wanted_preferring(
        &self,
        hub: &str,
        limit: usize,
        skipped: &[[u8; 32]],
        at_most: u64,
        but: &[String],
        mut prefer: impl FnMut(&str, &str, Option<[u8; 32]>) -> bool,
    ) -> Result<Vec<(String, crate::record::ObjectRef)>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let hub = hub.to_string();
        let but = serde_json::to_string(but).map_err(|error| invalid(error.to_string()))?;
        let at_most = i64::try_from(at_most).unwrap_or(i64::MAX);
        let skipped: std::collections::HashSet<[u8; 32]> = skipped.iter().copied().collect();
        let enough = limit.saturating_add(skipped.len()).min(i64::MAX as usize);
        Ok(self.database().read_now(move |db| {
            let sql = format!(
                "SELECT w.hash, w.size, MIN(s.key), COUNT(*) FROM scopes s
                 JOIN wanted_in i ON i.scope = s.id
                 JOIN wanted w ON w.hash = i.hash
                 WHERE s.hub = ?1 AND s.holding IS NOT NULL
                   AND (EXISTS (SELECT 1 FROM object_refs r JOIN streams n ON n.id = r.stream
                                WHERE r.hash = i.hash AND r.scope = s.id AND r.holding = s.holding
                                  AND r.count > 0 AND {ELIGIBLE})
                        OR EXISTS (SELECT 1 FROM frame_objects f JOIN streams n ON n.id = f.stream
                                   WHERE f.hash = i.hash AND n.scope = s.id AND f.holding = s.holding
                                     AND {ELIGIBLE}))
                   AND NOT EXISTS (SELECT 1 FROM objects o WHERE o.hash = i.hash AND +o.state = 1)
                   AND w.size <= ?3
                 GROUP BY w.hash ORDER BY MAX(w.priority) DESC, w.hash LIMIT ?2"
            );
            let mut statement = db.prepare_cached(&sql)?;
            let rows = statement.query_map(params![hub, enough as i64, at_most, but], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?, row.get::<_, i64>(3)?))
            })?;
            let mut wanted = Vec::new();
            for row in rows {
                let (hash, size, mut scope, count) = row?;
                let hash: [u8; 32] = hash.try_into().map_err(|_| invalid("a malformed hash"))?;
                if skipped.contains(&hash) {
                    continue;
                }
                if count > 1 {
                    scope = preferred_scope(db, &hub, &hash, at_most, &but, &mut prefer)?.unwrap_or(scope);
                }
                wanted.push((scope, crate::record::ObjectRef { hash, size: size as u64 }));
                if wanted.len() == limit {
                    break;
                }
            }
            Ok(wanted)
        })?)
    }
}
