//! The hub's side of a device that sends again, epoch after epoch, the very
//! records the hub refused (§6.5). Such a device asks for the stream's next
//! epoch where its last one began, the frame there refused, as an earlier
//! epoch of its own refused a frame of the same records at the same place.
//! A device that never gives up a refused record does so for good, and every
//! epoch opened for it lengthens the stream's succession, which every holder
//! of the stream is given whole. A frame's digest is of its records alone,
//! whatever its epoch, so the same records refused twice are known as such.

use super::Library;
use super::scopes::held;
use crate::Result;
use fastctx_storage::rusqlite::{OptionalExtension, params};

/// How many epochs back the earlier refusal is looked for, past epochs begun
/// where the last one did that refused nothing (an answer lost, the epoch
/// asked for again).
const BACK: usize = 16;

/// An epoch as the hub signed it: where it begins, the epoch before it and
/// the key of the device that orders it.
type Signed = (i64, Option<i64>, Vec<u8>);

impl Library {
    /// Why the hub refused what opening `stream`'s next epoch at `next` for
    /// the device whose key is `key` would send again: the device's last
    /// epoch begins at `next` and its frame there was refused, and an
    /// earlier epoch of the device's refused a frame of the same records
    /// there, with only epochs of the device begun at `next` that refused
    /// nothing between them. None otherwise: after a first refusal, or one
    /// of another device's, the epoch asked for may carry something else.
    pub fn refused_again(&self, scope: &str, stream: &str, next: u64, key: &[u8; 32]) -> Result<Option<String>> {
        let (scope, stream, key) = (scope.to_string(), stream.to_string(), key.to_vec());
        Ok(self.database().read_now(move |db| {
            let Some((scope_id, _, _)) = held(db, &scope)? else { return Ok(None) };
            let Some(stream_id) = db
                .prepare_cached("SELECT id FROM streams WHERE scope = ?1 AND name = ?2")?
                .query_row(params![scope_id, stream], |row| row.get::<_, i64>(0))
                .optional()?
            else {
                return Ok(None);
            };
            let last: Option<i64> = db
                .prepare_cached("SELECT MAX(epoch) FROM hub_epochs WHERE stream = ?1")?
                .query_row([stream_id], |row| row.get(0))?;
            let signed = |epoch: i64| -> fastctx_storage::Result<Option<Signed>> {
                Ok(db
                    .prepare_cached("SELECT start, predecessor, key FROM hub_epochs WHERE stream = ?1 AND epoch = ?2")?
                    .query_row(params![stream_id, epoch], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                    .optional()?)
            };
            let refused = |epoch: i64| -> fastctx_storage::Result<Option<(Vec<u8>, String)>> {
                Ok(db
                    .prepare_cached(
                        "SELECT digest, why FROM refused_frames WHERE stream = ?1 AND epoch = ?2 AND first = ?3",
                    )?
                    .query_row(params![stream_id, epoch, next as i64], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()?)
            };
            let Some(last) = last else { return Ok(None) };
            let Some((start, mut before, orderer)) = signed(last)? else { return Ok(None) };
            if start as u64 != next || orderer != key {
                return Ok(None);
            }
            let Some((digest, why)) = refused(last)? else { return Ok(None) };
            for _ in 0..BACK {
                let Some(epoch) = before else { return Ok(None) };
                let Some((start, predecessor, orderer)) = signed(epoch)? else { return Ok(None) };
                if orderer != key {
                    return Ok(None);
                }
                if let Some((earlier, _)) = refused(epoch)? {
                    return Ok((earlier == digest).then_some(why));
                }
                if start as u64 != next {
                    return Ok(None);
                }
                before = predecessor;
            }
            Ok(None)
        })?)
    }
}
