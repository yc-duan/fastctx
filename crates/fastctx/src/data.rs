//! Manage storage and sync without opening a graphical interface.

mod legacy;
mod scratch;
mod storage;

use std::io::{BufRead as _, IsTerminal as _, Write as _};

use fastctx_types::data::{
    ConversationSpace, CopiesOf, DataCall, DataReply, DeletionOutcome, Group, HostRecord, Space,
};
use fastctx_types::{Call, Reply};
use jiff::Timestamp;

#[derive(clap::Args)]
pub struct DataArgs {
    #[command(subcommand)]
    command: Option<DataCommand>,
}

impl DataArgs {
    /// Local recovery must also work before the new service is installed.
    pub fn local_recovery(&self) -> bool {
        matches!(self.command, Some(DataCommand::Legacy(_)))
    }
}

#[derive(clap::Subcommand)]
enum DataCommand {
    /// Manage the signed-in account's storage, devices, files and conversation history.
    Storage(storage::Args),
    /// List this computer’s 0.x jobs, or recover a job’s retained output.
    Legacy(legacy::Args),
    /// Review working folders, clear selected ones or set the lifetime of remote work.
    Scratch(scratch::Args),
    /// How the account's conversations and files keep in step across its
    /// machines over the last hours: what each machine has, lacks, and
    /// where it stands.
    Sync {
        #[arg(long, default_value_t = 24)]
        hours: u32,
        /// The account, logged in on this computer.
        #[arg(long = "as")]
        account: Option<fastctx_types::AccountName>,
        /// The network, where this computer is on several.
        #[arg(long)]
        hub: Option<fastctx_types::HubName>,
        /// The machine whose line is drawn in full.
        #[arg(long)]
        machine: Option<fastctx_types::MachineName>,
    },
    /// List the conversations this machine keeps, the largest first, and
    /// what everything here takes. The same as `fastctx data`.
    List {
        /// Order them by size, or by when they were last active.
        #[arg(long, value_enum, default_value_t = Order::Size)]
        sort: Order,
        /// Print what the node answered, as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Delete conversations that live here, including their history and
    /// any originals that lose their last use. See `storage clear` for local caches.
    Delete {
        #[arg(required = true)]
        names: Vec<String>,
        /// Delete without asking first.
        #[arg(long)]
        yes: bool,
    },
    /// Show how many days the full output of a command is kept after the
    /// model got its answer, or set it: 1, 3, 7, 14 or 30.
    Output { days: Option<u32> },
    /// Empty what this machine keeps as viewing cache.
    ClearCache,
    /// Inspect history copies. Use `storage` for account-wide settings.
    /// Older networks can still switch between full history and on demand here.
    Copies {
        /// Take in all of this account's copies here.
        #[arg(long, value_name = "ACCOUNT", conflicts_with_all = ["pause", "auto"])]
        on: Option<String>,
        /// Take in only those of this account's copies read here lately.
        #[arg(long = "used", visible_alias = "pause", value_name = "ACCOUNT", conflicts_with = "auto")]
        pause: Option<String>,
        /// Remove this device’s legacy override.
        #[arg(long, value_name = "ACCOUNT")]
        auto: Option<String>,
        /// Let go the copies held here of this account's conversations that
        /// live elsewhere, every reader of each here taking in only those
        /// used: counted, and let go with --yes. The room comes back once
        /// the library is compacted.
        #[arg(long, value_name = "ACCOUNT", conflicts_with_all = ["on", "pause", "auto"])]
        clear: Option<String>,
        /// With --clear: let them go.
        #[arg(long, requires = "clear")]
        yes: bool,
        /// The hub the account is on, where this machine is on several.
        #[arg(long)]
        hub: Option<String>,
        /// Print what the node answered, as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Give back to the disk the room the asset library keeps from what was
    /// deleted, copies let go among it: compacted with this machine's node
    /// stopped for a few minutes. Linux only.
    Compact(crate::compact::CompactArgs),
    /// The conversations begun here that their hub will never take: their
    /// account was removed from it, or another of that name opened since.
    /// They are kept here until deleted (`fastctx data delete`).
    Undescribed {
        /// Print what the node answered, as JSON.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Order {
    Size,
    Activity,
}

pub fn run(args: DataArgs) -> anyhow::Result<()> {
    match args.command.unwrap_or(DataCommand::List { sort: Order::Size, json: false }) {
        DataCommand::Storage(args) => storage::run(args),
        DataCommand::Legacy(args) => legacy::run(args),
        DataCommand::Scratch(args) => scratch::run(args),
        DataCommand::Sync { hours, account, hub, machine } => {
            let whose = crate::targets::account(hub.as_ref(), account, None)?;
            crate::targets::ask_and_print(Call::SyncStatus { hub: whose.hub, account: whose.account, hours, machine })
        }
        DataCommand::ClearCache => {
            let Reply::Data(DataReply::CacheCleared { bytes }) = call(DataCall::ClearCache)? else {
                anyhow::bail!("the node answered something other than what it cleared");
            };
            println!("cache cleared, {} freed", size(bytes));
            Ok(())
        }
        DataCommand::List { sort, json } => {
            let mut space = list()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&space)?);
                return Ok(());
            }
            if let Order::Activity = sort {
                space.conversations.sort_by(|a, b| b.last_activity.cmp(&a.last_activity));
            }
            print!("{}", render(&space, Timestamp::now()));
            Ok(())
        }
        DataCommand::Delete { names, yes } => delete(names, yes),
        DataCommand::Copies { on, pause, auto, clear, yes, hub, json } => match clear {
            Some(account) => clear_copies(account, hub, yes, json),
            None => copies(on, pause, auto, hub, json),
        },
        DataCommand::Compact(args) => crate::compact::run(args),
        DataCommand::Undescribed { json } => {
            let Reply::Data(DataReply::Undescribed { scopes }) = call(DataCall::Undescribed)? else {
                anyhow::bail!("the node answered something other than its undescribed scopes");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&scopes)?);
                return Ok(());
            }
            if scopes.is_empty() {
                println!("no conversation begun here is kept as one its hub will never take");
                return Ok(());
            }
            for scope in &scopes {
                println!(
                    "{}  {}  since {}  {}{}",
                    scope.conversation,
                    scope.scope,
                    scope.at.strftime("%Y-%m-%d %H:%M"),
                    scope.why,
                    if scope.kept { "" } else { "  (the conversation is not kept here)" }
                );
            }
            println!("each is kept here until deleted: `fastctx data delete <conversation>`");
            Ok(())
        }
        DataCommand::Output { days } => {
            let Reply::Data(DataReply::OutputDays { days, output_retention }) = call(DataCall::OutputDays { days })?
            else {
                anyhow::bail!("the node answered something other than the days");
            };
            if output_retention.as_deref() == Some("unlimited") {
                println!("full command output is kept indefinitely");
            } else {
                println!("full command output is kept {days} days after the model got its answer");
            }
            Ok(())
        }
    }
}

