//! The earlier way of doing a piece of work, kept for the machine whose
//! operator asks for it.
//!
//! Where a release changes how the node does something that worked, the way
//! before stays beside the new one for a release, and a file in the World's
//! directory, `earlier-ways.json`, says which pieces go the earlier way on
//! this machine. It is read as the node starts; without it everything goes
//! the new way.
//!
//! ```json
//! { "jobs_in_table": ["timeline-assets", "controls/drain"] }
//! ```
//!
//! `jobs_in_table` names the kinds of jobs kept in the table of jobs again
//! rather than in memory (`fastctx_jobs::Jobs::register_unkept`), or is
//! `"all"` for every one of them.

use fastctx_jobs::{Jobs, Kind, Run};
use fastctx_types::layout::WorldDir;

const FILE: &str = "earlier-ways.json";

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Asked {
    jobs_in_table: Kinds,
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

/// What the file asks for; nothing where there is none. One that cannot be
/// read asks for nothing either, and the log says so.
fn asked(world: &WorldDir, log: &crate::log::Log) -> Asked {
    let path = world.path().join(FILE);
    match fastctx_platform::disk::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            log.line(format_args!("{} is not read, and everything goes the new way: {error}", path.display()));
            Asked::default()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Asked::default(),
        Err(error) => {
            log.line(format_args!("{} is not read, and everything goes the new way: {error}", path.display()));
            Asked::default()
        }
    }
}

/// Names what runs a kind of jobs that needs no record of having been asked
/// for: kept in memory, or in the table as before where this machine's file
/// asks for that.
pub(crate) fn register_job(node: &crate::Node, jobs: &Jobs, kind: Kind, run: Run) {
    let in_table = match asked(&node.world, &node.log).jobs_in_table {
        Kinds::Named(names) => names.iter().any(|name| name == kind.name),
        Kinds::Word(word) => word == "all",
    };
    if in_table {
        node.log.line(format_args!("{} jobs are kept in the table of jobs, as {FILE} asks", kind.name));
        jobs.register(kind, run);
    } else {
        jobs.register_unkept(kind, run);
    }
}
