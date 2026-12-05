//! What came of the documents taken in from their files (`super::intake`),
//! kept for the conversations they are of until an answer of one of theirs
//! says it: a conversation's plan and notes are its own, a project's notes
//! are every conversation's in the project, an account's skills every
//! conversation's working for it. A conversation idle meanwhile is not woken
//! for it; what is kept is said with its next answer.

use fastctx_platform::sync::Mutex;
use fastctx_types::access::HubAccount;
use fastctx_types::replicas::{Document, Scope};
use fastctx_types::{ResidentId, TownName};
use std::collections::VecDeque;

/// How many tellings are kept at most; past it the oldest go, the log
/// having said each.
const KEPT: usize = 256;

/// How long a telling is kept for the conversations it is of.
const KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Whom a telling is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Of {
    Conversation(ResidentId),
    Project(TownName),
    Account(HubAccount),
}

struct Telling {
    at: std::time::Instant,
    of: Of,
    said: String,
}

#[derive(Default)]
pub(crate) struct Tellings(Mutex<VecDeque<Telling>>);

impl Tellings {
    /// Keeps `said` for the conversations `document` is of.
    pub(crate) fn push(&self, document: &Document, said: String) {
        let of = match document {
            Document::Plan { owner } => Of::Conversation(owner.resident.clone()),
            Document::History { scope: Scope::Conversation { conversation }, .. } => {
                Of::Conversation(conversation.address.resident.clone())
            }
            Document::History { scope: Scope::Project { name, .. }, .. } => Of::Project(name.clone()),
        };
        self.keep(of, said);
    }

    /// Keeps `said` for the conversations of the project `town`.
    pub(crate) fn push_project(&self, town: &TownName, said: String) {
        self.keep(Of::Project(town.clone()), said);
    }

    /// Keeps `said` for the conversations working for `account`.
    pub(crate) fn push_account(&self, account: &HubAccount, said: String) {
        self.keep(Of::Account(account.clone()), said);
    }

    fn keep(&self, of: Of, said: String) {
        let mut kept = self.0.lock();
        kept.retain(|telling| telling.at.elapsed() < KEPT_FOR);
        while kept.len() >= KEPT {
            kept.pop_front();
        }
        kept.push_back(Telling { at: std::time::Instant::now(), of, said });
    }

    /// What is kept for the conversation `resident`, in `town` if it is in
    /// one and working for `account` if it works for one, taken out: a
    /// project's and an account's tellings go to the first of their
    /// conversations to answer.
    pub(crate) fn take(
        &self,
        resident: &ResidentId,
        town: Option<&TownName>,
        account: Option<&HubAccount>,
    ) -> Vec<String> {
        let mut kept = self.0.lock();
        let mut taken = Vec::new();
        kept.retain(|telling| {
            let ours = match &telling.of {
                Of::Conversation(of) => of == resident,
                Of::Project(of) => town == Some(of),
                Of::Account(of) => account == Some(of),
            };
            if ours {
                taken.push(telling.said.clone());
            }
            !ours
        });
        taken
    }
}
