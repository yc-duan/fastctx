//! A private, unpublished Linux tree on one mount. Many thousands of
//! small files form a single publication unit. Flush that filesystem at
//! the checkpoint boundary rather than forcing each file in isolation.
use std::{
    fs::{File, OpenOptions},
    io,
    os::unix::{fs::OpenOptionsExt, io::AsRawFd},
    path::Path,
};

pub struct Batch(File);

impl Batch {
    /// Open the filesystem before the first write to observe writeback
    /// errors. New entries must stay on this mount until the checkpoint.
    pub fn at(root: &Path) -> io::Result<Self> {
        crate::roles::in_place("opening a private file batch", || {
            OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(root).map(Self)
        })
    }

    /// Complete before publishing the durable record which names the tree.
    pub fn settle(&self) -> io::Result<()> {
        crate::roles::in_place("making a private file batch durable", || {
            loop {
                // SAFETY: the file descriptor is borrowed for the entire call.
                if unsafe { libc::syncfs(self.0.as_raw_fd()) } == 0 {
                    return Ok(());
                }
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
        })
    }
}

/// A resumed private file is not opened through a link and is never
/// truncated on open. Its owner checks the inode before the first write.
pub fn reopen(path: &Path) -> io::Result<File> {
    crate::roles::in_place("opening a private partial file", || {
        OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY).open(path)
    })
}
