//! A transfer contains only ordinary files and directories. It is private
//! to the operator. Links are not followed, including on the receiving side.
use super::*;
use fastctx_platform::durable_file::sync_directory;
use sha2::{Digest as _, Sha256};
use std::{
    fs::{DirBuilder, Metadata, OpenOptions},
    io::{Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Tree {
    pub files: u64,
    pub bytes: u64,
    pub digest: Digest,
}

pub(super) fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn owned(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path).with_context(|| format!("checking {}", path.display()))?;
    ensure!(
        m.is_dir() && m.mode() & 0o022 == 0 && m.uid() == fs::metadata("/proc/self")?.uid(),
        "{} must be an owned directory with no other writers",
        path.display()
    );
    Ok(())
}

pub(super) fn ensure_parent(dir: &Path) -> Result<()> {
    if !present(dir)? {
        new_dir(dir)?;
    }
    owned(dir)
}

pub(super) fn private(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path).with_context(|| format!("checking private directory {}", path.display()))?;
    ensure!(
        m.is_dir() && m.mode() & 0o077 == 0 && m.uid() == fs::metadata("/proc/self")?.uid(),
        "{} must be a private directory (0700) owned by the operator",
        path.display()
    );
    Ok(())
}

pub(super) fn unpublished(path: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(path).with_context(|| format!("creating new directory {}", path.display()))?;
    Ok(())
}

pub(super) fn new_dir(path: &Path) -> Result<()> {
    unpublished(path)?;
    sync_directory(path.parent().context("directory has no parent")?)?;
    Ok(())
}

pub(super) fn directory(path: &Path) -> Result<()> {
    if !present(path)? {
        new_dir(path)?;
    }
    private(path)
}

pub(super) fn write<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    fastctx_platform::publish(path, &serde_json::to_vec(value)?, fastctx_platform::Permissions::Private)?;
    Ok(())
}

pub(super) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let m = fs::symlink_metadata(path).with_context(|| format!("looking up {}", path.display()))?;
    ensure!(m.is_file(), "not a regular file: {}", path.display());
    let body = fastctx_platform::durable_file::read_bounded(path, m.len().min(64 << 20) as u32)?;
    serde_json::from_slice(&body).with_context(|| format!("reading {}", path.display()))
}

pub(super) fn optional<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if present(path)? { Ok(Some(read(path)?)) } else { Ok(None) }
}

pub(super) fn discard(path: &Path) -> Result<()> {
    if present(path)? {
        fs::remove_file(path)?;
        sync_directory(path.parent().context("missing directory")?)?;
    }
    Ok(())
}

pub(super) fn space(path: &Path, bytes: u64) -> Result<()> {
    let free = fastctx_platform::space::available(path)?;
    let required = bytes.saturating_add((bytes / 10).max(super::capacity::RESERVE));
    ensure!(
        free >= required,
        "not enough space on {}: need {} MiB including reserve, {} MiB available",
        path.display(),
        required >> 20,
        free >> 20
    );
    Ok(())
}

/// An atomic publication within a private directory. A replay can only
/// find the inode this operation put there, not a matching name.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub(super) struct FileId(u64, u64);

pub(super) fn file_id(path: &Path) -> Result<FileId> {
    let m = fs::symlink_metadata(path)?;
    Ok(FileId(m.dev(), m.ino()))
}

pub(super) fn place(from: &Path, to: &Path, id: FileId) -> Result<()> {
    ensure!(from != to, "source and destination coincide");
    if present(from)? {
        ensure!(
            file_id(from)? == id && !present(to)?,
            "a transfer path changed or is already occupied: {}",
            to.display()
        );
        fastctx_platform::owned_directory::move_new(from, to)?;
    }
    ensure!(file_id(to)? == id, "the transferred entry was replaced: {}", to.display());
    sync_directory(to.parent().context("missing directory")?)?;
    sync_directory(from.parent().context("missing directory")?)?;
    Ok(())
}

pub(super) fn bytes(path: &Path, group: &str) -> Result<u64> {
    scan(path, None, Mode::Estimate, group).map(|s| s.bytes)
}
pub(super) fn inspect(path: &Path) -> Result<Tree> {
    scan(path, None, Mode::Packet, "")
}
pub(super) fn copy(source: &Path, destination: &Path) -> Result<Tree> {
    scan(source, Some(destination), Mode::Packet, "")
}
pub(super) fn original(source: &Path, destination: Option<&Path>, group: &str) -> Result<Tree> {
    scan(source, destination, Mode::Original, group)
}

