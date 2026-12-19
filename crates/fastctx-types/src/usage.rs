//! What an agent's login was used for (`world-agent-logins.md`, 用量): for
//! each account its conversations worked for, the tokens of each kind by
//! the hour and, for Claude Code, what its own cost ledger said they cost;
//! what the current week went to, by model and by kind, in all and for each
//! account; the login's reset weeks over the year, with who used how much in
//! each; and the login's usage windows as they were read through the week.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::access::HubAccount;
use crate::agents::LimitWindow;

/// An amount in US dollars, in millionths of a dollar: what Claude Code's
/// cost ledger says, summed without rounding, and the weekly allowance an
/// assistance gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Usd(pub u64);

impl Usd {
    pub const ZERO: Usd = Usd(0);

    /// From a host's dollar figure; none for one that is not a finite,
    /// non-negative amount.
    pub fn from_dollars(dollars: f64) -> Option<Usd> {
        (dollars.is_finite() && dollars >= 0.0).then(|| Usd((dollars * 1_000_000.0).round() as u64))
    }

    pub fn saturating_add(self, other: Usd) -> Usd {
        Usd(self.0.saturating_add(other.0))
    }

    pub fn saturating_sub(self, other: Usd) -> Usd {
        Usd(self.0.saturating_sub(other.0))
    }
}

/// The tokens of one stretch of use, by kind. Input is what was neither read
/// from the prompt cache nor written to it; reasoning is Codex's, counted
/// apart from its other output; Claude Code's thinking is in its output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub input: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_read: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_write: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub output: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub reasoning: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
            .saturating_add(self.output)
            .saturating_add(self.reasoning)
    }

    pub fn add(&mut self, other: &Tokens) {
        self.input = self.input.saturating_add(other.input);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
    }
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// A login's use as one reader may see it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageReport {
    /// The accounts its conversations worked for; `None` is the user of the
    /// machine itself, whose own sessions work for whoever is logged in
    /// there. One the login assists sees only itself.
    pub people: Vec<UsagePerson>,
    /// Each hour anyone here used it over the last year, oldest first.
    pub hours: Vec<UsageHour>,
    /// Present only for a client that requested conditional history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<UsageHistory>,
    /// The week the login's own seven-day window is in, and what went on in
    /// it.
    pub week: UsageWeek,
    /// The login's usage windows as read through that week, oldest first;
    /// none to an account the login only assists, which does not see its
    /// account's windows.
    pub readings: Vec<UsageReading>,
    /// The weeks of the login's own seven-day window its readings recorded
    /// over the year, oldest first, the current week last, with what each
    /// person used in each; none where no reading had that window. Older
    /// nodes do not say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weeks: Vec<UsageSpan>,
    /// Confirmed weekly resets, newest first, visible only to the login's
    /// owner. Absence means this reader is not its owner or the node is older.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets: Option<Vec<UsageReset>>,
    /// What a Claude Code login's week is reckoned to hold, which shares
    /// and its Fable line are parts of. Absent for Codex, for a ledger put
    /// together from copies, and from an older node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reckoning: Option<UsageReckoning>,
}

/// A verified prefix of the hours for this reader. When omitted from
/// the reply it must be supplied by the client with the same digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageHistory {
    pub digest: String,
    pub rows: u32,
    pub reused: bool,
}

impl UsageReport {
    /// Only what the usage pages draw: not every reading of the week, which
    /// is most of a report, and not the weeks the readings recorded where
    /// the week is reckoned, which then tells its own.
    pub fn lean(&mut self) {
        self.readings.clear();
        if self.reckoning.is_some() {
            self.weeks.clear();
        }
    }
}

/// What a login's week is reckoned to hold, in quota dollars (a request's
/// API price, Fable's two and a half times): what its owner expects, how far
/// a week's figure may stand from that, and this week's figure, fixed within
/// that reach as the week began from what the week before came to (用户
/// 2026-11-19: 波动器，只允许在极小范围波动). Everyone who uses the login is
/// told these three.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageReckoning {
    /// What its owner expects a week to hold.
    pub base: Usd,
    /// How far a week's figure may stand from it, in percent either way.
    pub swing: u8,
    /// This week's figure.
    pub week: Usd,
    /// Whose week it is, to one who may reset it: a name for the vendor's
    /// account the login is in that tells nothing of it. A reset asked of
    /// the week as it was looked at is refused once the login is in another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    /// The weeks measured, oldest first; to the login's owner and to one who
    /// manages it with them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weeks: Vec<UsageMeasured>,
    /// The resets of a week's usage made by hand, newest first; to the
    /// login's owner alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets: Option<Vec<UsageHandReset>>,
}

/// What one week of the login's own window came to: the quota dollars the
/// ledger kept between the week's first reading and its last, over how far
/// the window's reading rose between them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageMeasured {
    pub start: Timestamp,
    pub end: Timestamp,
    pub spent: Usd,
    /// How far the reading rose, in tenths of a percent.
    pub rise_tenths: u32,
    /// What a whole week comes to at that rate; none where the reading rose
    /// too little to say, and the figure before stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub came_to: Option<Usd>,
}

