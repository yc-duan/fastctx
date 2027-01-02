//! The World's contracts.
//!
//! Every concept that crosses a boundary (a process, a machine, a file on
//! disk) has exactly one type, defined in this crate: names, residents'
//! records, the events every agent's session is translated into, the
//! requests local clients send to the node, and the hands' requests and
//! results. Other crates refer to these types and never redefine them; what
//! is written to disk and what travels on the wire is their serde form.

pub mod access;
pub mod account_records;
pub mod accounts;
pub mod activity_book;
pub mod agents;
pub mod asset_lines;
pub mod asset_peers;
pub mod assets;
pub mod attachments;
pub mod authorization;
pub mod background;
pub mod call_diagnostics;
pub mod calls;
pub mod checks;
pub mod closest;
pub mod collab;
pub mod collab_presets;
pub mod collab_prompt;
pub mod collaboration;
pub mod composer;
pub mod contract;
pub mod conversation_retention;
pub mod copy;
pub mod data;
pub mod delivery_control;
pub mod desktop;
pub mod device;
pub mod features;
pub mod file_identity;
pub mod file_limits;
pub mod file_read;
pub mod file_search;
pub mod files;
pub mod focus;
pub mod goals;
pub mod health;
pub mod history;
pub mod history_switch;
pub mod hub_move;
pub mod ipc;
mod json_size;
pub mod kernel;
pub mod layers;
pub mod layout;
pub mod likeness;
pub mod lines;
pub mod login_migration;
pub mod logins;
pub mod machine_log;
pub mod management;
pub mod mcp;
pub mod mcp_bridge;
pub mod mcp_message;
pub mod media;
pub mod memories;
pub mod memory;
pub mod names;
pub mod node_lifetime;
pub mod notification_policy;
pub mod numbers;
pub mod observation;
pub mod on;
pub mod owned_records;
pub mod pages;
pub mod password;
pub mod placement;
pub mod plan;
pub mod plan_copies;
pub mod process;
pub mod profile;
pub mod project;
pub mod readings;
pub mod remote;
pub mod renewal;
pub mod repair;
pub mod replicas;
pub mod residents;
pub mod risk;
pub mod run;
pub mod run_facts;
mod scheduling;
pub mod scratch;
pub mod session;
pub mod sharing;
pub mod sign_in;
pub mod since;
pub mod skill_files;
pub mod skill_sources;
pub mod skill_tree;
pub mod skills;
pub mod stats;
pub mod storage;
pub mod submission;
pub mod sync;
pub mod sync_status;
pub mod thumbnail;
pub mod timeline_pages;
pub mod timeline_usage;
pub mod timers;
pub mod tolerant;
pub mod topics;
pub mod town;
pub mod trouble;
pub mod turn_evidence;
pub mod uninstall;
pub mod update;
pub mod usage;
pub mod usage_calls;
pub mod voice;
pub mod watching;
pub mod world;
pub mod world_delta;
pub mod write;

pub use calls::{Attach, Call, JournalCall, ProjectCall, Reply};
pub use json_size::json_size;
pub use names::{
    AccountName, Address, AgentName, EntryId, HubName, JobId, JournalName, MachineName, NameError, NameProblem,
    NoticeId, PageName, ResidentId, SentinelId, TownName,
};
pub use process::ProcessIdentity;
pub mod retired;
pub mod sentinel_notice;
