//! The readable part of a local conversation replica. Releasing it
//! preserves the holding period, the conversation directory, attachment
//! receipts and the documents ordered by the hub.

use super::{Dropped, HeldScope, Library};
use fastctx_storage::{
    Priority,
    rusqlite::{Connection, params},
};

/// These streams still follow the directory when history is on demand.
pub fn essential(stream: &str) -> bool {
    matches!(stream, "meta" | "attachments") || super::hub_orders(stream)
}

/// Logical bytes held for one conversation. A window can contain only
/// indexed rows, with no frames at all. A shared object is counted once
/// within a conversation and need not free disk space on release.
#[derive(Clone, Copy, Debug, Default)]
pub struct Size {
    pub records: u64,
    pub objects: u64,
    pub timeline: bool,
}

impl Size {
    pub fn bytes(self) -> u64 {
        self.records + self.objects
    }
}

fn cached(db: &Connection, scope: i64, holding: i64) -> fastctx_storage::Result<Vec<(i64, String)>> {
    let mut statement = db.prepare_cached(
        "SELECT id, name FROM streams s WHERE scope=?1 AND
          (EXISTS (SELECT 1 FROM items i WHERE i.stream=s.id AND i.holding=?2)
           OR EXISTS (SELECT 1 FROM frames f WHERE f.stream=s.id AND f.holding=?2)
           OR EXISTS (SELECT 1 FROM coverage c WHERE c.stream=s.id AND c.holding=?2))",
    )?;
    let rows =
        statement.query_map(params![scope, holding], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
    let mut result = Vec::new();
    for row in rows {
        let (id, name) = row?;
        if !essential(&name) {
            result.push((id, name));
        }
    }
    Ok(result)
}

impl Library {
    pub fn history_size(&self, held: &HeldScope) -> crate::Result<Size> {
        let (scope, holding) = (held.key.clone(), held.holding);
        Ok(self.database().read_now(move |db| {
            let Some((id, _, Some(current))) = super::scopes::held(db, &scope)? else {
                return Ok(Size::default());
            };
            let mut size = Size::default();
            if current != holding {
                return Ok(size);
            }
            let mut objects = std::collections::BTreeSet::<Vec<u8>>::new();
            for (stream, name) in cached(db, id, holding)? {
                let bytes = db
                    .prepare_cached(
                        "SELECT COALESCE(SUM(length(header)+length(signature)+length(body)),0) FROM frames
                       WHERE stream=?1 AND holding=?2",
                    )?
                    .query_row(params![stream, holding], |r| r.get::<_, i64>(0))?;
                let indexed = db
                    .prepare_cached(
                        "SELECT COALESCE(SUM(COALESCE(length(body),0)+COALESCE(length(objects),0)),0) FROM items
                       WHERE stream=?1 AND holding=?2",
                    )?
                    .query_row(params![stream, holding], |r| r.get::<_, i64>(0))?;
                size.records += bytes.max(0) as u64 + indexed.max(0) as u64;
                size.timeline |= name == "timeline" && indexed > 0;
                let mut refs = db.prepare_cached(
                    "SELECT hash,size FROM objects WHERE +state=1 AND hash IN (
                      SELECT hash FROM object_refs WHERE scope=?3 AND holding=?2 AND stream=?1 AND count>0
                      UNION SELECT hash FROM frame_objects WHERE stream=?1 AND holding=?2)",
                )?;
                let rows = refs
                    .query_map(params![stream, holding, id], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?)))?;
                for row in rows {
                    let (hash, bytes) = row?;
                    if objects.insert(hash) {
                        size.objects += bytes.max(0) as u64;
                    }
                }
            }
            Ok(size)
        })?)
    }

    /// Recheck the holding and every local protection in the same
    /// transaction that releases the cached streams.
    pub fn release_history(&self, held: &HeldScope, device: &[u8; 32]) -> crate::Result<Dropped> {
        let (scope, holding, device) = (held.key.clone(), held.holding, *device);
        let result = self.database().write_now_at(Priority::Background, 1 << 20, move |db| {
            if !super::scopes::conversation(&scope) {
                return Ok(Dropped::Kept("not a conversation".into()));
            }
            if let Some(why) = super::copies::kept_why(db, &scope, holding, &device)? {
                return Ok(Dropped::Kept(why));
            }
            let Some((id, _, Some(_))) = super::scopes::held(db, &scope)? else {
                return Ok(Dropped::Kept("its holding ended".into()));
            };
            for (stream, _) in cached(db, id, holding)? {
                super::letgo::discard_cached(db, id, holding, stream)?;
            }
            Ok(Dropped::Gone)
        })?;
        if result == Dropped::Gone {
            self.wrote();
        }
        Ok(result)
    }
}
