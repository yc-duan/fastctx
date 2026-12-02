//! The pauses' ledger as a tool that runs while the node does not reads it:
//! from the node's database file itself, read only, as nothing of the node
//! is open in that tool's process (`not_moved_sealed`).

use fastctx_storage::rusqlite::{Connection, OpenFlags, OptionalExtension};
use fastctx_types::ResidentId;
use fastctx_types::layout::WorldDir;
use std::io;

/// Whether the ledger of the stopped node of `world` keeps `resident`
/// sealed. A world with no database, or none of these rows yet, keeps none.
pub(super) fn sealed(world: &WorldDir, resident: &ResidentId) -> io::Result<bool> {
    let path = world.path().join("node.sqlite3");
    if !fastctx_platform::disk::exists(&path)? {
        return Ok(false);
    }
    let connection = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(io::Error::other)?;
    let scope = super::ledger::scope(world);
    let conversation = scope.path().file_name().and_then(|name| name.to_str()).unwrap_or("@node").to_string();
    let found = connection
        .query_row(
            "SELECT 1 FROM conversation_records WHERE conversation=?1 AND family=?2 AND identity=?3",
            (conversation.as_str(), super::ledger::SEALS, resident.as_str()),
            |_| Ok(()),
        )
        .optional();
    match found {
        Ok(found) => Ok(found.is_some()),
        Err(error) if error.to_string().contains("no such table") => Ok(false),
        Err(error) => Err(io::Error::other(error)),
    }
}
