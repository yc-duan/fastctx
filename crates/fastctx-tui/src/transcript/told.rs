//! What the World told a session, read back for a person. The World writes
//! each notice for the model under a head note (`fastctx-hands/src/told.rs`)
//! or in words of its own (`fastctx-node`'s `management.rs`, `desk.rs`,
//! `goals/words.rs`); the forms it writes are known here and said in the
//! interface's words. Words in any other form are shown as they came.

use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::{markdown, text};

/// Words sent into a session, by the head note they came under.
pub enum Told<'a> {
    /// A background command ended: where, how, where its output is, and
    /// its last lines where they were told.
    Job {
        machine: &'a str,
        how: &'a str,
        output: &'a str,
        last: String,
    },
    /// A colleague handed its answer back, or says how far it is.
    Colleague {
        colleague: &'a str,
        how: &'a str,
        body: String,
    },
    /// Words from someone named.
    Words {
        body: &'a str,
    },
    Plain,
}

/// How the goal stands, as its engine told the session.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GoalFact {
    Opened,
    UserStopped,
    RequesterPaused,
    UsePaused,
    Compacted,
    ContextAgain,
    StandingRemind,
    StandingUnwoken,
    WaitingChanged,
    ReviewExhausted,
    ReviewFailed,
    Unreviewed,
    RetryLimit,
    QuotaRecovered,
    QuotaUnknown,
    Stopped,
    Advice,
}

/// What the World itself said, in words of its own.
pub enum WorldSaid {
    /// The user moved it to another project, or out of every one; the
    /// project's brief it was handed comes with it.
    Moved {
        town: Option<String>,
        brief: String,
    },
    DeskFree(String),
    DeskTaken(String),
    DeskOutside,
    /// What it told beyond the fact, and the category an error stopped the
    /// turn with.
    Goal {
        fact: GoalFact,
        detail: String,
        category: String,
    },
}

/// The goal's facts by the words their engine begins them with.
const GOAL_FACTS: &[(&str, GoalFact)] = &[
    ("The goal is on.", GoalFact::Opened),
    ("The user stopped this turn; the goal is paused.", GoalFact::UserStopped),
    ("The requesting conversation paused the goal.", GoalFact::RequesterPaused),
    ("The use of this conversation's login is paused;", GoalFact::UsePaused),
    (
        "The previous turn stopped because its context did not fit. The conversation has been compacted.",
        GoalFact::Compacted,
    ),
    ("The first turn after compaction could not fit its context.", GoalFact::ContextAgain),
    ("The goal stands, and this stop leaves nothing to wake you.", GoalFact::StandingRemind),
    ("The standing goal stopped twice in a row with nothing left to wake it.", GoalFact::StandingUnwoken),
    ("The colleague's current goal changed what this conversation is waiting for.", GoalFact::WaitingChanged),
    ("Two consecutive sentinel suggestions were delivered; this stop is accepted.", GoalFact::ReviewExhausted),
    ("The reviewer has already made two consecutive suggestions. This stop stands.", GoalFact::ReviewExhausted),
    ("The goal's sentinel could not judge this stop after three attempts.", GoalFact::ReviewFailed),
    ("Codex could not review this stop after three attempts.", GoalFact::ReviewFailed),
    ("The reviewer could not review this stop after three attempts.", GoalFact::ReviewFailed),
    ("No sentinel checks this goal, so the stop stands for the user to look at.", GoalFact::Unreviewed),
    ("This stop stands without an independent review.", GoalFact::Unreviewed),
    ("The goal has failed for six hours while this machine was online.", GoalFact::RetryLimit),
    ("The goal's usage pause has ended.", GoalFact::QuotaRecovered),
    ("The host has not confirmed that ordinary usage is allowed.", GoalFact::QuotaUnknown),
];

/// The words by their head note.
pub fn read(text: &str) -> Told<'_> {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.first().copied().unwrap_or_default();
    let head = first.strip_prefix("=== ").and_then(|rest| rest.strip_suffix(" ==="));
    let Some(head) = head else { return Told::Plain };
    // `j-… on MACHINE ended (HOW)[ WHEN]; its output is in PATH`, its last
    // lines under it where they were told.
    let alone = lines.len() == 1 || lines.get(1) == Some(&"=== its last lines ===");
    if alone
        && head.starts_with("j-")
        && let Some((_, rest)) = head.split_once(" on ")
        && let Some((machine, rest)) = rest.split_once(" ended (")
        && let Some((ended, output)) = rest.split_once("; its output is in ")
        && let Some((how, _)) = ended.rsplit_once(')')
    {
        let last = lines.get(2..).unwrap_or_default().join("\n");
        return Told::Job { machine, how, output, last };
    }
    // `colleague NAME (HOW)`, closed by where to see what it did.
    let last = lines.last().copied().unwrap_or_default();
    let closed =
        last.starts_with("=== what it did: fastctx w ") || last.starts_with("=== what it is doing: fastctx w ");
    if lines.len() >= 2
        && closed
        && let Some(rest) = head.strip_prefix("colleague ")
        && let Some((colleague, how)) = rest.split_once(" (")
    {
        let body = lines[1..lines.len() - 1].join("\n");
        return Told::Colleague { colleague, how: how.trim_end_matches(')'), body };
    }
    if head.starts_with("from ") {
        return Told::Words { body: text.split_once('\n').map(|(_, body)| body).unwrap_or_default() };
    }
    Told::Plain
}

