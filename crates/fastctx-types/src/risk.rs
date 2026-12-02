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
