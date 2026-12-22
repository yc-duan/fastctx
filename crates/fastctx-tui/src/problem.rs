//! What went wrong, in the interface's words, as the graphical interface
//! says it (`gui/src/app/problem.ts`): the kernel answers in English
//! sentences meant for logs and terminals; one it is known to give is said
//! in the interface's language, any other as it came. An assistance's
//! allowance reached is said with the amount and until when.

use jiff::Timestamp;

use crate::text;
use crate::words::Words;

/// A failure the kernel is known to give, said in the interface's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    Unanswered,
    AlreadyGoing,
    SentElsewhere,
    ViewPending,
    BusyNow,
    AssistedOld,
    AssistedCommand,
    ClaudeVersionUnknown,
    AgentLogin,
    ClaudeMissing,
    WorkbenchClosed,
    CodexRate,
    CodexSubscription,
    CodexBudgetHub,
    CodexMissing,
    ForkIncomplete,
    ForkPreparing,
    NoRewind,
    WrongPassword,
    TooManyTries,
    Locked,
    NameTaken,
    FormerName,
    RenameOlder,
    NotAllowed,
    OlderDevices,
    AccountTaken,
    NoSelfRegistration,
    CodeUsed,
    CodeExpired,
    CodeRevoked,
    OutputLimit,
    CodeWrong,
    WeakPassword,
    Offline,
    ServiceDown,
    ServiceSwitching,
    LocalService,
    BadAddress,
    Unreachable,
}

/// How a failure's words are recognised, lower-cased.
enum Rule {
    /// Any of these.
    Any(&'static [&'static str]),
    /// The first, then the second further on.
    Then(&'static str, &'static str),
    /// The word on its own, not part of a longer name.
    Word(&'static str),
}

/// The rules in the order they are tried: the first that holds says it.
const KNOWN: &[(&[Rule], Problem)] = &[
    (
        &[Rule::Any(&[
            "no answer came within two minutes",
            "no confirmation of opening the conversation within ",
            "no confirmation of reading the draft within ",
            "no confirmation of updating the composer within ",
            "no confirmation of sending the message within ",
            "no confirmation of stopping the turn within ",
        ])],
        Problem::Unanswered,
    ),
    (&[Rule::Any(&["that queued message is being delivered"])], Problem::AlreadyGoing),
    (&[Rule::Any(&["the draft was sent from another device", "this draft was already sent"])], Problem::SentElsewhere),
    (&[Rule::Any(&["current account view is unavailable"])], Problem::ViewPending),
    (&[Rule::Any(&["try again in a moment"])], Problem::BusyNow),
    (&[Rule::Any(&["assisted conversation predates host isolation"])], Problem::AssistedOld),
    (&[Rule::Any(&["unavailable in an assisted conversation"])], Problem::AssistedCommand),
    (&[Rule::Any(&["did not say a version the world can read"])], Problem::ClaudeVersionUnknown),
    (
        &[
            Rule::Then("not logged in", "please run /login"),
            Rule::Then("claude code", "not logged in"),
            Rule::Then("codex", "not logged in"),
        ],
        Problem::AgentLogin,
    ),
    (&[Rule::Any(&["claude code is not installed on"])], Problem::ClaudeMissing),
    (&[Rule::Any(&["the workbench is not open in this login"])], Problem::WorkbenchClosed),
    (&[Rule::Any(&["codex has no quota rate for this model"])], Problem::CodexRate),
    (&[Rule::Any(&["supported chatgpt subscription"])], Problem::CodexSubscription),
    (&[Rule::Any(&["before setting a codex weekly share"])], Problem::CodexBudgetHub),
    (&[Rule::Any(&["codex is not installed on this machine"])], Problem::CodexMissing),
    (
        &[Rule::Any(&["fork is incomplete", "claude fork incomplete", "stopped before finishing this fork"])],
        Problem::ForkIncomplete,
    ),
    (&[Rule::Any(&["waiting for claude to finish copying the fork"])], Problem::ForkPreparing),
    (&[Rule::Any(&["skips a plugin's own compaction handler"])], Problem::NoRewind),
    (&[Rule::Any(&["password is wrong", "does not exist there or the password"])], Problem::WrongPassword),
    (&[Rule::Any(&["too many wrong passwords"])], Problem::TooManyTries),
    (&[Rule::Any(&["is locked"])], Problem::Locked),
    (&[Rule::Then("the name ", " is taken")], Problem::NameTaken),
    (&[Rule::Any(&["before it was renamed, and still names it"])], Problem::FormerName),
    (
        &[Rule::Any(&["release of fastctx that takes a new name", "older fastctx that renames no machine"])],
        Problem::RenameOlder,
    ),
    (&[Rule::Then("is not one of the account ", " machines")], Problem::NotAllowed),
    (&[Rule::Any(&["release of fastctx that cannot read such a name"])], Problem::OlderDevices),
    (&[Rule::Then("account ", " exists already")], Problem::AccountTaken),
    (&[Rule::Any(&["opens accounts only through"])], Problem::NoSelfRegistration),
    // As the hub says them, and as earlier hubs did.
    (&[Rule::Any(&["token was used already", "code has been used as many times"])], Problem::CodeUsed),
    (&[Rule::Any(&["token has expired", "code has expired"])], Problem::CodeExpired),
    (&[Rule::Any(&["code was revoked"])], Problem::CodeRevoked),
    (&[Rule::Any(&["--raise-output-limit"])], Problem::OutputLimit),
    (&[Rule::Word("token"), Rule::Then("not ", " the token names")], Problem::CodeWrong),
    (
        &[Rule::Any(&[
            "a password has at least",
            "a password mixes",
            "a password does not contain",
            "first ones anyone tries",
        ])],
        Problem::WeakPassword,
    ),
    (
        &[Rule::Any(&["not allowed", "may not", "forbidden", "only the super administrator", "permission denied"])],
        Problem::NotAllowed,
    ),
    (&[Rule::Any(&["is offline", "not online", "went offline"])], Problem::Offline),
    (&[Rule::Any(&["the node is not running", "the node was started but exited"])], Problem::ServiceDown),
    (&[Rule::Any(&["handing over to its successor"])], Problem::ServiceSwitching),
    // A connection to this computer's own service, which the network's
    // words below would take for the hub's.
    (
        &[Rule::Any(&[
            "node.sock",
            "\\\\.\\pipe\\",
            "socket is not connected",
            "closed the connection as it was made",
        ])],
        Problem::LocalService,
    ),
    (
        &[
            Rule::Then("the hub's address", ": invalid"),
            Rule::Then("the hub's address", ": failed to lookup"),
            Rule::Then("the hub's address", ": no such host"),
            Rule::Then("the hub's address", ": name or service not known"),
            Rule::Then("the hub's address", ": nodename nor servname"),
            Rule::Any(&["write the hub's address"]),
        ],
        Problem::BadAddress,
    ),
    (
        &[Rule::Any(&[
            "connect",
            "timed out",
            "unreachable",
            "refused",
            "no route",
            "dns",
            "resolve",
            "no such host",
            "no answer within",
            "said nothing for",
        ])],
        Problem::Unreachable,
    ),
];

