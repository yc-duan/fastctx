//! Read new registrations and unfinished jobs between full inventories.
//! The durable open list covers jobs started before the current process.

use super::{Homes, OPEN, SINCE, home_of, key_of, open_jobs, write_job};
use crate::{Node, job_index};
use fastctx_types::run::JobRecord;
use fastctx_types::{Address, ResidentId};
use jiff::{SignedDuration, Timestamp};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Cursor {
    position: Option<u64>,
    held: HashMap<String, i64>,
}

impl Cursor {
    pub(super) fn look(&mut self, node: &Arc<Node>) -> Result<bool, String> {
        let Some(kept) = node.assets.as_ref() else { return Ok(false) };
        let library = &kept.library;
        let held = library.conversation_holdings().map_err(|error| error.to_string())?;
        let through = job_index::through(&node.world);
        let open = open_jobs(library)?;
        let mut pass = Pass {
            open: &open,
            seen: HashSet::new(),
            homes: Homes::default(),
            writing: false,
            remaining: BTreeMap::new(),
            failed: None,
        };
        let failed = |error: io::Error| error.to_string();
        let additions =
            self.position.map(|at| job_index::additions(&node.world, at)).transpose().map_err(failed)?.flatten();
        let affected = if let Some(records) = additions {
            for job in records {
                pass.visit(node, job);
            }
            Some(self.renewed(node, &held).map_err(failed)?)
        } else {
            None
        };
        if affected.as_ref().is_none_or(|dirs| !dirs.is_empty()) {
            let day = Timestamp::now() - SignedDuration::from_hours(24);
            let from = library
                .checkpoint(SINCE)
                .map_err(|e| e.to_string())?
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .and_then(|text| text.parse::<Timestamp>().ok())
                .unwrap_or(day);
            for job in job_index::ended_since(&node.world, from.min(day), affected.as_deref()).map_err(failed)? {
                pass.visit(node, job);
            }
        }
        for (key, path) in &open {
            if pass.seen.contains(key) {
                continue;
            }
            match fastctx_hands::run::record::read(path) {
                Ok(job) => pass.visit(node, Ok((job, path.clone()))),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    pass.remaining.insert(key.clone(), path.clone());
                    pass.failed.get_or_insert_with(|| error.to_string());
                }
            }
        }
        if pass.remaining != open {
            let bytes = serde_json::to_vec(&pass.remaining).map_err(|error| error.to_string())?;
            library.keep_checkpoint(OPEN, bytes).map_err(|error| error.to_string())?;
        }
        if let Some(error) = pass.failed {
            return Err(error);
        }
        // A registration made during this pass is visible to the next one,
        // even if it finished before we updated the open list.
        self.held = held;
        self.position = Some(through);
        Ok(pass.writing)
    }

    /// An unrelated conversation opening or changing devices should not
    /// force a new scan of every completed job on this machine.
    fn renewed(&self, node: &Node, held: &HashMap<String, i64>) -> io::Result<Vec<PathBuf>> {
        let mut paths = HashSet::new();
        let names = node.names();
        for (scope, period) in held {
            if self.held.get(scope) == Some(period) {
                continue;
            }
            let Some(resident) = scope.rsplit('/').next().and_then(|id| ResidentId::try_from(id).ok()) else {
                continue;
            };
            let room = node.world.conversation(&resident);
            if !node.residents.knows(&resident) && !fastctx_platform::disk::exists(room.path())? {
                continue;
            }
            let address = Address { machine: names.me.clone(), resident };
            paths.extend(node.world.job_directories(&names, &address)?);
            for old in crate::retention::entries(&room.path().join("legacy"))? {
                paths.insert(old.join("jobs"));
            }
        }
        Ok(paths.into_iter().collect())
    }
}

struct Pass<'a> {
    open: &'a BTreeMap<String, PathBuf>,
    seen: HashSet<String>,
    homes: Homes,
    writing: bool,
    remaining: BTreeMap<String, PathBuf>,
    failed: Option<String>,
}

impl Pass<'_> {
    fn visit(&mut self, node: &Arc<Node>, record: io::Result<(JobRecord, PathBuf)>) {
        let (job, path) = match record {
            Ok(pair) => pair,
            Err(error) => {
                self.failed.get_or_insert_with(|| error.to_string());
                return;
            }
        };
        let key = key_of(&job);
        if !self.seen.insert(key.clone()) {
            return;
        }
        let Some(home) = home_of(node, &job) else {
            if self.open.contains_key(&key) {
                self.remaining.insert(key, path);
            }
            return;
        };
        match write_job(node, &home, &job, &mut self.homes) {
            Ok(true) => return,
            Ok(false) => {}
            Err(error) => {
                self.failed.get_or_insert(format!("{}: {error}", job.id));
            }
        }
        self.writing = true;
        self.remaining.insert(key, path);
    }
}
