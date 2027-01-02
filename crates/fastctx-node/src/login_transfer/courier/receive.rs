//! Each checkpoint is published after its prefix. An interrupted write
//! can leave a longer suffix; a retry truncates it only inside the private
//! staging directory. All complete trees are verified before installation.
use super::*;
use fastctx_platform::durable_file::batch::{Batch, reopen};
use std::{
    ffi::OsString,
    fs::OpenOptions,
    os::unix::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    time::{Duration, UNIX_EPOCH},
};

fn name(root: &Path, bytes: Vec<u8>) -> Result<PathBuf> {
    ensure!(
        bytes.len() <= 4096
            && !bytes.contains(&0)
            && bytes
                .split(|&b| b == b'/')
                .all(|part| !part.is_empty() && part != b".." && part != b"." && part.len() <= 255),
        "invalid transfer path"
    );
    let path = PathBuf::from(OsString::from_vec(bytes));
    ensure!(
        path.components().count() <= 192
            && path.iter().next().and_then(|s| s.to_str()).is_some_and(|s| matches!(
                s,
                "home" | "assisted" | "global" | "usage" | "archive" | "rooms" | "streams" | "originals" | "retained"
            )),
        "unexpected transfer location"
    );
    let file = root.join(&path);
    let parent = file.parent().context("no parent")?;
    ensure!(fs::canonicalize(parent)? == parent, "a transfer directory was replaced");
    files::private(parent)?;
    Ok(file)
}

fn receive(
    input: &mut impl Read,
    root: &Path,
    cursor: &mut Cursor,
    total: u64,
    count: u64,
    progress: &mut impl FnMut(&Cursor, u64) -> Result<()>,
) -> Result<()> {
    let batch = Batch::at(root)?;
    let mut mark = Checkpoint::at(cursor);
    let mut buffer = vec![0; PIECE];
    progress(cursor, total)?;
    while let Some(header) = get::<_, Option<Header>>(input)? {
        ensure!(cursor.entries < 2_000_000, "too many entries");
        let path = name(root, header.path)?;
        if let Some(length) = header.size {
            ensure!(
                cursor.offset <= length
                    && length - cursor.offset <= total - cursor.bytes
                    && cursor.files < count
                    && header.nanos < 1_000_000_000,
                "invalid incoming length or time"
            );
            let mut options = OpenOptions::new();
            options.write(true).mode(if header.executable { 0o700 } else { 0o600 });
            let mut out = if files::present(&path)? {
                let meta = fs::symlink_metadata(&path)?;
                ensure!(
                    meta.is_file()
                        && meta.nlink() == 1
                        && meta.len() >= cursor.offset
                        && meta.uid() == fs::metadata("/proc/self")?.uid(),
                    "an incomplete transfer file changed"
                );
                let file = reopen(&path)?;
                let opened = file.metadata()?;
                ensure!(
                    opened.dev() == meta.dev() && opened.ino() == meta.ino() && opened.nlink() == 1,
                    "the partial file was replaced"
                );
                file
            } else {
                ensure!(cursor.offset == 0, "missing partial file; restart the transfer");
                fs::open_with(options.create_new(true), &path)?
            };
            out.set_len(cursor.offset)?;
            if cursor.offset != 0 {
                use std::io::Seek;
                out.seek(io::SeekFrom::Start(cursor.offset))?;
            }
            while cursor.offset < length {
                let n = (length - cursor.offset).min(PIECE as u64) as usize;
                let mut expected = [0; 32];
                input.read_exact(&mut expected)?;
                input.read_exact(&mut buffer[..n])?;
                ensure!(expected == sha256(&buffer[..n]), "a transfer block did not verify");
                out.write_all(&buffer[..n])?;
                cursor.bytes += n as u64;
                cursor.offset += n as u64;
                if mark.due(cursor) {
                    batch.settle()?;
                    files::write(&root.join("incoming.json"), cursor)?;
                    progress(cursor, total)?;
                    mark = Checkpoint::at(cursor);
                }
            }
            let time = UNIX_EPOCH
                .checked_add(Duration::from_secs(header.seconds.max(0) as u64))
                .and_then(|t| t.checked_sub(Duration::from_secs(header.seconds.min(0).unsigned_abs())))
                .and_then(|t| t.checked_add(Duration::from_nanos(header.nanos as u64)))
                .context("invalid timestamp")?;
            out.set_modified(time)?;
            cursor.files += 1;
            cursor.offset = 0;
        } else {
            ensure!(cursor.offset == 0, "mismatched resume location");
            if files::present(&path)? {
                files::private(&path)?;
            } else {
                files::unpublished(&path)?;
            }
        }
        cursor.entries += 1;
        if mark.due(cursor) {
            batch.settle()?;
            files::write(&root.join("incoming.json"), cursor)?;
            progress(cursor, total)?;
            mark = Checkpoint::at(cursor);
        }
    }
    ensure!(cursor.bytes == total && cursor.files == count && cursor.offset == 0, "incomplete transfer");
    batch.settle()?;
    files::write(&root.join("incoming.json"), cursor)?;
    progress(cursor, total)
}

pub(super) fn copy(
    input: &mut impl Read,
    root: &Path,
    mut cursor: Cursor,
    total: u64,
    count: u64,
    mut progress: impl FnMut(&Cursor, u64) -> Result<()>,
) -> Result<()> {
    // Only completed writes can safely move the cursor. On a socket error
    // the next attempt uses the last durable checkpoint on disk.
    receive(input, root, &mut cursor, total, count, &mut progress)
}
