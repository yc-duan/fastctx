//! Assistance limits use the committed eight-day spending index, without rereading files.
use super::ledger::Book;
use super::reckoning::{Reckoned, quota};
use crate::Node;
use fastctx_net::directory::Assist;
use fastctx_types::access::HubAccount;
use fastctx_types::residents::About;
use fastctx_types::usage::Usd;
use jiff::{SignedDuration, Timestamp};
use std::path::PathBuf;
use std::sync::Arc;

const WEEK: SignedDuration = SignedDuration::from_hours(7 * 24);
/// A login's week where its owner set none, in quota dollars (用户
/// 2026-11-15: 默认3000刀).
pub(crate) const DEFAULT_WEEK: Usd = Usd(3_000_000_000);
/// The part of a login's week Fable may use, all who use it together, the
/// owner too, in percent (用户 2026-11-15: 线，我们定50%): Fable's own
/// allowance in the vendor's accounting, which no reading tells.
pub(super) const FABLE_LINE: u64 = 50;

#[derive(Clone)]
pub(crate) enum UsedUp {
    Weekly {
        allowance: Usd,
        until: Timestamp,
    },
    Daily {
        allowance: Usd,
        until: Timestamp,
    },
    FiveHour {
        share: u8,
        until: Option<Timestamp>,
    },
    Unavailable,
    Subscription,
    Unpriced,
    Fable {
        allowance: Usd,
        until: Timestamp,
    },
    /// The whole login's Fable reached its line: everyone's Fable waits,
    /// the owner's too.
    FableLine {
        allowance: Usd,
        until: Timestamp,
    },
    /// A pause of the use of the login it holds, every model, until the pause
    /// is let go (`risk`): one an event of Claude's safety classifier set, or
    /// a holder.
    Paused {
        event: bool,
    },
    /// The conversation is sealed: every model, for good (`risk`).
    Sealed,
    /// The conversation's work stopped for good, the conversation it worked
    /// for sealed: every model, for good (`risk`).
    Stopped,
}
impl UsedUp {
    pub(super) fn until(&self) -> Timestamp {
        match self {
            Self::Weekly { until, .. }
            | Self::Daily { until, .. }
            | Self::Fable { until, .. }
            | Self::FableLine { until, .. } => *until,
            Self::FiveHour { until, .. } => until.unwrap_or(Timestamp::MAX),
            Self::Unavailable
            | Self::Subscription
            | Self::Unpriced
            | Self::Paused { .. }
            | Self::Sealed
            | Self::Stopped => Timestamp::MAX,
        }
    }
    pub(crate) fn expires(&self) -> Option<Timestamp> {
        (self.until() != Timestamp::MAX).then(|| self.until())
    }
    pub(super) fn fable(&self) -> bool {
        matches!(self, Self::Fable { .. } | Self::FableLine { .. })
    }
    pub(crate) fn applies(&self, model: Option<&str>) -> bool {
        !self.fable() || model.is_some_and(fastctx_hosts::claude::pricing::is_fable)
    }
    /// What the hold says, to the account it holds, or to everyone who uses
    /// the login where it holds them all.
    pub(crate) fn said(&self, account: Option<&HubAccount>) -> String {
        let dollars = |usd: &Usd| usd.0 as f64 / 1_000_000.0;
        if let Self::FableLine { allowance, until } = self {
            return format!(
                "this login's Fable has used its line, half the login's week (${:.2}), shared by everyone who uses it; Fable waits until {}, its other models go on",
                dollars(allowance),
                until.strftime("%Y-%m-%d %H:%M UTC")
            );
        }
        if let Self::Paused { event } = self {
            return crate::risk::said(account, *event);
        }
        if matches!(self, Self::Sealed) {
            return format!("this conversation {}", crate::risk::SEALED);
        }
        if matches!(self, Self::Stopped) {
            return format!("this conversation {}", crate::risk::STOPPED);
        }
        let Some(account) = account else {
            return "this login's usage holds this conversation; what is for it waits".into();
        };
        if matches!(self, Self::Subscription) {
            return "Codex assistance is waiting for a supported ChatGPT subscription on this login".into();
        }
        if matches!(self, Self::Unpriced) {
            return "Codex has no quota rate for this model; choose a priced model for this assistance".into();
        }
        if matches!(self, Self::Unavailable) {
            return "this login's usage ledger cannot be checked; assistance is paused until accounting recovers"
                .into();
        }
        if let Self::FiveHour { share, until: None } = self {
            return format!(
                "this login's five-hour window is past the {share}% assistance limit; assistance waits for a new reading because its reset time is unknown"
            );
        }
        if let Self::Fable { allowance, until } = self {
            return format!(
                "the Fable allowance of ${:.2} this login gives {} is used up until {}; its other models go on",
                dollars(allowance),
                account.account,
                until.strftime("%Y-%m-%d %H:%M UTC")
            );
        }
        let what = match self {
            Self::Weekly { allowance, .. } => format!(
                "the weekly allowance of ${:.2} this login gives {} is used up",
                dollars(allowance),
                account.account
            ),
            Self::Daily { allowance, .. } => format!(
                "the daily allowance of ${:.2} this login gives {} is used up",
                dollars(allowance),
                account.account
            ),
            Self::FiveHour { share, .. } => {
                format!("this login's five-hour window is past the {share}% it assists {} up to", account.account)
            }
            Self::Fable { .. }
            | Self::FableLine { .. }
            | Self::Unavailable
            | Self::Subscription
            | Self::Unpriced
            | Self::Paused { .. }
            | Self::Sealed
            | Self::Stopped => unreachable!(),
        };
        format!("{what} until {}; what is for it waits until then", self.until().strftime("%Y-%m-%d %H:%M UTC"))
    }
}