fn list() -> anyhow::Result<Space> {
    match call(DataCall::List { kept: false })? {
        Reply::Data(DataReply::Listed(space)) => Ok(*space),
        _ => anyhow::bail!("the node answered something other than what it keeps"),
    }
}

fn call(call: DataCall) -> anyhow::Result<Reply> {
    Ok(crate::ask::call(Call::Data(call))?.0)
}

fn copied(reply: Reply) -> anyhow::Result<Vec<CopiesOf>> {
    match reply {
        Reply::Data(DataReply::Copies { accounts }) => Ok(accounts),
        _ => anyhow::bail!("the node answered something other than its accounts' copies"),
    }
}

/// The one hub `account` is logged in here on, as `hub` narrows it.
fn hub_of(accounts: &[CopiesOf], account: &str, hub: Option<String>) -> anyhow::Result<String> {
    let hubs: Vec<String> = accounts
        .iter()
        .filter(|one| one.account == account && hub.as_ref().is_none_or(|hub| *hub == one.hub))
        .map(|one| one.hub.clone())
        .collect();
    match hubs.as_slice() {
        [one] => Ok(one.clone()),
        [] => {
            anyhow::bail!("{account} is not logged in here{}", hub.map(|hub| format!(" on {hub}")).unwrap_or_default())
        }
        _ => anyhow::bail!("{account} is logged in here on several hubs; say which with --hub"),
    }
}

fn clear_copies(account: String, hub: Option<String>, apply: bool, json: bool) -> anyhow::Result<()> {
    let accounts = copied(call(DataCall::Copies)?)?;
    let hub = hub_of(&accounts, &account, hub)?;
    let Reply::Data(DataReply::Cleared(cleared)) =
        call(DataCall::ClearCopies { hub, account: account.clone(), apply, only: None })?
    else {
        anyhow::bail!("the node answered something other than what it let go");
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&cleared)?);
        return Ok(());
    }
    if cleared.applied {
        println!("let go {} copies of {account}'s conversations, about {}", cleared.scopes, size(cleared.bytes));
        println!("their room comes back once this machine's library is compacted: `fastctx data compact --yes`");
    } else {
        println!(
            "{} copies of {account}'s conversations may be let go here, about {}; pass --yes to let them go",
            cleared.scopes,
            size(cleared.bytes)
        );
    }
    for (scope, why) in &cleared.kept {
        println!("  kept {scope}: {why}");
    }
    if let Some(why) = &cleared.failed {
        println!("then it stopped, the rest left as they were: {why}");
    }
    Ok(())
}

