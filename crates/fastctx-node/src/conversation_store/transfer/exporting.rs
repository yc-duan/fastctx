//! Offline export uses the node's exclusive ownership lock, so the database
//! snapshot and the files copied by the operator describe one stopped node.
use super::{bundle, directory};
use fastctx_storage::rusqlite::{Connection, OpenFlags, OptionalExtension};
use fastctx_types::layout::WorldDir;
use std::{
    io,
    path::{Path, PathBuf},
};

/// Writes the conversation's records into its directory as a bundle; says
/// where, and the fingerprint the machine that takes it names it by.
pub(crate) fn export(root: &Path, conversation: &str) -> io::Result<(PathBuf, String)> {
    let root = std::path::absolute(root)?;
    let world = WorldDir::under(&root);
    let _owner = fastctx_platform::FileLock::try_acquire(&world.node_lock())?.ok_or_else(|| {
        io::Error::new(io::ErrorKind::WouldBlock, "stop the source node before exporting a conversation")
    })?;
    let directory = directory(world.path(), conversation).map_err(io::Error::other)?;
    export_locked(&world, conversation, directory.path(), &_owner, None)
}

/// The caller owns the node lock across an entire login. Its snapshots
/// stay outside the source rooms so a cancelled move leaves no import.
pub(crate) fn export_locked(
    world: &WorldDir,
    conversation: &str,
    output: &Path,
    _owner: &fastctx_platform::FileLock,
    limit: Option<u64>,
) -> io::Result<(PathBuf, String)> {
    crate::risk::not_moved_sealed(world, conversation)?;
    if !world.kept()?.iter().any(|kept| kept.name == conversation) {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the conversation is not kept on this node"));
    }
    let export = || -> fastctx_storage::Result<(PathBuf, String)> {
        let source = Connection::open_with_flags(world.path().join("node.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        super::super::check(&source, conversation)?;
        let complete = source
            .query_row("SELECT value FROM node_record_state WHERE name='legacy-discovery-complete'", [], |row| {
                row.get::<_, bool>(0)
            })
            .optional()?
            .unwrap_or(false);
        if !complete {
            return Err(fastctx_storage::Error::new(
                "legacy discovery is not complete; let the source node finish migration before stopping it",
            ));
        }
        for table in [
            "migration_files",
            "migration_row_proofs",
            "migration_content_keys",
            "session_sources",
            "session_migration_state",
        ] {
            let pending: bool = source.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE conversation=?1)"),
                [conversation],
                |row| row.get(0),
            )?;
            if pending {
                return Err(fastctx_storage::Error::new(format!(
                    "conversation migration proofs remain in {table}; let source maintenance finish first"
                )));
            }
        }
        let pending: bool = source.query_row(
            "SELECT EXISTS(SELECT 1 FROM node_conversation_transfers WHERE name=?1 AND rejected=0)",
            [conversation],
            |row| row.get(0),
        )?;
        if pending {
            return Err(fastctx_storage::Error::new("the conversation is still being imported"));
        }
        let machine = crate::machine::names(world).map_err(|error| fastctx_storage::Error::new(error.to_string()))?;
        let manifest = bundle::write(&source, output, conversation, machine.name.as_str(), limit)?;
        Ok((output.join(bundle::FILE), bundle::fingerprint(&manifest)?))
    };
    export().map_err(io::Error::other)
}

#[cfg(target_os = "linux")]
pub(crate) fn snapshot(world: &WorldDir, _owner: &fastctx_platform::FileLock) -> fastctx_storage::Result<Connection> {
    let db = Connection::open_with_flags(world.path().join("node.sqlite3"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
    Ok(db)
}

#[cfg(target_os = "linux")]
pub(crate) fn check_arrival(
    db: &Connection,
    dir: &Path,
    conversation: &str,
    expected: &str,
) -> fastctx_storage::Result<()> {
    super::super::check(db, conversation)?;
    let tables = super::schema::tables(db)?;
    for table in &tables {
        let sql = format!("SELECT EXISTS(SELECT 1 FROM {} WHERE conversation=?1)", super::schema::quote(&table.name));
        if db.query_row(&sql, [conversation], |r| r.get::<_, bool>(0))? {
            return Err(bundle::invalid(format!("{} already has data for {conversation}", table.name)));
        }
    }
    let source = Connection::open_with_flags(dir.join(bundle::FILE), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
    let manifest = bundle::manifest(&source, conversation, &tables)?;
    if bundle::fingerprint(&manifest)? != expected {
        return Err(bundle::invalid("record bundle identity mismatch"));
    }
    for proof in &manifest.tables {
        bundle::verify(&source, conversation, proof)?;
    }
    Ok(())
}
