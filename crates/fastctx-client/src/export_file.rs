//! Private staging beside a user-selected destination. Never replace
//! another file, including one created while a long export is in flight.

use std::io;
use std::path::Path;
use tempfile::NamedTempFile;

pub(crate) fn directory(path: &Path) -> io::Result<&Path> {
    if path.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    Ok(path.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or_else(|| Path::new(".")))
}

pub(crate) fn publish(file: NamedTempFile, path: &Path) -> io::Result<()> {
    file.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}