fn copies(
    on: Option<String>,
    pause: Option<String>,
    auto: Option<String>,
    hub: Option<String>,
    json: bool,
) -> anyhow::Result<()> {
    let mut accounts = copied(call(DataCall::Copies)?)?;
    let asked = on
        .map(|account| (account, Some(true), false))
        .or(pause.map(|account| (account, Some(false), false)))
        .or(auto.map(|account| (account, None, true)));
    if let Some((account, on, auto)) = asked {
        let hub = hub_of(&accounts, &account, hub)?;
        // Back to automatic, sent with the tier its network shows now: a
        // release that does not know `auto` keeps the tier as it is.
        let on = on.unwrap_or_else(|| {
            accounts.iter().find(|one| one.account == account && one.hub == hub).is_none_or(|one| one.on)
        });
        accounts = copied(call(DataCall::SetCopies { hub, account, on, auto })?)?;
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&accounts)?);
        return Ok(());
    }
    if accounts.is_empty() {
        println!("no account is logged in here");
    }
    for one in &accounts {
        if let Some(choice) = &one.selection {
            println!(
                "{} on {}  {}{}  {} individually kept  {} in cache",
                one.account,
                one.hub,
                storage::mode(choice.history),
                if choice.archive { " (history computer)" } else { "" },
                choice.pinned,
                size(one.paused_bytes)
            );
            continue;
        }
        let source = match one.source.as_deref() {
            Some("owner") => " (pinned)",
            Some("app") => " (legacy app setting)",
            _ => "",
        };
        println!(
            "{} on {}: {}{source}; conversations held here and taken in no more: {} (about {})",
            one.account,
            one.hub,
            if one.on { "all taken in" } else { "only those read here lately taken in" },
            one.paused_scopes,
            size(one.paused_bytes)
        );
    }
    Ok(())
}

fn delete(names: Vec<String>, yes: bool) -> anyhow::Result<()> {
    if !yes {
        anyhow::ensure!(
            std::io::stdin().is_terminal(),
            "deleting cannot be undone; add --yes to delete without being asked"
        );
        let space = list()?;
        let mut asked = Vec::new();
        for name in &names {
            let Some(found) = space.conversations.iter().find(|one| one.name == *name) else {
                anyhow::bail!("nothing of {name} is kept on {}", space.machine);
            };
            asked.push(format!("  {}  {}", size(found.bytes), line(found, Timestamp::now())));
        }
        println!("These go from {} for good, with everything they keep here:", space.machine);
        println!("{}", asked.join("\n"));
        print!("Delete them? Type yes to delete: ");
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        if answer.trim() != "yes" {
            println!("nothing was deleted");
            return Ok(());
        }
    }
    let Reply::Data(DataReply::Deleted { deletions }) = call(DataCall::Delete { names })? else {
        anyhow::bail!("the node answered something other than what it deleted");
    };
    let mut failed = false;
    for deletion in deletions {
        match deletion.outcome {
            DeletionOutcome::Deleted { bytes, finishing: None } => {
                println!("{}: deleted, {} freed", deletion.name, size(bytes))
            }
            DeletionOutcome::Deleted { bytes, finishing: Some(why) } => {
                println!(
                    "{}: deleted, {} going; the rest is cleared in the background: {why}",
                    deletion.name,
                    size(bytes)
                )
            }
            DeletionOutcome::Refused { why } => {
                failed = true;
                println!("{}: not deleted: {why}", deletion.name);
            }
            DeletionOutcome::Failed { why } => {
                failed = true;
                println!("{}: deleting stopped: {why}", deletion.name);
            }
        }
    }
    anyhow::ensure!(!failed, "not everything named was deleted");
    Ok(())
}

