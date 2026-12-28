//! The prompt and subagent files on disk, and what was written into each:
//! the text each file was last written with or taken in as, kept under the
//! folder's state — the baseline the next change is found against, never a
//! guess.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// The most a prompt or subagent file is read at; one larger is not taken.
const READ_MOST: u64 = 4 * 1024 * 1024;

/// What a file holds as found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Found {
    Absent,
    Text(String),
    /// Not UTF-8 text, or too large to be a prompt: said, never taken.
    Unread(String),
}

impl Found {
    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Found::Text(text) => Some(text),
            _ => None,
        }
    }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> io::Result<T> + Send + 'static) -> Result<T, String> {
    fastctx_platform::task::blocking(move || work().map_err(|error| error.to_string())).await
}

/// What a folder's files were written as, by file name.
pub(super) struct State {
    file: PathBuf,
}

impl State {
    pub(super) fn at(dir: PathBuf) -> Self {
        Self { file: dir.join("written.json") }
    }

    pub(super) async fn load(&self) -> Result<BTreeMap<String, String>, String> {
        let file = self.file.clone();
        blocking(move || match fastctx_platform::disk::read(&file) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(error) => Err(error),
        })
        .await
    }

    pub(super) async fn save(&self, written: &BTreeMap<String, String>) -> Result<(), String> {
        let (file, bytes) = (self.file.clone(), serde_json::to_vec(written).map_err(|error| error.to_string())?);
        blocking(move || {
            if let Some(dir) = file.parent() {
                fastctx_platform::ensure_private_dir(dir)?;
            }
            // Command completion also checks folders with no edits. The
            // baseline need not be replaced and synced on every pass.
            fastctx_platform::publish_changed(&file, &bytes, fastctx_platform::Permissions::Private).map(drop)
        })
        .await
    }
}

/// The file at `path` as it is now.
pub(super) async fn read(path: &Path) -> Result<Found, String> {
    let path = path.to_path_buf();
    blocking(move || found(&path)).await
}

fn found(path: &Path) -> io::Result<Found> {
    let metadata = match fastctx_platform::disk::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Found::Absent),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() {
        return Ok(Found::Unread("not a plain file".into()));
    }
    if metadata.len() > READ_MOST {
        return Ok(Found::Unread(format!("{} bytes; at most {READ_MOST} are read", metadata.len())));
    }
    let bytes = fastctx_platform::disk::read(path)?;
    Ok(match String::from_utf8(bytes) {
        Ok(text) => Found::Text(text),
        Err(_) => Found::Unread("not UTF-8 text".into()),
    })
}

/// The Markdown files of the folder `dir` that may be subagents' and how
/// each is found, by file name; none where the folder is not there.
pub(super) async fn listing(dir: &Path) -> Result<Option<BTreeMap<String, Found>>, String> {
    let dir = dir.to_path_buf();
    blocking(move || {
        let entries = match fastctx_platform::disk::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut files = BTreeMap::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || !name.ends_with(".md") {
                continue;
            }
            files.insert(name, found(&entry.path())?);
        }
        Ok(Some(files))
    })
    .await
}

/// Brings `path` to `text`, none taking the file away, over what it held as
/// `before` (none for no file): what another program saved there meanwhile,
/// other than `before`, is kept before releasing it where the
/// platform can tell (`fastctx_platform::publish_noted`).
pub(super) async fn bring(
    world: &fastctx_types::layout::WorldDir,
    path: &Path,
    text: Option<&str>,
    before: Option<&str>,
) -> Result<Option<std::path::PathBuf>, String> {
    let world = world.clone();
    let (path, text, before) = (path.to_path_buf(), text.map(str::to_string), before.map(str::to_string));
    blocking(move || {
        let Some(text) = text else {
            return crate::replicas::displaced::remove(&path, |moved| match found(moved)? {
                Found::Text(now) if Some(&now) == before.as_ref() => Ok(None),
                Found::Text(now) => {
                    crate::replicas::intake::keep_aside(&world, "profile", &path, now.as_bytes()).map(Some)
                }
                Found::Absent | Found::Unread(_) => Err(io::Error::other("the file could not be read for removal")),
            })
            .map(Option::flatten);
        };
        if let Some(dir) = path.parent() {
            fastctx_platform::disk::create_dir_all(dir)?;
        }
        let noted =
            fastctx_platform::publish_noted(&path, text.as_bytes(), fastctx_platform::Permissions::KeepExisting)?;
        let Some(displaced) = noted.displaced else { return Ok(None) };
        let bytes = fastctx_platform::disk::read(&displaced)?;
        let kept = if Some(bytes.as_slice()) != before.as_deref().map(str::as_bytes) && bytes != text.as_bytes() {
            Some(crate::replicas::intake::keep_aside(&world, "profile", &path, &bytes)?)
        } else {
            None
        };
        fastctx_platform::disk::remove_file(&displaced)?;
        Ok(kept)
    })
    .await
}