impl Rule {
    fn holds(&self, lower: &str) -> bool {
        match self {
            Rule::Any(fragments) => fragments.iter().any(|fragment| lower.contains(fragment)),
            Rule::Then(first, then) => lower.find(first).is_some_and(|at| lower[at + first.len()..].contains(then)),
            Rule::Word(word) => lower.match_indices(word).any(|(at, _)| {
                let part = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
                !lower[..at].chars().next_back().is_some_and(part)
                    && !lower[at + word.len()..].chars().next().is_some_and(part)
            }),
        }
    }
}

/// An assistance's allowance reached, as the login's machine says it
/// (`fastctx-node` `usage::allowance`), and until when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reached {
    pub(crate) kind: Allowance,
    pub(crate) until: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Allowance {
    /// A week's amount spent, as `$50`.
    Weekly(String),
    /// A day's amount spent.
    Daily(String),
    /// The week's Fable amount spent; its other models go on.
    Fable(String),
    /// The login's five-hour window past the share it assists up to.
    FiveHour(u32),
}

/// The allowance reached and until when, where `said` tells it.
pub(crate) fn allowance_of(said: &str) -> Option<Reached> {
    for (head, kind) in
        [("the weekly allowance of $", 0), ("the daily allowance of $", 1), ("the Fable allowance of $", 2)]
    {
        let Some(at) = said.find(head) else { continue };
        let rest = &said[at + head.len()..];
        let amount: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
        let rest = &rest[amount.len()..];
        let until = rest.strip_prefix(" this login gives ").and_then(|rest| {
            let (_, after) = rest.split_once(' ')?;
            utc(after.strip_prefix("is used up until ")?)
        })?;
        let amount = format!("${}", amount.strip_suffix(".00").unwrap_or(&amount));
        let kind = match kind {
            0 => Allowance::Weekly(amount),
            1 => Allowance::Daily(amount),
            _ => Allowance::Fable(amount),
        };
        return Some(Reached { kind, until });
    }
    let head = "this login's five-hour window is past the ";
    let rest = &said[said.find(head)? + head.len()..];
    let (share, rest) = rest.split_once("% it assists ")?;
    let (_, rest) = rest.split_once(" up to until ")?;
    Some(Reached { kind: Allowance::FiveHour(share.parse().ok()?), until: utc(rest)? })
}

/// The allowance reached, where `text` is all that the World's hold
/// answered in the model's place as it stopped a request.
pub(crate) fn held_of(text: &str) -> Option<Reached> {
    let said = text.trim();
    let heads = ["the weekly allowance", "the daily allowance", "the Fable allowance", "this login's five-hour window"];
    let ends = ["UTC; what is for it waits until then", "UTC; its other models go on"];
    let whole = heads.iter().any(|head| said.starts_with(head)) && ends.iter().any(|end| said.ends_with(end));
    whole.then(|| allowance_of(said)).flatten()
}

/// `2026-12-10 18:30 UTC` at the start of `text`.
fn utc(text: &str) -> Option<Timestamp> {
    let (day, rest) = text.split_once(' ')?;
    let (clock, _) = rest.split_once(" UTC")?;
    format!("{day}T{clock}:00Z").parse().ok()
}

/// The sentence for a failure the kernel is known to give, or none.
pub(crate) fn known(words: &Words, error: &str) -> Option<String> {
    if let Some(reached) = allowance_of(error) {
        return Some(words.allowance_used(&reached));
    }
    let older = error.split_once("older than ").and_then(|(_, rest)| {
        let (version, rest) = rest.split_once(',')?;
        rest.starts_with(" the oldest the World works with").then_some(version)
    });
    if let Some(oldest) = older {
        return Some(words.claude_too_old(oldest));
    }
    let lower = error.to_lowercase();
    KNOWN
        .iter()
        .find(|(rules, _)| rules.iter().any(|rule| rule.holds(&lower)))
        .map(|(_, problem)| words.problem(*problem).to_string())
}

/// A failure as the interface says it: the known sentence, else the first
/// line of what came.
pub(crate) fn said(words: &Words, error: &str) -> String {
    known(words, error).unwrap_or_else(|| text::first_line(error))
}