pub(super) fn assistance(
    node: &Node,
    about: &About,
    account: &HubAccount,
) -> Result<Option<Assist>, fastctx_types::ipc::Failure> {
    let Some(link) = node.link_of(&account.hub) else { return Ok(None) };
    let view = link.view();
    let Some(here) = view.me().map(|member| member.name.clone()) else { return Ok(None) };
    if view.logged_in(&here, &account.account) || view.rights(&account.account, &here).hands {
        return Ok(None);
    }
    crate::homes::assistance(node, &view, &account.account, &here, &about.host.agent, about.home.as_deref())
}

/// The directory of the login `about` is in.
pub(crate) fn login(node: &Node, about: &About) -> Option<PathBuf> {
    about.home.clone().or_else(|| default_login(node, about.host.agent.as_str()))
}

/// The login a conversation of `agent` that names none works in.
pub(crate) fn default_login(node: &Node, agent: &str) -> Option<PathBuf> {
    match agent {
        "claude" => super::claude_default(),
        "codex" => Some(node.codex.default().config_home().to_path_buf()),
        _ => None,
    }
}

/// What the whole of a Claude Code login used with Fable this week, as its
/// line counts it.
pub(super) struct FableSpent {
    /// What was spent, in quota dollars, as it counts after the resets made
    /// by hand.
    pub spent: Usd,
    /// The line.
    pub allowance: Usd,
    /// Until when the line holds Fable back, where it does now.
    pub until: Option<Timestamp>,
}

/// What the whole login used with Fable this week against its line: its
/// booked charges, of this week where a reading of the vendor's told it,
/// else of the last seven days.
pub(super) fn whole_fable(book: &Book, reckoned: &Reckoned, now: Timestamp) -> FableSpent {
    let (week, allowance) = (reckoned.week, Usd(reckoned.figure.0 / 100 * FABLE_LINE));
    let fable: Vec<_> = book
        .recent
        .iter()
        .filter(|charge| charge.fable && charge.at <= now)
        .map(|charge| (charge.at, quota(charge)))
        .collect();
    if week.window {
        let spent = fable
            .iter()
            .filter(|(at, _)| *at >= week.start)
            .fold(Usd::ZERO, |sum, (at, usd)| sum.saturating_add(reckoned.counted(*at, *usd)));
        FableSpent { spent, allowance, until: (spent >= allowance).then_some(week.end) }
    } else {
        let spent =
            fable.iter().filter(|(at, _)| *at > now - WEEK).fold(Usd::ZERO, |sum, (_, usd)| sum.saturating_add(*usd));
        FableSpent { spent, allowance, until: rolling(&fable, allowance, WEEK, now) }
    }
}

/// Unbooked balances, distributed in the same way as committed charges.
pub(super) fn outstanding(book: &Book) -> Vec<super::recent::Charge> {
    let balances = book.balances().into_iter().flat_map(|row| {
        let at = row.at();
        row.uses().into_iter().filter_map(move |(who, usage)| {
            let fable = fastctx_hosts::claude::pricing::is_fable(&usage.model)
                && usage.call.as_ref().is_none_or(|call| call.observed);
            Some(super::recent::Charge { at, who, fable, credits: usage.credits(), usd: usage.usd? })
        })
    });
    balances.collect()
}

pub(super) fn rolling(
    costs: &[(Timestamp, Usd)],
    allowance: Usd,
    span: SignedDuration,
    now: Timestamp,
) -> Option<Timestamp> {
    let within: Vec<_> = costs.iter().filter(|(at, _)| *at > now - span).collect();
    let mut spent = within.iter().fold(Usd::ZERO, |sum, (_, usd)| sum.saturating_add(*usd));
    if spent < allowance {
        return None;
    }
    for (at, usd) in within {
        spent = spent.saturating_sub(*usd);
        if spent < allowance {
            return Some(*at + span);
        }
    }
    Some(now + span)
}

/// Looks at the holds of the login `dir` of `agent` again, as a pause of a
/// subject's use of it was set or let go: heavy work, done on a thread that
/// may block.
pub(crate) async fn recheck(node: &Arc<Node>, agent: &fastctx_types::AgentName, dir: &std::path::Path) {
    let (node, agent, dir) = (node.clone(), agent.to_string(), dir.to_path_buf());
    fastctx_platform::task::blocking(move || super::hold::refresh(&node, Some((&agent, &dir)))).await;
}

/// All conversations are checked, including idle roots with busy background
/// agents: heavy work, done on a thread that may block.
pub(crate) async fn after_reading(node: &Arc<Node>, agent: &str, dir: &std::path::Path) {
    if agent == "codex"
        && let Some(watching) = node.usage.watching.get(&crate::homes::key(dir))
    {
        watching.send_replace(());
    }
    // What the login's row in the list of logins says of its usage is read
    // anew behind this.
    crate::logins::usage_read(node, agent, dir);
    let (node, agent, dir) = (node.clone(), agent.to_string(), dir.to_path_buf());
    fastctx_platform::task::blocking(move || super::hold::refresh(&node, Some((&agent, &dir)))).await;
}
