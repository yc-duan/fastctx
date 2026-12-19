//! A completed window small enough to hold in one batch can replace
//! its predecessor and publish its checkpoint atomically. A previous
//! interrupted build may have left a much larger generation on disk.

use super::{DELETED_AT_ONCE, HeldItem, Library, epoch};
use crate::Result;
use fastctx_storage::{Priority, rusqlite::params};

enum Publication {
    Kept,
    Stale,
    Stage(Vec<u8>, Vec<HeldItem>),
}

impl Library {
    /// Publish a producer's entire new window. As for staged generations,
    /// the caller serializes changes to this checkpoint until this returns.
    /// A stale epoch always leaves its current checkpoint untouched.
    pub fn keep_window_in(
        &self,
        name: &str,
        state: Vec<u8>,
        expected: u64,
        generation: u64,
        items: Vec<HeldItem>,
    ) -> Result<bool> {
        // Bound both the incoming and outgoing sides. The fallback writes
        // only the next generation until its own epoch check succeeds.
        let (state, items) = if items.len() <= DELETED_AT_ONCE {
            let key = name.to_owned();
            let bytes = 64 + state.len() + items.len() * 40;
            match self.database().write_now_settled_at(Priority::Normal, bytes, move |db| {
                if epoch(db, &key)? != expected {
                    return Ok(Publication::Stale);
                }
                let large: bool = db
                    .prepare_cached("SELECT EXISTS(SELECT 1 FROM checkpoint_held WHERE name=?1 LIMIT 1 OFFSET ?2)")?
                    .query_row(params![key, DELETED_AT_ONCE as i64], |row| row.get(0))?;
                if large {
                    return Ok(Publication::Stage(state, items));
                }
                db.prepare_cached("DELETE FROM checkpoint_held WHERE name=?1")?.execute([&key])?;
                super::insert_window(db, &key, generation, &items)?;
                super::set(db, &key, &state)?;
                Ok(Publication::Kept)
            })? {
                Publication::Kept => return Ok(true),
                Publication::Stale => return Ok(false),
                Publication::Stage(state, items) => (state, items),
            }
        } else {
            // An earlier epoch can reuse a generation number. Do not
            // clear even its first batch without checking the epoch.
            let key = name.to_owned();
            if self.database().read_now(move |db| epoch(db, &key))? != expected {
                return Ok(false);
            }
            (state, items)
        };

        let mut rest = items.into_iter();
        let mut fresh = true;
        loop {
            let batch = rest.by_ref().take(DELETED_AT_ONCE).collect();
            self.stage_held(name, generation, fresh, batch)?;
            if rest.len() == 0 {
                break;
            }
            fresh = false;
        }
        let kept = self.keep_checkpoint_in(name, state, expected)?;
        if kept {
            self.sweep_held(name, Some(generation))?;
        }
        Ok(kept)
    }
}
