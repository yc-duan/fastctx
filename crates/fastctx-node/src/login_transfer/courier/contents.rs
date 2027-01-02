//! The receiver never supplies a server-side path. Enumerate only the
//! packet components named in the signed manifest, in stable byte order.
use super::*;
use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};

pub(super) fn send(
    output: &mut impl Write,
    root: &Path,
    manifest: &Manifest,
    first: Cursor,
    mut progress: impl FnMut(&Cursor, u64) -> Result<()>,
) -> Result<()> {
    let total = manifest.trees.values().map(|t| t.bytes).sum();
    let mut pending: Vec<_> = manifest.trees.keys().rev().map(PathBuf::from).collect();
    let mut cursor = Cursor::default();
    let mut mark = Checkpoint::at(&first);
    let mut buffer = vec![0u8; PIECE];
    while let Some(path) = pending.pop() {
        let file = root.join(&path);
        let meta = fs::symlink_metadata(&file)?;
        ensure!(meta.is_file() || meta.is_dir(), "a transfer item was replaced");
        if meta.is_dir() {
            let mut names =
                fs::read_dir(&file)?.map(|entry| entry.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()?;
            names.sort();
            for name in names.into_iter().rev() {
                pending.push(path.join(name));
            }
        }
        if cursor.entries < first.entries {
            if meta.is_file() {
                cursor.files += 1;
                cursor.bytes = cursor.bytes.checked_add(meta.len()).context("invalid transfer size")?;
            }
            cursor.entries += 1;
            continue;
        }
        if cursor.entries == first.entries {
            ensure!(
                first.offset <= if meta.is_file() { meta.len() } else { 0 }
                    && cursor.files == first.files
                    && cursor.bytes.checked_add(first.offset) == Some(first.bytes),
                "inconsistent incoming checkpoint"
            );
            cursor.offset = first.offset;
            cursor.bytes = first.bytes;
            progress(&cursor, total)?;
        }
        let header = Header {
            path: path.as_os_str().as_bytes().to_vec(),
            size: meta.is_file().then_some(meta.len()),
            executable: meta.mode() & 0o100 != 0,
            seconds: meta.mtime(),
            nanos: meta.mtime_nsec() as u32,
        };
        put(output, &Some(header))?;
        if meta.is_file() {
            let mut input = fs::open_regular(&file)?;
            let opened = input.metadata()?;
            ensure!(
                opened.dev() == meta.dev()
                    && opened.ino() == meta.ino()
                    && opened.len() == meta.len()
                    && opened.nlink() == 1,
                "the packet changed while it was open"
            );
            if cursor.offset > 0 {
                use std::io::Seek;
                input.seek(io::SeekFrom::Start(cursor.offset))?;
            }
            while cursor.offset < meta.len() {
                let size = (meta.len() - cursor.offset).min(PIECE as u64) as usize;
                input.read_exact(&mut buffer[..size])?;
                output.write_all(&sha256(&buffer[..size]))?;
                output.write_all(&buffer[..size])?;
                cursor.offset += size as u64;
                cursor.bytes += size as u64;
                if mark.due(&cursor) {
                    progress(&cursor, total)?;
                    mark = Checkpoint::at(&cursor);
                }
            }
            cursor.files += 1;
            cursor.offset = 0;
        }
        cursor.entries += 1;
        if mark.due(&cursor) {
            progress(&cursor, total)?;
            mark = Checkpoint::at(&cursor);
        }
    }
    ensure!(
        cursor.entries >= first.entries
            && cursor.bytes == total
            && (cursor.entries != first.entries
                || (cursor.files == first.files && cursor.bytes == first.bytes && first.offset == 0)),
        "the receiver has requested a different packet"
    );
    progress(&cursor, total)?;
    Ok(())
}
