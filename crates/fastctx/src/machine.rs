//! `fastctx machine`: how one machine is doing, the memory it keeps free,
//! and how long the conversations on it are kept.

use clap::{Args, Subcommand};
use fastctx_types::access::Written;
use fastctx_types::conversation_retention::RetentionAsk;
use fastctx_types::{AccountName, Call, HubName, Reply};

#[derive(Args)]
pub struct MachineArgs {
    #[command(subcommand)]
    command: MachineCommand,
}

#[derive(Subcommand)]
enum MachineCommand {
    /// What the conversations on it did over the last hours, as its
    /// activity page shows: each deed, the newest first.
    Book {
        machine: Option<Written>,
        #[arg(long, default_value_t = 24)]
        hours: u32,
        #[arg(long, default_value_t = 200)]
        limit: u32,
        /// Only changed files. The limit applies to paths, and scripts are omitted.
        #[arg(long)]
        files: bool,
        /// Limit file changes to this exact path in the activity book.
        #[arg(long, requires = "files")]
        path: Option<String>,
        /// The previous page's files.next value as JSON.
        #[arg(long, requires = "files")]
        before: Option<String>,
    },
    /// The copies it holds of an account's conversations living elsewhere:
    /// take them all in, only those used, or as decided by whether the app
    /// came to its front lately; or let them go (--yes to do it).
    Copies {
        machine: Written,
        #[arg(long, value_name = "ACCOUNT", conflicts_with_all = ["used", "auto", "clear"])]
        on: Option<String>,
        #[arg(long, value_name = "ACCOUNT", conflicts_with_all = ["auto", "clear"])]
        used: Option<String>,
        #[arg(long, value_name = "ACCOUNT", conflicts_with = "clear")]
        auto: Option<String>,
        #[arg(long, value_name = "ACCOUNT")]
        clear: Option<String>,
        #[arg(long, requires = "clear")]
        yes: bool,
        /// The network, where this computer is on several.
        #[arg(long)]
        hub: Option<HubName>,
    },
    /// How it is doing now, as its page shows: processor, memory, disks,
    /// its connection and the World's work on it; this computer when none
    /// is named.
    Stats { machine: Option<Written> },
    /// The memory it keeps free, in megabytes, before it lets the sessions
    /// of idle conversations go; without a value, what it keeps now.
    Room {
        machine: Option<Written>,
        #[arg(value_name = "MB")]
        megabytes: Option<u64>,
    },
    /// How long conversations idle on it are kept, in days: as its owner,
    /// those of the owner's accounts and those it assists (`never` keeps
    /// them); as an assisted account, its own fewer days (`owner` follows
    /// the owner's). Without a change, the rule and when each goes.
    Retention {
        machine: Written,
        #[arg(long, value_name = "DAYS")]
        own: Option<String>,
        #[arg(long, value_name = "DAYS")]
        assisted: Option<String>,
        #[arg(long, value_name = "DAYS", conflicts_with_all = ["own", "assisted"])]
        mine: Option<String>,
        /// The account asked as, logged in on this computer.
        #[arg(long = "as")]
        by: Option<AccountName>,
        /// The network, where this computer is on several.
        #[arg(long)]
        hub: Option<HubName>,
    },
}

pub fn run(args: MachineArgs) -> anyhow::Result<()> {
    match args.command {
        MachineCommand::Book { machine, hours, limit, files, path, before } => {
            let to = jiff::Timestamp::now();
            let from = to - jiff::SignedDuration::from_hours(i64::from(hours));
            let before = before.as_deref().map(serde_json::from_str).transpose()?;
            let files = files.then_some(fastctx_types::activity_book::FileWindow { before, path, scripts: false });
            let query = fastctx_types::activity_book::BookQuery::Deeds { from, to, limit, files };
            crate::targets::ask_and_print(Call::Book { machine, query })
        }
        MachineCommand::Copies { machine, on, used, auto, clear, yes, hub } => {
            use fastctx_types::data::{CopiesAnswer, CopiesAsk};
            let hub = crate::targets::network(hub.as_ref())?.hub.to_string();
            // Back to automatic, sent with the tier it shows now: a release
            // that does not know `auto` keeps the tier as it is.
            let shown = |account: &str| -> anyhow::Result<bool> {
                let reply =
                    crate::ask::call(Call::MachineCopies { machine: machine.clone(), ask: CopiesAsk::Report })?.0;
                let Reply::MachineCopies(CopiesAnswer::Report { accounts }) = reply else {
                    anyhow::bail!("the machine answered something other than its copies")
                };
                Ok(accounts.iter().find(|one| one.hub == hub && one.account == account).is_none_or(|one| one.on))
            };
            let ask = match (on, used, auto, clear) {
                (Some(account), ..) => CopiesAsk::Set { hub, account, on: true, auto: false },
                (None, Some(account), ..) => CopiesAsk::Set { hub, account, on: false, auto: false },
                (None, None, Some(account), _) => {
                    let on = shown(&account)?;
                    CopiesAsk::Set { hub, account, on, auto: true }
                }
                (None, None, None, Some(account)) => CopiesAsk::Clear { hub, account, apply: yes, only: None },
                (None, None, None, None) => CopiesAsk::Report,
            };
            crate::targets::ask_and_print(Call::MachineCopies { machine, ask })
        }
        MachineCommand::Stats { machine } => {
            crate::targets::ask_and_print(Call::Stats { machine, after: None, seen: None })
        }
        MachineCommand::Room { machine, megabytes } => {
            let bytes = megabytes.map(|megabytes| megabytes.saturating_mul(1024 * 1024));
            match crate::ask::call(Call::MemoryRoom { machine, bytes })?.0 {
                Reply::MemoryRoom { bytes } => {
                    println!("{} MB is kept free", bytes / (1024 * 1024));
                    Ok(())
                }
                other => anyhow::bail!("the node answered something else: {other:?}"),
            }
        }
        MachineCommand::Retention { machine, own, assisted, mine, by, hub } => {
            let name = machine.name.clone();
            let account = crate::targets::account(hub.as_ref(), by, Some(&name))?;
            let days = |text: Option<String>, none: &str| -> anyhow::Result<Option<u32>> {
                match text.as_deref() {
                    Some(word) if word == none => Ok(None),
                    Some(number) => {
                        Ok(Some(number.parse().map_err(|_| anyhow::anyhow!("{number} is not a number of days"))?))
                    }
                    None => Ok(None),
                }
            };
            let ask = match (own, assisted, mine) {
                (None, None, None) => RetentionAsk::Read,
                (None, None, Some(mine)) => RetentionAsk::Mine { days: days(Some(mine), "owner")? },
                (own, assisted, _) => {
                    // What is not named stays as the rule has it.
                    let Reply::ConversationRetention(now) = crate::ask::call(Call::ConversationRetention {
                        machine: machine.clone(),
                        ask: RetentionAsk::Read,
                        account: Some(account.clone()),
                    })?
                    .0
                    else {
                        anyhow::bail!("the node did not answer the machine's rule")
                    };
                    let own_days = if own.is_some() { days(own, "never")? } else { now.rule.own_days };
                    let assisted_days =
                        if assisted.is_some() { days(assisted, "never")? } else { now.rule.assisted_days };
                    RetentionAsk::Owner { own_days, assisted_days }
                }
            };
            crate::targets::ask_and_print(Call::ConversationRetention { machine, ask, account: Some(account) })
        }
    }
}
