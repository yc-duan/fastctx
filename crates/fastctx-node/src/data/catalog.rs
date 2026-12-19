//! One inventory shares the locations of session files across all residents.
//! A destructive operation still does a fresh, strict lookup of its one target.

use fastctx_platform::{disk, disk_usage::Unread, owned_directory};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Locations = HashMap<String, Vec<Arc<Path>>>;

#[derive(Default)]
pub(super) struct Catalog {
    pub unread: Option<Unread>,
    locations: HashMap<PathBuf, Locations>,
}

impl Catalog {
    pub fn inventory() -> Self {
        Self { unread: Some(Unread::default()), ..Self::default() }
    }

    /// A missing file may simply have gone between listing and inspection.
    /// Report other errors without hiding unrelated conversations.
    pub fn checked<T>(&mut self, path: &Path, result: io::Result<T>) -> io::Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(error) => {
                let Some(unread) = &mut self.unread else { return Err(error) };
                if error.kind() != io::ErrorKind::NotFound {
                    unread.entries += 1;
                    unread.first.get_or_insert_with(|| format!("{}: {error}", path.display()));
                }
                Ok(None)
            }
        }
    }

    pub fn entries(&mut self, path: &Path) -> io::Result<Vec<PathBuf>> {
        if self.unread.is_none() {
            return super::paths::entries(path);
        }
        let Some(items) = self.checked(path, disk::read_dir(path))? else { return Ok(Vec::new()) };
        let mut all = Vec::new();
        for item in items {
            if let Some(item) = self.checked(path, item)? {
                all.push(item.path());
            }
        }
        Ok(all)
    }

    /// A transcript and its side directory have the same session ID.
    /// Index only those names, never the contents of a transcript.
    pub fn projects(&mut self, root: &Path, session: &str) -> io::Result<Vec<PathBuf>> {
        if self.unread.is_none() {
            return super::paths::entries(root);
        }
        if !self.locations.contains_key(root) {
            let mut index = Locations::new();
            for project in self.entries(root)? {
                let Some(meta) = self.checked(&project, disk::symlink_metadata(&project))? else { continue };
                if !meta.is_dir() || owned_directory::is_link(&meta) {
                    continue;
                }
                let parent = Arc::<Path>::from(project);
                for child in self.entries(&parent)? {
                    let Some(name) = child.file_name().and_then(|s| s.to_str()) else { continue };
                    let lower = name.to_ascii_lowercase();
                    let id = lower.strip_suffix(".jsonl").unwrap_or(&lower);
                    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                        continue;
                    }
                    let rows = index.entry(id.to_owned()).or_default();
                    if rows.last() != Some(&parent) {
                        rows.push(parent.clone());
                    }
                }
            }
            self.locations.insert(root.to_owned(), index);
        }
        Ok(self.locations[root]
            .get(&session.to_ascii_lowercase())
            .into_iter()
            .flatten()
            .map(|p| p.to_path_buf())
            .collect())
    }
}
