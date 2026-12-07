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
//! - `reconcilers: "off"` (earlier `owners`) starts no reconciler of conversations (`crate::reconciler`):
//!   nothing looks for work that waits with no one to do it.
//! - `shadow: "off"` has the reconcilers hold no conversation's state against its
//!   records (`crate::reconciler::shadow`).
//! - `wait_for_disk` names the records whose commits wait for the disk
//!   again, `"job_facts"` (the facts of jobs whose owner lives here),
//!   `"own_calls"` (what a conversation's own adapter tells of its calls),
//!   `"call_records"` (the scratch places and the action a `run` call
//!   records before it answers), `"receipts"` (each record of a host's
//!   confirmation that it took an answer, rather than all at once) and
//!   `"tool_times"` (a conversation's `now` written again as each of its
//!   tools runs, rather than only as the first does), or is `"all"`.
//! - `remake_tasks: false` has a task that serves as long as the process
//!   runs end on a fault rather than be made again
//!   (`fastctx_platform::lasting`).
//! - `vital_start: "earlier"` keeps the process up where the task that
//!   starts its work stopped on a fault, rather than end it for its service
//!   to start it anew (`crate::start_faults`).
//! - `passes_in_table: true` makes the passes over everything of a sort
//!   jobs in the table of jobs again, each asking a row (`crate::passes`).
//! - `delivery: "earlier"` keeps the user's words as before: after a build of
//!   their conversation's timeline that is under way.
//! - `waits: "earlier"` waits as before where this release set a limit: an
//!   uploader's next piece, bash's check of a script, PowerShell's list of a
//!   package and the end of a turn an archive stopped wait as long as they
//!   take.
//! - `plan_read: "earlier"` reads a conversation's plan with its management
//!   gate held while the hub is asked, as before (`crate::plan`).
//! - `profile_held: true` brings a Codex thread's configuration up to date
//!   with its conversation's gate held while its hubs are waited for, as
//!   before (`crate::profile::session`).
//! - `goal_view_held: true` reads a conversation's goal from its hub with
//!   the conversation's action and place gates held, as before
//!   (`crate::goals::watching`).
//! - `usage_days: "earlier"` reads every past day of a usage ledger from its
//!   file once in each life of the node, as before, and keeps no index of
//!   them beside it (`crate::usage::day_index`).
//! - `reconciler_ledger: "off"` (earlier `owner_ledger`) keeps no ledger of what each conversation has
//!   under way where it is done (`crate::reconciler::doing`): the reconcilers' laws
//!   read the jobs alone, and nothing is told as stuck.
//! - `reconciler_continues: "earlier"` (earlier `owner_continues`) has a long control's end ask for what
//!   waited for it itself, as before, rather than leave it to the owner
//!   (`crate::reconciler::continue_after`).
//! - `collect_held` has the answer of a World tool hold its conversation's
//!   management gate alone and bring every part of its context up to date,
//!   its hubs waited for (`crate::server`). This is the way by default:
//!   races were found in the new one, and the conversations' new core is to
//!   take its place; `collect_held: false` asks for the new one.
//! - `turn_context_held` has the first words of a Codex turn wait for every
//!   part of the conversation's context to be read afresh, its plan from its
//!   hub (`crate::context::turn`); by default, as `collect_held`;
//!   `turn_context_held: false` asks for the new way.
//! - `words_came` "earlier" remembers no words that came while no `run`
//!   call waited: they wait for the next call's command to end
//!   (`crate::signals`); by default, as `collect_held`; `words_came: "new"`
//!   asks for the new way.
//! - `payloads_in_parts: true` stages every projection of a record in three
//!   writes, as before, a small one included (`crate::record_payloads`).
//! - `job_facts_queued: true` sends the facts of a job whose owner lives here
//!   through the queue that carries them to another machine, as before,
//!   rather than straight into the owner's records (`crate::run_facts`).
//! - `settings_read: "earlier"` reads what an account opted into from its
//!   hub at each asking, as before, rather than keep it a while
//!   (`crate::account_features`).
//! - `moved_round: "earlier"` brings the asset driver round at once after
//!   frames told moved were taken by themselves, as before, rather than a
//!   while later where nothing was left to it (`crate::assets::session`).
//! - `tops: "earlier"` asks a page of changes of each owner library every
//!   pass, as before, rather than where they all stand in one asking
//!   (`crate::assets::session`).
//! - `replicas_at_once: true` lists every document of the accounts here the
//!   moment it is asked, as before, rather than a moment later, once for the
//!   tellings that come together (`crate::replicas::updates`).
//! - `goal_lists: "whole"` gives the goal runtime every key of each list an
//!   account-records watch takes again, as before, rather than only those
//!   whose version moved since (`crate::goals::wiring`).
//! - `context_refresh` "earlier" has a refresh of a conversation's context in
//!   the background hold its management gate shared to its end, rather than
//!   give way between its parts to what waits to hold the gate alone
//!   (`crate::context`); by default, as `collect_held`;
//!   `context_refresh: "new"` asks for the new way.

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
    #[serde(alias = "owners")]
    reconcilers: Option<String>,
    shadow: Option<String>,
    wait_for_disk: Kinds,
    remake_tasks: Option<bool>,
    vital_start: Option<String>,
    passes_in_table: Option<bool>,
    delivery: Option<String>,
    waits: Option<String>,
    plan_read: Option<String>,
    profile_held: Option<bool>,
    goal_view_held: Option<bool>,
    usage_days: Option<String>,
    #[serde(alias = "owner_ledger")]
    reconciler_ledger: Option<String>,
    #[serde(alias = "owner_continues")]
    reconciler_continues: Option<String>,
    collect_held: Option<bool>,
    turn_context_held: Option<bool>,
    words_came: Option<String>,
    payloads_in_parts: Option<bool>,
    job_facts_queued: Option<bool>,
    settings_read: Option<String>,
    context_refresh: Option<String>,
    moved_round: Option<String>,
    tops: Option<String>,
    replicas_at_once: Option<bool>,
    goal_lists: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Kinds {
    Named(Vec<String>),
    /// `"all"`, or one of them by its name.
    Word(String),
}

