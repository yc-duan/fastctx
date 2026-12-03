//! The hub's side of a device that sends again, epoch after epoch, the very
//! records the hub refused (§6.5). Such a device asks for the stream's next
//! epoch where its last one began, the frame there refused, as the epoch
//! before refused a frame of the same records at the same place. A device
//! that never gives up a refused record does so for good, and every epoch
//! opened for it lengthens the stream's succession, which every holder of
//! the stream is given whole. A frame's digest is of its records alone,
//! whatever its epoch, so the same records refused twice are known as such.

use super::Library;
use super::scopes::held;
use crate::Result;
use fastctx_storage::rusqlite::{OptionalExtension, params};

impl Library {
    /// Why the hub refused what opening `stream`'s next epoch at `next`
    /// would send again: the last epoch begins at `next` and its frame there
    /// was refused, and the epoch before it refused a frame of the same
    /// records there too. None otherwise, a first refusal among them: the
    /// epoch after one may carry something else.
    pub fn refused_again(&self, scope: &str, stream: &str, next: u64) -> Result<Option<String>> {
        let (scope, stream) = (scope.to_string(), stream.to_string());
        Ok(self.database().read_now(move |db| {
            let Some((scope_id, _, _)) = held(db, &scope)? else { return Ok(None) };
            let Some(stream_id) = db
                .prepare_cached("SELECT id FROM streams WHERE scope = ?1 AND name = ?2")?
                .query_row(params![scope_id, stream], |row| row.get::<_, i64>(0))
                .optional()?
            else {
                return Ok(None);
            };
            let last: Option<(i64, i64, Option<i64>)> = db
                .prepare_cached(
                    "SELECT epoch, start, predecessor FROM hub_epochs WHERE stream = ?1 ORDER BY epoch DESC LIMIT 1",
                )?
                .query_row([stream_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .optional()?;
            let Some((epoch, start, Some(before))) = last else { return Ok(None) };
            if start as u64 != next {
                return Ok(None);
            }
            let refused = |epoch: i64| -> fastctx_storage::Result<Option<(Vec<u8>, String)>> {
                Ok(db
                    .prepare_cached(
                        "SELECT digest, why FROM refused_frames WHERE stream = ?1 AND epoch = ?2 AND first = ?3",
                    )?
                    .query_row(params![stream_id, epoch, start], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()?)
            };
            let Some((digest, why)) = refused(epoch)? else { return Ok(None) };
            Ok(refused(before)?.filter(|(earlier, _)| *earlier == digest).map(|_| why))
        })?)
    }
}
