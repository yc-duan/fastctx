//! Read a stream listing at one database snapshot. The cursor belongs to
//! the current holding, while the hub's sequencing epochs span holdings.

use super::Library;
use crate::{Result, error::invalid};
use fastctx_storage::rusqlite::{OptionalExtension, params};

/// Current sequence and lineage for one stream in a scope listing.
pub struct StreamInfo {
    pub name: String,
    pub next: u64,
    pub epoch: u64,
    pub remade: u64,
}

impl Library {
    /// List all heads with their latest epochs, including streams which
    /// have no cursor in the current holding.
    pub fn stream_directory(&self, scope: &str) -> Result<Vec<StreamInfo>> {
        let scope = scope.to_owned();
        Ok(self.database().read_now(move |db| {
            let mut query = db.prepare_cached(
                "SELECT s.name, COALESCE(c.sequence + 1, 0), COALESCE(e.epoch, 0),
                        COALESCE(m.remade, 0),
                        e.epoch IS NULL OR (length(e.key)=32 AND length(e.device)=32 AND length(e.follows)=32)
                 FROM scopes a JOIN streams s ON s.scope = a.id
                 LEFT JOIN cursors c ON c.stream = s.id AND c.holding = a.holding
                 LEFT JOIN stream_changes m ON m.stream = s.id
                 LEFT JOIN hub_epochs e ON e.stream = s.id AND e.epoch = (
                    SELECT MAX(h.epoch) FROM hub_epochs h WHERE h.stream = s.id)
                 WHERE a.key = ?1 AND a.holding IS NOT NULL ORDER BY s.name",
            )?;
            let mut rows = query.query([scope])?;
            let mut streams = Vec::new();
            while let Some(row) = rows.next()? {
                if !row.get::<_, bool>(4)? {
                    return Err(invalid("a malformed epoch"));
                }
                streams.push(StreamInfo {
                    name: row.get(0)?,
                    next: row.get::<_, i64>(1)? as u64,
                    epoch: row.get::<_, i64>(2)? as u64,
                    remade: row.get::<_, i64>(3)? as u64,
                });
            }
            Ok(streams)
        })?)
    }

    /// Next sequence of one stream in its current holding. Distinguish a
    /// missing stream from an existing stream that has no frames yet.
    pub fn stream_next(&self, scope: &str, stream: &str) -> Result<Option<u64>> {
        let (scope, stream) = (scope.to_owned(), stream.to_owned());
        Ok(self.database().read_now(move |db| {
            Ok(db
                .prepare_cached(
                    "SELECT COALESCE(c.sequence + 1, 0)
                 FROM scopes a JOIN streams s ON s.scope = a.id
                 LEFT JOIN cursors c ON c.stream = s.id AND c.holding = a.holding
                 WHERE a.key = ?1 AND s.name = ?2 AND a.holding IS NOT NULL",
                )?
                .query_row(params![scope, stream], |row| Ok(row.get::<_, i64>(0)? as u64))
                .optional()?)
        })?)
    }

    /// Sequence and chain head from the same cursor, if it exists.
    pub fn stream_cursor(&self, scope: &str, stream: &str) -> Result<Option<(u64, [u8; 32])>> {
        let (scope, stream) = (scope.to_owned(), stream.to_owned());
        Ok(self.database().read_now(move |db| {
            let row = db
                .prepare_cached(
                    "SELECT c.sequence, c.head
                 FROM scopes a JOIN streams s ON s.scope = a.id
                 JOIN cursors c ON c.stream = s.id AND c.holding = a.holding
                 WHERE a.key = ?1 AND s.name = ?2",
                )?
                .query_row(params![scope, stream], |row| {
                    Ok((row.get::<_, i64>(0)? as u64, row.get::<_, Option<Vec<u8>>>(1)?))
                })
                .optional()?;
            row.map(|(sequence, head)| {
                let head = head.unwrap_or_default().try_into().map_err(|_| invalid("a malformed cursor"))?;
                Ok((sequence, head))
            })
            .transpose()
        })?)
    }

    /// Has this stream arrived in a live scope whose initial pull completed?
    pub fn has_pulled_stream(&self, scope: &str, stream: &str) -> Result<bool> {
        let (scope, stream) = (scope.to_owned(), stream.to_owned());
        Ok(self.database().read_now(move |db| {
            Ok(db
                .prepare_cached(
                    "SELECT 1 FROM scopes a JOIN streams s ON s.scope = a.id
                 WHERE a.key = ?1 AND s.name = ?2 AND a.state = 'live'
                   AND a.holding IS NOT NULL AND a.pulled = a.holding",
                )?
                .query_row(params![scope, stream], |_| Ok(()))
                .optional()?
                .is_some())
        })?)
    }
}