/// What the World said in words of its own; none for words in another form.
pub fn world_said(body: &str) -> Option<WorldSaid> {
    let text = body.replace("\r\n", "\n");
    let text = text.trim();
    let goal = |fact, detail: &str, category: &str| {
        Some(WorldSaid::Goal { fact, detail: detail.trim().to_string(), category: category.to_string() })
    };
    if let Some(rest) = text.strip_prefix("The previous turn stopped with an error (")
        && let Some((category, rest)) = rest.split_once(").")
    {
        let detail = rest.trim().strip_prefix("The host said:").unwrap_or_default();
        return goal(GoalFact::Stopped, detail, category);
    }
    if text.starts_with("The user's Codex reviewer checked the stop")
        || text.starts_with("The user's goal reviewer checked the stop")
        || text.starts_with("The goal's sentinel, a smaller model that checks this goal")
    {
        return goal(GoalFact::Advice, text, "");
    }
    for &(words, fact) in GOAL_FACTS {
        if let Some(detail) = text.strip_prefix(words) {
            return goal(fact, detail, "");
        }
    }
    let mut lines = text.lines();
    if lines.next() == Some("=== World: the user changed your project ===")
        && let Some(rest) = lines.next().and_then(|line| line.strip_prefix("The user set your project to "))
        && let Some((town, _)) = rest.split_once(" through the World interface.")
    {
        let brief = lines.collect::<Vec<_>>().join("\n").trim().to_string();
        return Some(WorldSaid::Moved { town: (town != "none").then(|| town.to_string()), brief });
    }
    if let Some(who) = text.strip_suffix("'s turn ended: this machine's Computer Use is free.") {
        return Some(WorldSaid::DeskFree(who.to_string()));
    }
    let taken =
        " is using this machine's Computer Use in its turn; you will be told when that turn ends and the desk is free.";
    if let Some(who) = text.strip_suffix(taken) {
        return Some(WorldSaid::DeskTaken(who.to_string()));
    }
    if text.starts_with("This machine's Computer Use is held by a session outside the World") {
        return Some(WorldSaid::DeskOutside);
    }
    None
}

/// What the World told, as lines in the interface's words: `world`, whether
/// the World itself is the speaker; `more`, whether what it told beyond the
/// fact is shown under it. None where the words are in no form known here.
pub fn lines(ctx: &Ctx, world: bool, said: &str, width: usize, more: bool) -> Option<Vec<Line<'static>>> {
    let look = &ctx.look;
    let words = &ctx.words;
    let quiet = |said: String| Line::from(Span::styled(said, look.text(Role::Muted)));
    let under = |out: &mut Vec<Line<'static>>, said: &str| {
        if more && !said.trim().is_empty() {
            out.extend(text::wrap_plain(said, look.text(Role::Faint), width));
        }
    };
    let told = read(said);
    let body = match &told {
        Told::Job { machine, how, output, last } => {
            let mut out = vec![quiet(format!("{}  ·  {}", words.told_job_ended(machine), words.told_how(how)))];
            under(&mut out, output);
            under(&mut out, last);
            return Some(out);
        }
        Told::Colleague { colleague, how, body } => {
            let mut out = vec![quiet(format!("{colleague}  ·  {}", words.told_how(how)))];
            out.extend(markdown::render(body, width, look));
            return Some(out);
        }
        Told::Words { body } => *body,
        Told::Plain => said,
    };
    if !world {
        return None;
    }
    Some(match world_said(body)? {
        WorldSaid::Goal { fact, detail, category } => {
            // That it is on says nothing the line it was set with does not.
            if fact == GoalFact::Opened && detail.is_empty() {
                return Some(Vec::new());
            }
            let mut out = vec![quiet(format!("• {}", words.told_goal(fact, &category)))];
            under(&mut out, &detail);
            out
        }
        WorldSaid::Moved { town, brief } => {
            let mut out = vec![quiet(match town {
                Some(town) => words.told_moved_to(&town),
                None => words.told_moved_out().to_string(),
            })];
            under(&mut out, &brief);
            out
        }
        WorldSaid::DeskFree(who) => vec![quiet(words.told_desk_free(&who))],
        WorldSaid::DeskTaken(who) => vec![quiet(words.told_desk_taken(&who))],
        WorldSaid::DeskOutside => vec![quiet(words.told_desk_outside().to_string())],
    })
}