impl Default for Kinds {
    fn default() -> Self {
        Self::Named(Vec::new())
    }
}

impl Kinds {
    /// Whether it names `one`, or is `"all"`.
    fn names(&self, one: &str) -> bool {
        match self {
            Kinds::Named(names) => names.iter().any(|name| name == one),
            Kinds::Word(word) => word == "all" || word == one,
        }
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
        let ways = Self { asked };
        for (earlier, said) in [
            (!ways.ledger_in_logins(), "Claude Code logins' records leave out their ledger's week"),
            (!ways.reconcilers(), "no reconciler of conversations starts"),
            (ways.reconcilers() && !ways.shadows(), "the reconcilers hold no conversation's state against its records"),
            (ways.waits_for_disk("job_facts"), "the facts of jobs owned here wait for the disk"),
            (ways.waits_for_disk("own_calls"), "what conversations' adapters tell of their calls waits for the disk"),
            (ways.waits_for_disk("call_records"), "what a run call records before it answers waits for the disk"),
            (ways.waits_for_disk("receipts"), "each record of an answer's confirmation waits for the disk"),
            (!ways.remakes_tasks(), "a task that stops on a fault is not made again"),
            (ways.vital_start_earlier(), "the node stays up where its start stops on a fault"),
            (ways.passes_in_table(), "passes are jobs in the table of jobs"),
            (ways.delivery_earlier(), "words are kept as before this release"),
            (ways.waits_earlier(), "what this release set a limit to wait for waits as long as it takes"),
            (ways.plan_read_earlier(), "plans are read with the conversation's gate held while the hub is asked"),
            (ways.profile_held(), "Codex threads' configuration waits for the hubs with the conversation's gate held"),
            (ways.goal_view_held(), "goals are read from their hubs with the conversation's gates held"),
            (ways.usage_days_earlier(), "usage ledgers' past days are read from their files, and not indexed"),
            (!ways.reconciler_ledger(), "the reconcilers keep no ledger of the work under way"),
            (!ways.reconciler_continues(), "a long control's end asks for what waited for it itself"),
            (ways.payloads_in_parts(), "records' projections are staged in three writes, small ones too"),
            (ways.job_facts_queued(), "the facts of jobs owned here go through the queue for other machines"),
            (ways.settings_read_earlier(), "what accounts opted into is read from their hubs at each asking"),
            (ways.moved_round_earlier(), "the asset driver comes round at once after frames told moved are taken"),
            (ways.tops_earlier(), "each owner library is asked a page of its changes every pass"),
            (ways.replicas_at_once(), "every document is listed the moment it is asked"),
            (ways.goal_lists_whole(), "goal watches give every key of each list again"),
        ] {
            if earlier {
                log.line(format_args!("{said}, as {FILE} asks"));
            }
        }
        // The ways held back by default: said where the file asks otherwise.
        for (new, said) in [
            (!ways.collect_held(), "a tool's answer no longer holds its conversation alone while its context is read"),
            (!ways.turn_context_held(), "a Codex turn's first words wait for its context at most briefly"),
            (!ways.words_came_earlier(), "words that came between two run calls end the next one's wait"),
            (!ways.context_refresh_earlier(), "a context refresh gives way between its parts"),
        ] {
            if new {
                log.line(format_args!("{said}, as {FILE} asks"));
            }
        }
        ways
    }

    /// Whether jobs of `kind` are kept in the table of jobs.
    fn job_in_table(&self, kind: &str) -> bool {
        self.asked.jobs_in_table.names(kind)
    }

    /// Whether the reconcilers of conversations start.
    pub(crate) fn reconcilers(&self) -> bool {
        self.asked.reconcilers.as_deref() != Some("off")
    }

    /// Whether the reconcilers hold their conversations' state against its
    /// records.
    pub(crate) fn shadows(&self) -> bool {
        self.asked.shadow.as_deref() != Some("off")
    }