fn ephemeral(group: &str, path: &Path, meta: &std::fs::Metadata) -> bool {
    if group == "assisted" && path == Path::new("app-server.sock") && meta.is_symlink() {
        return true;
    }
    let path = match group {
        "home" => path,
        "assisted" => match path.strip_prefix("config") {
            Ok(inside) => inside,
            Err(_) => return false,
        },
        _ => return false,
    };
    matches!(path.to_str(), Some("tmp/arg0" | "tmp/arg0-linux" | ".tmp/arg0" | ".tmp/arg0-linux"))
        || (meta.is_symlink() && path == Path::new("debug/latest"))
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Original,
    Packet,
    Estimate,
}

/// A copy is always inside an unpublished batch. The exporter and the
/// installer settle the entire tree before publishing its journal.
fn scan(root: &Path, dest: Option<&Path>, mode: Mode, group: &str) -> Result<Tree> {
    let mut digest = Sha256::new();
    let mut result = Tree { files: 0, bytes: 0, digest: Digest([0; 32]) };
    let dev = fs::symlink_metadata(root)?.dev();
    let user = fs::metadata("/proc/self")?.uid();
    let mut pending = vec![PathBuf::new()];
    let mut buffer = vec![0; 256 * 1024];
    while let Some(path) = pending.pop() {
        let join = |base: &Path| if path.as_os_str().is_empty() { base.to_owned() } else { base.join(&path) };
        let from = join(root);
        let to = dest.map(join);
        let meta = fs::symlink_metadata(&from).with_context(|| format!("reading {}", from.display()))?;
        ensure!(meta.dev() == dev, "nested filesystem at {}", from.display());
        // Native launch shims and debug pointers are process-local and
        // commonly point outside the home. Never dereference either.
        if mode != Mode::Packet && ephemeral(group, &path, &meta) {
            continue;
        }
        if mode != Mode::Packet && meta.file_type().is_socket() {
            continue;
        }
        ensure!(
            meta.is_dir() || meta.is_file(),
            "not a regular file or directory: {}; resolve external links before transferring",
            from.display()
        );
        if mode == Mode::Packet {
            ensure!(
                meta.uid() == user && (meta.is_dir() || meta.nlink() == 1),
                "foreign owner or linked file in the transfer: {}",
                from.display()
            );
        }
        let raw = path.as_os_str().as_bytes();
        digest.update((raw.len() as u64).to_le_bytes());
        digest.update(raw);
        if meta.is_dir() {
            digest.update([0]);
            if let Some(to) = &to {
                DirBuilder::new().mode(0o700).create(to)?;
            }
            let mut names =
                fs::read_dir(&from)?.map(|entry| entry.map(|e| e.file_name())).collect::<std::io::Result<Vec<_>>>()?;
            names.sort();
            for name in names.into_iter().rev() {
                pending.push(path.join(name));
            }
            continue;
        }
        let mode_bits = 0o600 | (meta.permissions().mode() & 0o100);
        digest.update([1]);
        digest.update(mode_bits.to_le_bytes());
        digest.update(meta.len().to_le_bytes());
        result.files += 1;
        result.bytes = result.bytes.checked_add(meta.len()).context("transfer is too large")?;
        if mode == Mode::Estimate {
            continue;
        }
        let mut input = fs::open_regular(&from)?;
        let stamp = |m: &Metadata| (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec(), m.mtime(), m.mtime_nsec());
        ensure!(stamp(&input.metadata()?) == stamp(&meta), "file changed before reading: {}", from.display());
        let mut output = to
            .as_ref()
            .map(|to| fs::open_with(OpenOptions::new().create_new(true).write(true).mode(mode_bits), to))
            .transpose()?;
        let mut size = 0;
        loop {
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            digest.update(&buffer[..n]);
            if let Some(f) = &mut output {
                f.write_all(&buffer[..n])?;
            }
        }
        ensure!(
            size == meta.len() && stamp(&fs::symlink_metadata(&from)?) == stamp(&meta),
            "file changed while copying: {}",
            from.display()
        );
        if let Some(output) = output {
            output.set_modified(meta.modified()?)?;
        }
    }
    result.digest = Digest(digest.finalize().into());
    Ok(result)
}