fn render(space: &Space, now: Timestamp) -> String {
    let kinds = &space.kinds;
    let mut text = format!("{} keeps {} on {}, in {}\n", "fastctx", size(space.root_bytes), space.machine, space.root);
    let unknown = fastctx_types::data::LocalSpace::default();
    let extra = space.local.as_ref().unwrap_or(&unknown);
    if let Some(available) = extra.available {
        text.push_str(&format!(
            "{} available on disk, {} in use including external records\n",
            size(available),
            size(space.root_bytes.saturating_add(kinds.host_records))
        ));
    }
    let rows = [
        ("originals", extra.originals),
        ("library", extra.library),
        ("conversations", kinds.conversations.saturating_sub(extra.originals).saturating_sub(extra.library)),
        ("working files", extra.scratch),
        ("command output", kinds.command_output.saturating_sub(extra.scratch)),
        ("cache", kinds.cache),
        ("program", kinds.program),
        ("other", kinds.other),
    ];
    for (name, bytes) in rows {
        text.push_str(&format!("  {name:<15} {:>10}\n", size(bytes)));
    }
    if let Some(unread) = &space.unread {
        text.push_str(&format!(
            "{} entries missing from these totals. {}\n",
            unread.entries,
            unread.first.as_deref().unwrap_or_default()
        ));
    }
    for issue in &extra.issues {
        text.push_str(&format!("not counted: {issue}\n"));
    }
    if kinds.host_records > 0 {
        text.push_str(&format!(
            "and {} the agents keep of these conversations, in their own directories\n",
            size(kinds.host_records)
        ));
    }
    if space.output_retention.as_deref() == Some("unlimited") {
        text.push_str("full command output is kept indefinitely\n");
    } else {
        text.push_str(&format!(
            "full command output is kept {} days after the model got its answer\n",
            space.output_days
        ));
    }
    for login in &space.claude_logins {
        let whose =
            login.home.as_deref().map_or_else(|| "Claude Code".to_string(), |home| format!("Claude Code ({home})"));
        match (login.days, &login.unreadable) {
            (Some(days), _) => text.push_str(&format!(
                "{whose} deletes sessions untouched for {days} days{}\n",
                if login.set { "" } else { " (its default)" }
            )),
            (None, Some(why)) => text.push_str(&format!("{whose}: how long it keeps sessions is unknown: {why}\n")),
            (None, None) => {}
        }
    }
    for (group, title) in
        [(Group::Listed, "listed"), (Group::Removed, "removed"), (Group::Elsewhere, "from other machines")]
    {
        let ones: Vec<&ConversationSpace> = space.conversations.iter().filter(|one| one.group == group).collect();
        if ones.is_empty() {
            continue;
        }
        text.push_str(&format!("\n{title}\n"));
        for one in ones {
            text.push_str(&format!("  {:>10}  {}\n", size(one.bytes), line(one, now)));
            let host = match &one.parts.host {
                HostRecord::None => None,
                HostRecord::Kept { bytes, .. } => Some(format!("its agent's record {}", size(*bytes))),
                HostRecord::GoneByClaude { days: Some(days), .. } => {
                    Some(format!("Claude Code deleted its record, as it does after {days} days untouched"))
                }
                HostRecord::GoneByClaude { days: None, .. } => Some("Claude Code deleted its record".to_string()),
                HostRecord::Missing { .. } => Some("its agent's record is not where its agent keeps it".to_string()),
            };
            let mut parts = vec![
                format!("records {}", size(one.parts.records)),
                format!("command output {}", size(one.parts.command_output)),
            ];
            parts.extend(host);
            text.push_str(&format!("              {}\n", parts.join(" · ")));
            if let Some(held) = &one.held {
                text.push_str(&format!("              cannot be deleted now: {held}\n"));
            }
        }
    }
    text
}

fn line(one: &ConversationSpace, now: Timestamp) -> String {
    let mut words = vec![one.name.clone(), agent(one.agent.as_str()).to_string()];
    if let Some(title) = &one.title {
        words.push(format!("\"{title}\""));
    }
    if one.unopened {
        words.push("files attached, never sent".to_string());
    }
    if let Some(town) = &one.town {
        words.push(format!("project {town}"));
    }
    if one.group == Group::Elsewhere {
        words.push(match &one.lives_on {
            Some(machine) => format!("lives on {machine}"),
            None => "its machine is unknown".to_string(),
        });
    }
    if let Some(at) = one.last_activity {
        let ago = now.as_second().saturating_sub(at.as_second()).max(0) as u64;
        words.push(format!("active {} ago", fastctx_hands::told::duration(ago)));
    }
    words.join("  ")
}

fn agent(agent: &str) -> &str {
    match agent {
        "codex" => "Codex",
        "claude" => "Claude Code",
        other => other,
    }
}

fn size(bytes: u64) -> String {
    crate::copy::size(bytes)
}
