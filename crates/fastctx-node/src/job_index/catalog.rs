//! A job is published before its supervisor starts. Once it ends it
//! cannot become active again. A new use of its path is a new registration.

use jiff::Timestamp;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type File = Arc<Path>;

#[derive(Clone)]
pub(super) struct Candidate {
    pub path: File,
    generation: u64,
}

struct Entry {
    generation: u64,
    ended: Option<Timestamp>,
}

#[derive(Default)]
pub(super) struct Catalog {
    pub ready: bool,
    pub through: u64,
    expired_through: u64,
    known: HashMap<File, Entry>,
    active: BTreeSet<File>,
    ended: BTreeSet<(Timestamp, File)>,
    launched: BTreeMap<u64, File>,
}

impl Catalog {
    pub fn seed(&mut self, path: PathBuf, ended: Option<Timestamp>) {
        if self.known.contains_key(&*path) {
            return;
        }
        let path: File = path.into();
        self.known.insert(path.clone(), Entry { generation: 0, ended });
        if let Some(at) = ended {
            self.ended.insert((at, path));
        } else {
            self.active.insert(path);
        }
    }

    pub fn register(&mut self, path: &Path) {
        self.remove(path);
        let path: File = path.into();
        self.through += 1;
        self.known.insert(path.clone(), Entry { generation: self.through, ended: None });
        self.active.insert(path.clone());
        self.launched.insert(self.through, path);
    }

    fn remove(&mut self, path: &Path) {
        let Some((file, entry)) = self.known.remove_entry(path) else { return };
        self.launched.remove(&entry.generation);
        match entry.ended {
            Some(at) => self.ended.remove(&(at, file)),
            None => self.active.remove(path),
        };
    }

    pub fn expire(&mut self, before: Timestamp) {
        while let Some((at, path)) = self.ended.first() {
            if *at >= before {
                break;
            }
            self.expired_through = self.expired_through.max(self.known[path].generation);
            self.remove(&path.clone());
        }
    }

    pub fn observe(&mut self, candidate: &Candidate, ended: Option<Timestamp>) {
        let Some(entry) = self.known.get_mut(&candidate.path) else { return };
        if entry.generation != candidate.generation {
            return;
        }
        let Some(at) = ended else {
            self.remove(&candidate.path);
            return;
        };
        if entry.ended.is_none() {
            entry.ended = Some(at);
            self.active.remove(&candidate.path);
            self.ended.insert((at, candidate.path.clone()));
        }
    }

    fn pick(&self, file: &File) -> Candidate {
        Candidate { path: file.clone(), generation: self.known[file].generation }
    }

    pub fn live(&self, directories: Option<&[PathBuf]>) -> Vec<Candidate> {
        self.active
            .iter()
            .filter(|path| directories.is_none_or(|dirs| dirs.iter().any(|dir| path.parent() == Some(dir.as_path()))))
            .map(|path| self.pick(path))
            .collect()
    }

    pub fn additions(&self, after: u64) -> Option<Vec<Candidate>> {
        (after >= self.expired_through)
            .then(|| self.launched.range((after + 1)..).map(|(_, file)| self.pick(file)).collect())
    }
}
