//! Keep the exact file that occupied a name at removal. An editor may save
//! between scanning a folder and deleting a working copy.

use fastctx_platform::{disk, owned_directory};
use std::io;
use std::path::Path;

/// Inspect a detached file before releasing it. If inspection or preservation
/// fails, restore without overwriting a newer save, or report the surviving path.
pub(crate) fn remove<T>(path: &Path, inspect: impl FnOnce(&Path) -> io::Result<T>) -> io::Result<Option<T>> {
    match disk::symlink_metadata(path) {
        Ok(m) if m.is_file() && !owned_directory::is_link(&m) => {}
        Ok(_) => return Err(io::Error::other(format!("{} is not a regular file", path.display()))),
        Err(error) if missing(&error) => return Ok(None),
        Err(error) => return Err(error),
    }
    let parent =
        path.with_file_name(format!(".fastctx-{}-{}.tmp", std::process::id(), jiff::Timestamp::now().as_nanosecond()));
    disk::create_dir(&parent)?;
    let moved = parent.join(path.file_name().expect("a regular file has a name"));
    if let Err(error) = disk::rename(path, &moved) {
        let _ = disk::remove_dir(&parent);
        return if missing(&error) { Ok(None) } else { Err(error) };
    }
    let result = (|| {
        let m = disk::symlink_metadata(&moved)?;
        if !m.is_file() || owned_directory::is_link(&m) {
            return Err(io::Error::other("a working copy changed type during removal"));
        }
        let saved = inspect(&moved)?;
        if let Err(error) = disk::remove_file(&moved)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        Ok(saved)
    })();
    if let Err(error) = result {
        if disk::hard_link(&moved, path).is_err() || disk::remove_file(&moved).is_err() {
            return Err(io::Error::new(error.kind(), format!("{error}; the file remains at {}", moved.display())));
        }
        let _ = disk::remove_dir(parent);
        return Err(error);
    }
    let _ = disk::remove_dir(parent);
    result.map(Some)
}

fn missing(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}
