//! Conversation data shared by the desktop, mobile and editor views.
//! The local node supplies the timeline and the live stream; the host
//! delivers the resulting pieces to its page.

pub mod replica;
pub mod replica_reads;
pub mod replica_search;
mod replica_search_index;

use serde::Serialize;
use serde_json::value::RawValue;

/// One piece of a watched conversation, as the page receives it: the page
/// holds a part of it near its reader (`transcript.rs`).
#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Piece {
    Resumed,
    /// Events kept after all the page was given, from `start` on.
    Extended {
        start: usize,
        events: Vec<Box<serde_json::value::RawValue>>,
    },
    /// The page's part is now this, in place of all it holds: the history
    /// as its machine has it now differs from what was given.
    Window {
        window: Window,
    },
    /// What came before the page's part arrived: what it holds stays, its
    /// places moved along by `offset` events and `turns_added` turns.
    Rebased {
        generation: u64,
        offset: usize,
        turns_added: usize,
    },
    /// The live part broke and is being read again: why, and since when
    /// (milliseconds since the Unix epoch).
    Interrupted {
        error: Option<String>,
        since: u64,
    },
    /// One thing as it happened, the `at`th event of the conversation.
    Event {
        #[serde(skip_serializing_if = "Option::is_none")]
        generation: Option<u64>,
        at: usize,
        event: Box<serde_json::value::RawValue>,
    },
    /// Whether the conversation works now, and on which turn, as its
    /// machine holds it; told after every event before it. A machine too
    /// old to tell this never sends it.
    Now {
        busy: bool,
        turn: Option<String>,
        kept: Vec<fastctx_types::session::KeptWords>,
        /// The turn the user asked to stop, until it ends.
        #[serde(skip_serializing_if = "Option::is_none")]
        halted: Option<String>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        computer_use: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        computer_revision: Option<u32>,
    },
    /// The part the page holds in place of all it held, read from the
    /// conversation's timeline (`replica`): opened anew, or its timeline
    /// made anew.
    Replica {
        part: crate::replica::Part,
    },
    /// Records the timeline gained, in the order they were written.
    Records {
        generation: u64,
        records: Vec<crate::replica::Record>,
    },
    /// Whether the timeline is still being made from the history.
    Preparing {
        preparing: bool,
    },
    /// The requests that wait for the user now, all of them, as a live
    /// watch begins.
    Waiting {
        events: Vec<Box<serde_json::value::RawValue>>,
    },
    /// A request that waits for the user, or the end of one, as it happens.
    Asked {
        event: Box<serde_json::value::RawValue>,
    },
    /// What the turn is doing as it happens, ahead of its timeline: an item
    /// begun or changed, its words as they are written, an item ended. The
    /// page shows it until the timeline's own record of that item comes.
    Live {
        event: Box<serde_json::value::RawValue>,
    },
    /// The watch is over: the node ended it, or the connection broke.
    Ended {
        error: Option<String>,
    },
    /// The conversation was deleted: nothing more of it comes.
    Deleted {
        error: String,
    },
    /// Its machine refused this account: watching again changes nothing
    /// until the account may see it.
    Refused {
        error: String,
    },
}

impl Piece {
    pub fn interrupted(interruption: &fastctx_client::Interruption) -> Self {
        Piece::Interrupted { error: Some(interruption.why.clone()), since: epoch_ms(interruption.since) }
    }

    /// How a watch that failed for `error` is over.
    pub fn failed(error: &fastctx_client::Error) -> Self {
        if error.is_deleted() {
            Piece::Deleted { error: error.to_string() }
        } else if error.is_refused() {
            Piece::Refused { error: error.to_string() }
        } else {
            Piece::Ended { error: Some(error.to_string()) }
        }
    }

    /// Whether nothing comes after it.
    pub fn last(&self) -> bool {
        matches!(self, Piece::Ended { .. } | Piece::Deleted { .. } | Piece::Refused { .. })
    }
}

/// The part a page holds, in place of all it held.
#[derive(Clone, Serialize)]
pub struct Window {
    pub generation: u64,
    /// Where its events begin, among all the shell holds.
    pub start: usize,
    /// How many turns come before it.
    pub turns_before: usize,
    pub events: Vec<Box<RawValue>>,
    /// What its turns read of what came before them: the conversation's
    /// title, its context, the model that answered last and the host's
    /// agents, as they last stood before `start`.
    pub carry: Vec<Box<RawValue>>,
}

/// Why a conversation could not be watched: `deleted` when it was deleted,
/// `refused` when its machine refused this account, so the page asks no
/// more.
#[derive(Serialize)]
pub struct NotWatched {
    pub message: String,
    pub deleted: bool,
    pub refused: bool,
}

impl From<fastctx_client::Error> for NotWatched {
    fn from(error: fastctx_client::Error) -> Self {
        Self { deleted: error.is_deleted(), refused: error.is_refused(), message: error.to_string() }
    }
}

impl NotWatched {
    /// How a watch that could not be opened again is over.
    pub fn piece(self) -> Piece {
        if self.deleted {
            Piece::Deleted { error: self.message }
        } else if self.refused {
            Piece::Refused { error: self.message }
        } else {
            Piece::Ended { error: Some(self.message) }
        }
    }
}

impl From<String> for NotWatched {
    fn from(message: String) -> Self {
        Self { message, deleted: false, refused: false }
    }
}

/// A moment as milliseconds since the Unix epoch, as a page's `Date` takes
/// it.
pub fn epoch_ms(at: std::time::SystemTime) -> u64 {
    at.duration_since(std::time::UNIX_EPOCH).map(|since| since.as_millis() as u64).unwrap_or_default()
}
