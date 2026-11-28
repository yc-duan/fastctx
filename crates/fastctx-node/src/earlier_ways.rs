//! The earlier way of doing a piece of work, kept for the machine whose
//! operator asks for it.
//!
//! Where a release changes how the node does something that worked, the way
//! before stays beside the new one for a release, and a file in the World's
//! directory, `earlier-ways.json`, says which pieces go the earlier way on
//! this machine. It is read once as the node starts; without it everything
//! goes the new way, and a change to it takes effect when the node starts
//! again (`fastctx service node restart`).
//!
//! ```json
//! { "jobs_in_table": ["timeline-assets", "controls/drain"], "fable_in_logins": false }
//! ```
//!
//! - `jobs_in_table` names the kinds of jobs kept in the table of jobs again
//!   rather than in memory (`fastctx_jobs::Jobs::register_unkept`), or is
//!   `"all"` for every one of them.
//! - `fable_in_logins: false` leaves the week a Claude Code login's ledger
//!   reckons out of the login's record (`crate::usage::told`): the pages
//!   fetch the login's usage and reckon it themselves, as before.

use fastctx_jobs::{Jobs, Kind, Run};
use fastctx_types::layout::WorldDir;

const FILE: &str = "earlier-ways.json";

/// What this machine's file asks to go the earlier way, as read when the
/// node started.
pub(crate) struct Ways {
    asked: Asked,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Asked {
    jobs_in_table: Kinds,
    fable_in_logins: Option<bool>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Kinds {
    Named(Vec<String>),
    /// `"all"`; any other word names nothing.
    Word(String),
}

impl Default for Kinds {
    fn default() -> Self {
        Self::Named(Vec::new())
    }
}

impl Ways {
    /// What the file asks for; nothing where there is none. One that cannot
    /// be read asks for nothing either, and the log says so.
    pub(crate) fn read(world: &WorldDir, log: &crate::log::Log) -> Self {
        let path = world.path().join(FILE);
        let asked = match fastctx_platform::disk::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                log.line(format_args!("{} is not read, and everything goes the new way: {error}", path.display()));
                Asked::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Asked::default(),
            Err(error) => {
                log.line(format_args!("{} is not read, and everything goes the new way: {error}", path.display()));
                Asked::default()
            }
        };
        if asked.fable_in_logins == Some(false) {
            log.line(format_args!("Claude Code logins' records leave out their ledger's week, as {FILE} asks"));
        }
        Self { asked }
    }

    /// Whether jobs of `kind` are kept in the table of jobs.
    fn job_in_table(&self, kind: &str) -> bool {
        match &self.asked.jobs_in_table {
            Kinds::Named(names) => names.iter().any(|name| name == kind),
            Kinds::Word(word) => word == "all",
        }
    }

    /// Whether a Claude Code login's record tells the week its ledger
    /// reckons.
    pub(crate) fn ledger_in_logins(&self) -> bool {
        self.asked.fable_in_logins != Some(false)
    }
}

/// Names what runs a kind of jobs that needs no record of having been asked
/// for: kept in memory, or in the table as before where this machine's file
/// asks for that.
pub(crate) fn register_job(node: &crate::Node, jobs: &Jobs, kind: Kind, run: Run) {
    if node.earlier.job_in_table(kind.name) {
        node.log.line(format_args!("{} jobs are kept in the table of jobs, as {FILE} asks", kind.name));
        jobs.register(kind, run);
    } else {
        jobs.register_unkept(kind, run);
    }
}
