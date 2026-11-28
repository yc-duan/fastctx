//! How many pages a connection read from its database's files, the
//! database's and its log's: those its own cache did not hold. Set beside
//! what its commits wrote and what content was made, they tell how much
//! reading one change costs.

use rusqlite::{Connection, ffi};

/// The pages `connection` read from its files since this was last asked of
/// it.
pub(crate) fn read_from_file(connection: &Connection) -> u64 {
    let (mut current, mut highest) = (0, 0);
    // SAFETY: the handle is of this open connection, held by this thread
    // for as long as the call takes; the status is only read and reset.
    let status = unsafe {
        ffi::sqlite3_db_status(connection.handle(), ffi::SQLITE_DBSTATUS_CACHE_MISS, &mut current, &mut highest, 1)
    };
    if status == ffi::SQLITE_OK { u64::try_from(current).unwrap_or(0) } else { 0 }
}