/// A week's usage reset by hand, by one who may manage the login: everyone's
/// use of the week until then counts as `to` over `from` of what it was,
/// Fable's alike (用户 2026-11-19: 用量全重置和用量重置到百分之多少). The
/// ledger itself is unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageHandReset {
    /// What its maker named it, so that one given twice is made once.
    pub id: String,
    pub at: Timestamp,
    /// The end of the week it was made in.
    pub week_end: Timestamp,
    /// The week's figure then.
    pub figure: Usd,
    /// What everyone had used of the week until then, as it then counted,
    /// in quota dollars, and what that counts as from then on.
    pub from: Usd,
    pub to: Usd,
    /// The same of the week's figure, in tenths of a percent.
    pub from_tenths: u32,
    pub to_tenths: u32,
    /// The account that made it; none for the machine's own user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When it was taken back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undone: Option<Timestamp>,
}

/// What a person's use of the week counts as, in quota dollars, after the
/// resets made by hand in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageCounted {
    /// All its models, Fable's at two and a half times its price.
    pub week: Usd,
    /// The part of that which is Fable's.
    pub fable: Usd,
}

/// A recorded start of weekly accounting. Confirmation never deletes use;
/// it changes the weekly boundary for the login and every assisted account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageReset {
    pub window: String,
    pub since: Timestamp,
    pub confirmed_at: Timestamp,
    pub resets_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_used_tenths: Option<u32>,
    pub used_tenths: u32,
    pub source: UsageResetSource,
}

/// How the boundary was established. Older records do not identify whether
/// a person or the earlier detector confirmed them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageResetSource {
    Automatic,
    Scheduled,
    Recorded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsagePerson {
    pub account: Option<HubAccount>,
    /// What it used in the week, as its weekly allowance counts it.
    pub week: UsageSum,
    /// What it used over the last 24 hours, as its daily allowance counts
    /// it. Older nodes do not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<UsageSum>,
    /// What it used on Fable models in this week. Older nodes do not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fable: Option<UsageSum>,
    /// What its week went to. Older nodes do not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went: Option<WeekUse>,
    /// What its week counts as against the week's figure; where the report
    /// has a reckoning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counted: Option<UsageCounted>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSum {
    pub tokens: u64,
    /// Part of the API value charged to credits outside the subscription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits: Option<Usd>,
    /// None where the agent keeps no cost ledger (Codex).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd: Option<Usd>,
}

impl UsageSum {
    pub fn add_credits(&mut self, usd: Usd) {
        self.credits = Some(self.credits.unwrap_or_default().saturating_add(usd));
    }

    pub fn add(&mut self, tokens: u64, usd: Option<Usd>) {
        self.tokens = self.tokens.saturating_add(tokens);
        if let Some(usd) = usd {
            self.usd = Some(self.usd.unwrap_or(Usd::ZERO).saturating_add(usd));
        }
    }
}

/// One hour's use for one person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageHour {
    /// The hour's start, or the weekly boundary that split it.
    pub at: Timestamp,
    /// Its place in `people`.
    pub person: u32,
    #[serde(flatten)]
    pub sum: UsageSum,
    /// What of its dollars went to Fable models. Older nodes do not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fable: Option<Usd>,
}

/// One week of the login's own seven-day window: a week back from a reset a
/// reading had, ended sooner where the next week began sooner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSpan {
    pub start: Timestamp,
    pub end: Timestamp,
    /// How much of the seven-day window the login's account had used by
    /// the week's highest reading, in tenths of a percent; none to an account
    /// the login only assists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_tenths: Option<u32>,
    /// What each person who used the login in it used, by their place in
    /// `people`.
    pub used: Vec<UsageShare>,
}

/// One person's use of a week.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageShare {
    /// Its place in `people`.
    pub person: u32,
    #[serde(flatten)]
    pub sum: UsageSum,
    /// Their part of what the account used of the week's window, in tenths
    /// of a percent: the window's use shared out by what each person used
    /// as Fastctx counted it, Claude Code's dollars or Codex's tokens at
    /// list-price weights. None where the week has no reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_tenths: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageWeek {
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
    /// Whether the week is the login's own seven-day window as last read;
    /// otherwise it is the seven days up to now.
    pub window: bool,
    #[serde(flatten)]
    pub went: WeekUse,
}

/// What a week's use went to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeekUse {
    /// Each model it went to, the most first.
    pub models: Vec<ModelUse>,
    /// The tokens of each kind, and for Claude Code what each kind cost at
    /// its models' list prices, scaled to what the ledger says all cost.
    pub tokens: Tokens,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds_usd: Option<KindsUsd>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelUse {
    pub model: String,
    #[serde(flatten)]
    pub sum: UsageSum,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindsUsd {
    pub input: Usd,
    pub cache_read: Usd,
    pub cache_write: Usd,
    pub output: Usd,
}

/// The login's usage windows as one reading had them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageReading {
    pub at: Timestamp,
    pub windows: Vec<LimitWindow>,
}
