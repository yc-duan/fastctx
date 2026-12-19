//! Find completion debts by directory. The marker and list change together.
//! During the first scan a completed job may leave a stale list entry,
//! so a listing always checks the marker of the current incarnation.

use std::io;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct Debts {
    pub paths: Vec<PathBuf>,
    pub errors: Vec<(PathBuf, io::Error)>,
}

/// Return every readable debt even when another record needs recovery.
/// Do not certify an incomplete migration.
pub(crate) fn discover(directory: &Path) -> io::Result<Debts> {
    let mut debts = Debts::default();
    if !fastctx_platform::disk::exists(directory)? {
        return Ok(debts);
    }
    let listed = super::owed_listed(directory)?;
    let complete = listed.is_some();
    let paths = match listed {
        Some(paths) => paths,
        None => crate::retention::entries(directory)?,
    };
    for path in paths {
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        match super::exists(&path.with_extension("owed")) {
            Ok(true) => debts.paths.push(path),
            Ok(false) => {}
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && matches!(fastctx_platform::disk::exists(&path), Ok(false)) => {}
            Err(error) => debts.errors.push((path, error)),
        }
    }
    if !complete
        && debts.errors.is_empty()
        && let Err(error) = super::complete_owed(directory, &debts.paths)
    {
        debts.errors.push((directory.to_path_buf(), error));
    }
    Ok(debts)
}

pub(crate) fn paths(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let debts = discover(directory)?;
    match debts.errors.into_iter().next() {
        Some((_, error)) => Err(error),
        None => Ok(debts.paths),
    }
}
