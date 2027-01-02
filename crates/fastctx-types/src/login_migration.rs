//! Small maintenance messages. A login, its credentials and its files are
//! never serialized into a control request or reply.
use crate::{AgentName, MachineName};
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub operation: String,
    pub source: MachineName,
    pub destination: MachineName,
    pub agent: AgentName,
    pub home: PathBuf,
    /// Choose one of the source's authorized direct addresses.
    pub address: Option<SocketAddr>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "action", rename_all = "snake_case")]
pub enum Command {
    Check { login: Selection },
    Start { login: Selection, registration: String, identity: String },
    Progress { operation: String },
    Storage { operation: String, expected: Option<u64> },
    Inspect { login: Selection, registration: String },
    Retry { operation: String },
    Cancel { operation: String },
}

impl Command {
    pub fn operation(&self) -> &str {
        match self {
            Self::Check { login } | Self::Start { login, .. } | Self::Inspect { login, .. } => &login.operation,
            Self::Progress { operation }
            | Self::Storage { operation, .. }
            | Self::Retry { operation }
            | Self::Cancel { operation } => operation,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Ready,
    Waiting,
    Draining,
    Preparing,
    Sending,
    Receiving,
    Installing,
    Activating,
    Confirming,
    Finished,
    Declined,
    Failed,
}

/// Aggregate warnings, not an inventory of other people's sessions.
/// Moving a login is never authority to discard a whole machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remaining {
    pub other_workbenches: u64,
    pub other_conversations: u64,
    pub without_workbench: u64,
    pub designated_storage: bool,
    pub history_archive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Storage {
    pub version: Option<u64>,
    pub uploads: bool,
    pub history_archive: bool,
    pub applied: bool,
    /// An inventory sample, never a promise that a host can be erased.
    pub remaining_files: u64,
    pub remaining_bytes: u64,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
    pub operation: String,
    pub machine: MachineName,
    pub source: MachineName,
    pub destination: MachineName,
    pub agent: AgentName,
    pub address: SocketAddr,
    pub registration: String,
    pub stage: Stage,
    pub bytes: u64,
    pub total: Option<u64>,
    pub files: u64,
    pub rooms: Option<u64>,
    /// Lower bound from the current file inventory. Final sizes include
    /// the database and all stream payloads of the offline snapshot.
    pub estimate: Option<u64>,
    pub remaining: Option<Remaining>,
    /// Present on the receiver only after the handoff was accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received_home: Option<PathBuf>,
    pub archived: Option<u64>,
    pub grants: Option<u64>,
    pub guests: Option<u64>,
    pub identity: Option<String>,
    pub free: u64,
    pub detail: Option<String>,
}
