//! Pauses of an account's use of an agent's login, or of a machine's own use
//! of it: what a holder of the machine sets and lets go of, and how each
//! stands where the login is (`agent-pause-risk-control`).

use crate::AccountName;
use crate::access::HubId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// Whose use of a login a pause is of.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Subject {
    /// An account of a hub: the account of its name opened when `opened`
    /// says, where that is known.
    Account {
        hub: HubId,
        account: AccountName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opened: Option<Timestamp>,
    },
    /// The machine's own use of the login, by whoever uses the machine.
    Here,
}

impl Subject {
    /// Whether a pause of this subject holds `other`: the machine's own use,
    /// or the same account, as opened where both say when.
    pub fn covers(&self, other: &Subject) -> bool {
        match (self, other) {
            (Subject::Here, Subject::Here) => true,
            (
                Subject::Account { hub, account, opened },
                Subject::Account { hub: other_hub, account: other_account, opened: other_opened },
            ) => {
                hub == other_hub
                    && account == other_account
                    && (opened.is_none() || other_opened.is_none() || opened == other_opened)
            }
            _ => false,
        }
    }
}

/// What a holder asks of a subject's use of a login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PauseAsk {
    /// Whose use: an account is named by its hub and name, its opening read
    /// where the login is.
    pub subject: Subject,
    /// Paused, or let go.
    pub pause: bool,
    /// The pause let go, as the holder saw it; none to pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u64>,
    /// The holder's name for this asking: asked again, it is done once.
    pub op: String,
    /// Letting go: of the subject exactly as named, as the holder saw its
    /// pause, its name itself where it names no opening. Otherwise an
    /// account named with no opening is the one of its name in force now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub as_seen: bool,
}

/// How a subject's use of a login stands where the login is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PauseState {
    pub subject: Subject,
    /// Counts up each time the subject is paused anew.
    pub version: u64,
    pub paused: bool,
    /// When it was last paused or let go.
    pub since: Timestamp,
    /// Who paused it or let it go last.
    pub cause: Cause,
}

/// A conversation sealed for good: Claude's safety classifier stopped it in
/// it, and it takes nothing new again. Kept in the conversation's own
/// directory, and with what is paused where its login is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    pub at: Timestamp,
    /// The event that sealed it; empty where its record could not be read.
    pub event: String,
    /// The login it was sealed on, where its record says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<crate::logins::LoginId>,
}

/// A conversation sealed in a pause event, as a holder of its machine is told
/// of it: its name as it was sealed, when, and whether its archive is made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedOn {
    pub resident: crate::ResidentId,
    pub at: Timestamp,
    /// Its name as it was sealed, where it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether its archive is made, and may be read.
    pub archived: bool,
    /// Its originals were deleted since: its archive is what is left of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

/// When a pause was let go, and who let it go, where that is known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetGo {
    pub at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<crate::access::HubAccount>,
}

/// One pause Claude's safety classifier set on a subject's use of a login,
/// from the first conversation it stopped until a holder let the pause go:
/// what a holder of the login's machine reads of it
/// (`agent-pause-risk-control`, 风控). Put together where the login is as it
/// is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PauseEvent {
    pub subject: Subject,
    /// When the classifier first paused it.
    pub at: Timestamp,
    /// When a holder let it go, and who; none while it stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub let_go: Option<LetGo>,
    /// The conversations sealed in it, the first first.
    pub sealed: Vec<SealedOn>,
}

/// A conversation whose work stopped for good: it was asked for by a
/// conversation sealed since, or by one stopped so, and what it was asked to
/// do ends there (`agent-pause-risk-control`, 强停). It is neither sealed nor
/// archived, and may be deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stopped {
    pub at: Timestamp,
    /// The sealed conversation its work was for, at the root of its askers;
    /// none where its record could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::Address>,
}

/// Who paused a subject's use of a login, or let it go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Cause {
    /// A holder of the machine, by hand, by the asking `op`.
    Holder { hub: HubId, account: AccountName, op: String },
    /// What Claude's safety classifier did in a conversation working for the
    /// subject on the login: the event `event` (`risk` on the node).
    Event { event: String },
}

/// What a holder of a machine reads of the archive of a conversation sealed
/// on it (`agent-pause-risk-control`, 持有者只读地看): the turns about the
/// event that sealed it, as Claude Code kept them, what was attached shown
/// as a placeholder. Read from the machine the archive is on as it is asked
/// for, kept nowhere else.
///
/// Why an archive does not hold every record of its conversation whole is
/// said by `ArchiveShort`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveRead {
    pub resident: crate::ResidentId,
    pub event: String,
    pub sealed_at: Timestamp,
    /// When the archive was made; none while it is being made, when nothing
    /// is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_at: Option<Timestamp>,
    /// Whether the archive holds every record of the conversation whole; why
    /// not, each, where it does not.
    pub whole: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub short: Vec<ArchiveShort>,
    /// Whether the event's own record was found in the record it was read
    /// in, as archived, and something of its turn could be shown; where not,
    /// nothing is shown, and `short` says why.
    pub found: bool,
    /// The turns shown, in order: the one the event was in, the five before
    /// it and the one after, read in the record the event was read in.
    pub events: Vec<crate::session::SessionEvent>,
    /// How many turns before and after those shown were left out.
    pub earlier: u32,
    pub later: u32,
    /// When the event's own record was written: the events shown at that
    /// moment are the event's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_at: Option<Timestamp>,
    /// Whether what is shown was cut to the most one reading carries: the
    /// event's own turn shown in part, about the event's record.
    #[serde(default)]
    pub cut: bool,
    /// How many of the records shown could not be made out.
    #[serde(default)]
    pub unread: u32,
}

/// Why an archive does not hold every record of its conversation whole,
/// each said once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArchiveShort {
    /// It is being made: nothing of it is read yet.
    Making,
    /// Its originals were being deleted as it was sealed: it holds what was
    /// left of them.
    Deleting,
    /// A record that is a link, named and not followed.
    Link { path: String },
    /// Of the event's own records, as many as `missing` of `of` were not
    /// found in what was copied: none, where they are the same.
    NoEvidence {
        #[serde(default)]
        missing: u32,
        #[serde(default)]
        of: u32,
    },
    /// The login the conversation worked in is not known on its machine.
    NoLogin,
    /// A source that could not be read: a session, or a file under the
    /// login's projects.
    Unread { path: String },
    /// The record of a session, confirmed gone.
    Gone { path: String },
    /// No record of any session of the conversation was found.
    NoSessions,
    /// The record the event was read in is not in the archive: nothing of
    /// it is shown.
    NotHeld { path: String },
    /// A record of the archive no longer holds what was copied: nothing of
    /// it is shown.
    Altered { path: String },
}
