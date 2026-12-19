//! A small group of immutable descriptors, assembled outside the database
//! reader. Active holdings and the directory are rechecked on each pass.

use super::{Assets, Row, Scope, Streams, decode};
use crate::assets::bodies::Snapshot;
use fastctx_net::directory_index::Indexed;
use fastctx_types::{MachineName, assets::Readers};
use std::collections::HashMap;

pub(crate) struct Page {
    rows: HashMap<String, Scope>,
    pub bodies: Snapshot,
}

impl Page {
    /// Use bounded groups even for a page containing many uninteresting
    /// scopes. A slow signature check never occupies a database reader.
    pub(crate) const BATCH: usize = 128;

    pub(crate) fn read<'a>(assets: &Assets, keys: impl Iterator<Item = &'a str>) -> Result<Self, String> {
        let keys = serde_json::to_string(&keys.collect::<Vec<_>>()).map_err(|error| error.to_string())?;
        let raw: Vec<(String, Row)> = assets
            .control
            .read_now(move |db| {
                let mut query = db.prepare_cached(
                    "SELECT key, owner, descriptor, word, source FROM asset_scopes
                 WHERE key IN (SELECT value FROM json_each(?1))",
                )?;
                let rows = query
                    .query_map([keys], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))))?;
                Ok(rows.collect::<Result<_, _>>()?)
            })
            .map_err(|error| error.to_string())?;
        let mut rows = HashMap::with_capacity(raw.len());
        for (key, row) in raw {
            if !assets.was_deleted(&key) {
                rows.insert(key, decode(assets, row)?);
            }
        }
        let bodies = Snapshot::read(
            &assets.bodies,
            rows.values()
                .filter_map(|scope| match &scope.descriptor.readers {
                    Readers::Body { body, .. } => Some(body.as_str()),
                    _ => None,
                })
                .collect(),
        )
        .map_err(|error| error.to_string())?;
        Ok(Self { rows, bodies })
    }

    pub(crate) fn get(&self, assets: &Assets, key: &str) -> Option<&Scope> {
        self.rows.get(key).filter(|_| !assets.was_deleted(key))
    }

    pub(crate) fn access<'a>(
        &self,
        directory: &Indexed<'a>,
        machine: &'a MachineName,
        scope: &'a Scope,
    ) -> Result<Streams<'a>, String> {
        Streams::in_page(directory, machine, scope, &self.bodies)
            .map_err(|error| format!("who may hold {} cannot be told now: {error}", scope.descriptor.scope))
    }
}