    /// Whether commits of `records` (`"job_facts"`, `"own_calls"`) wait for
    /// the disk.
    pub(crate) fn waits_for_disk(&self, records: &str) -> bool {
        self.asked.wait_for_disk.names(records)
    }

    /// Whether a task that serves as long as the process runs is made again
    /// after a fault.
    pub(crate) fn remakes_tasks(&self) -> bool {
        self.asked.remake_tasks != Some(false)
    }

    /// Whether the asset driver comes round at once after frames told moved
    /// were taken by themselves, as before.
    pub(crate) fn moved_round_earlier(&self) -> bool {
        self.asked.moved_round.as_deref() == Some("earlier")
    }

    /// Whether each owner library is asked a page of its changes every
    /// pass, as before, rather than where they all stand in one asking.
    pub(crate) fn tops_earlier(&self) -> bool {
        self.asked.tops.as_deref() == Some("earlier")
    }

    /// Whether the goal runtime is given every key of each list a watch takes
    /// again, as before.
    pub(crate) fn goal_lists_whole(&self) -> bool {
        self.asked.goal_lists.as_deref() == Some("whole")
    }

    /// Whether every document of the accounts here is listed the moment it is
    /// asked, as before.
    pub(crate) fn replicas_at_once(&self) -> bool {
        self.asked.replicas_at_once == Some(true)
    }

    /// Whether the process stays up where the task that starts its work
    /// stopped on a fault.
    pub(crate) fn vital_start_earlier(&self) -> bool {
        self.asked.vital_start.as_deref() == Some("earlier")
    }

    /// Whether passes are jobs in the table of jobs, each asking a row.
    pub(crate) fn passes_in_table(&self) -> bool {
        self.asked.passes_in_table == Some(true)
    }

    /// Whether words are kept as before this release.
    pub(crate) fn delivery_earlier(&self) -> bool {
        self.asked.delivery.as_deref() == Some("earlier")
    }

    /// Whether what this release set a limit to wait for waits as long as it
    /// takes, as before.
    pub(crate) fn waits_earlier(&self) -> bool {
        self.asked.waits.as_deref() == Some("earlier")
    }

    /// Whether a conversation's goal is read from its hub with the
    /// conversation's action and place gates held, as before.
    pub(crate) fn goal_view_held(&self) -> bool {
        self.asked.goal_view_held == Some(true)
    }

    /// Whether a Codex thread's configuration is brought up to date with
    /// its conversation's gate held while its hubs are waited for.
    pub(crate) fn profile_held(&self) -> bool {
        self.asked.profile_held == Some(true)
    }

    /// Whether the reconcilers keep a ledger of what each conversation has under
    /// way where it is done.
    pub(crate) fn reconciler_ledger(&self) -> bool {
        self.asked.reconciler_ledger.as_deref() != Some("off")
    }

    /// Whether what waited for a long control is asked for by the
    /// conversation's owner as the control ends.
    pub(crate) fn reconciler_continues(&self) -> bool {
        self.asked.reconciler_continues.as_deref() != Some("earlier")
    }

    /// Whether the answer of a World tool holds its conversation's
    /// management gate alone and brings all of its context up to date, as
    /// before.
    pub(crate) fn collect_held(&self) -> bool {
        self.asked.collect_held != Some(false)
    }

    /// Whether the first words of a Codex turn wait for every part of its
    /// context to be read afresh, as before.
    pub(crate) fn turn_context_held(&self) -> bool {
        self.asked.turn_context_held != Some(false)
    }

    /// Whether the facts of a job whose owner lives here go through the
    /// queue for other machines, as before.
    pub(crate) fn job_facts_queued(&self) -> bool {
        self.asked.job_facts_queued == Some(true)
    }

    /// Whether a refresh of a conversation's context in the background holds
    /// its management gate to its end, as before.
    pub(crate) fn context_refresh_earlier(&self) -> bool {
        self.asked.context_refresh.as_deref() != Some("new")
    }

    /// Whether what an account opted into is read from its hub at each
    /// asking, as before.
    pub(crate) fn settings_read_earlier(&self) -> bool {
        self.asked.settings_read.as_deref() == Some("earlier")
    }

    /// Whether every projection of a record is staged in three writes, as
    /// before.
    pub(crate) fn payloads_in_parts(&self) -> bool {
        self.asked.payloads_in_parts == Some(true)
    }

    /// Whether words that came while no `run` call waited are forgotten, as
    /// before.
    pub(crate) fn words_came_earlier(&self) -> bool {
        self.asked.words_came.as_deref() != Some("new")
    }

    /// Whether a usage ledger's past days are read from their files alone,
    /// as before.
    pub(crate) fn usage_days_earlier(&self) -> bool {
        self.asked.usage_days.as_deref() == Some("earlier")
    }

    /// Whether a conversation's plan is read with its management gate held
    /// while the hub is asked, as before.
    pub(crate) fn plan_read_earlier(&self) -> bool {
        self.asked.plan_read.as_deref() == Some("earlier")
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
