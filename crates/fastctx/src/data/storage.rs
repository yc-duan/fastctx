//! The command-line view of the same account settings used by both interfaces.

mod files;

use anyhow::{Context, Result};
use fastctx_client::{World, storage};
use fastctx_types::{
    AccountName, Address, HubName, MachineName, NoticeId,
    storage::{Conversation, Device, Files, History, View},
};

#[derive(clap::Args)]
pub(super) struct Args {
    /// The network name, when this device belongs to several.
    #[arg(long, global = true)]
    hub: Option<HubName>,
    /// A signed-in account.
    #[arg(long = "as", global = true)]
    account: Option<AccountName>,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Show the account defaults and every device's own selection.
    Show,
    /// Change the preferences specified, keeping the others.
    Set(Preferences),
    /// Change the local history range of one or more devices.
    Device {
        /// default, on-demand, recent (7 days), 3d, 7d, 30d, 90d or all.
        range: String,
        #[arg(required = true)]
        devices: Vec<MachineName>,
    },
    /// List readable conversations, their sources and what is cached here.
    History,
    /// Keep complete conversations on one device independently of its range.
    Pin {
        device: MachineName,
        /// Use resident@machine, as listed under history.
        #[arg(required = true)]
        conversations: Vec<Address>,
        /// Follow the device's normal setting again.
        #[arg(long)]
        remove: bool,
    },
    /// Count or clear cached history here. Other devices and originals are unaffected.
    Clear {
        /// Optionally limit to these conversations, as resident@machine.
        conversations: Vec<Address>,
        /// Apply the cleanup instead of showing the estimate.
        #[arg(long)]
        yes: bool,
    },
    /// List stored originals, their IDs and locations.
    Files,
    /// Keep originals even after the last linked conversation is deleted.
    Keep {
        #[arg(required = true)]
        ids: Vec<NoticeId>,
        /// Remove that protection. Unused originals are then deleted.
        #[arg(long)]
        remove: bool,
        /// Allow unused originals to be deleted.
        #[arg(long, requires = "remove")]
        yes: bool,
    },
    /// Move originals to another computer, preserving links.
    Move {
        computer: MachineName,
        #[arg(required = true)]
        ids: Vec<NoticeId>,
    },
    /// Save a verified copy to a new file on this device.
    Save { id: NoticeId, path: std::path::PathBuf },
    /// Add an original to a conversation draft without sending it.
    Attach { id: NoticeId, conversation: Address },
    /// Permanently delete originals, including the ones used by conversations.
    Delete {
        #[arg(required = true)]
        ids: Vec<NoticeId>,
        /// Delete after reviewing the affected files and uses.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Location {
    /// Use the sending computer for its own account. Phones use the storage computer.
    Sender,
    /// Send every new file to the storage computer.
    Designated,
}

#[derive(clap::Args)]
struct Preferences {
    #[arg(long, value_enum)]
    files: Option<Location>,
    /// Select the computer that receives new uploads.
    #[arg(long, conflicts_with = "automatic")]
    computer: Option<MachineName>,
    /// Choose an online storage computer automatically.
    #[arg(long)]
    automatic: bool,
    /// Always keep all readable conversation history on this computer.
    #[arg(long, conflicts_with = "no_archive")]
    archive: Option<MachineName>,
    /// Remove the dedicated history designation.
    #[arg(long)]
    no_archive: bool,
    /// Default history range for devices without an override.
    #[arg(long)]
    history: Option<String>,
    /// Expire eligible histories after this many days of inactivity (0 for no limit).
    #[arg(long)]
    cache_days: Option<u16>,
    /// Limit cached histories per device in MiB (0 for no limit).
    #[arg(long)]
    cache_mib: Option<u64>,
}

fn range(value: &str) -> Result<History> {
    Ok(match value {
        "on-demand" => History::OnDemand,
        "recent" | "7d" => History::Recent { days: 7 },
        "3d" | "30d" | "90d" => History::Recent { days: value.trim_end_matches('d').parse()? },
        "all" => History::All,
        _ => anyhow::bail!("choose on-demand, 3d, 7d, 30d, 90d or all"),
    })
}

pub(super) fn mode(history: History) -> String {
    match history {
        History::OnDemand => "on demand".into(),
        History::Recent { days } => format!("last {days} days"),
        History::All => "all history".into(),
    }
}

fn show(view: &View, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(view)?);
        return Ok(());
    }
    let p = &view.policy;
    println!("{} on {}", view.account, view.hub);
    if !view.supported {
        println!("update the hub to configure storage");
        return Ok(());
    }
    let by_key = |key: &String| view.devices.iter().find(|d| &d.id == key).map_or("unavailable", |d| d.name.as_str());
    let location = p.computer.as_ref().map_or_else(
        || format!("automatic ({})", view.default_computer.as_ref().map_or("none online", by_key)),
        |key| by_key(key).to_owned(),
    );
    println!(
        "files from computers: {}",
        match p.files {
            Files::Sender => "keep on sender",
            Files::Designated => "use storage computer",
        }
    );
    println!("storage computer: {location}");
    println!("history computer: {}", p.archive.as_ref().map_or("none", by_key));
    println!("default history: {}", mode(p.history));
    println!(
        "cache limits: {}, {}",
        p.cache_days.map_or_else(|| "no age limit".into(), |v| format!("{v} days")),
        p.cache_mib.map_or_else(|| "no size limit".into(), |v| format!("{v} MiB"))
    );
    for d in &view.devices {
        let pinned = p.pinned.get(&d.id).map_or(0, |set| set.len());
        let role = if p.archive.as_ref() == Some(&d.id) {
            " (history computer)"
        } else if p.devices.contains_key(&d.id) {
            ""
        } else {
            " (default)"
        };
        println!(
            "  {}{}  {}  {}  {}{role}  {pinned} pinned",
            d.name,
            if d.here { " (here)" } else { "" },
            if d.computer { "computer" } else { "device" },
            if d.online { "online" } else { "offline" },
            mode(p.history_on(&d.id))
        );
    }
    Ok(())
}

fn device<'a>(view: &'a View, name: &MachineName, computer: bool) -> Result<&'a Device> {
    view.devices
        .iter()
        .find(|d| d.name == *name && (!computer || d.computer))
        .with_context(|| format!("{name} is not an eligible device for this account"))
}

fn find<'a>(rows: &'a [Conversation], who: &Address) -> Result<&'a Conversation> {
    rows.iter()
        .find(|row| row.machine == who.machine && row.resident == who.resident)
        .with_context(|| format!("{} is not in this account's history", who.tag()))
}

pub(super) fn run(args: Args) -> Result<()> {
    let world = World::here()?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(execute(&world, args))
}

async fn execute(world: &World, args: Args) -> Result<()> {
    let Args { hub, account, json, command } = args;
    let view = storage::settings(world, hub, account).await?;
    let mut p = view.policy.clone();
    match command.unwrap_or(Command::Show) {
        Command::Show => return show(&view, json),
        Command::Set(changes) => {
            if let Some(where_) = changes.files {
                p.files = match where_ {
                    Location::Designated => Files::Designated,
                    Location::Sender => Files::Sender,
                };
            }
            if let Some(name) = changes.computer {
                p.computer = Some(device(&view, &name, true)?.id.clone());
            }
            if changes.automatic {
                p.computer = None;
            }
            if let Some(name) = changes.archive {
                p.archive = Some(device(&view, &name, true)?.id.clone());
            }
            if changes.no_archive {
                p.archive = None;
            }
            if let Some(value) = changes.history {
                p.history = range(&value)?;
            }
            if let Some(days) = changes.cache_days {
                p.cache_days = (days != 0).then_some(days);
            }
            if let Some(mib) = changes.cache_mib {
                p.cache_mib = (mib != 0).then_some(mib);
            }
        }
        Command::Device { devices, range: value } => {
            for name in devices {
                let id = &device(&view, &name, false)?.id;
                anyhow::ensure!(p.archive.as_ref() != Some(id), "remove {name} as the history computer first");
                if value == "default" {
                    p.devices.remove(id);
                } else {
                    p.devices.insert(id.clone(), range(&value)?);
                }
            }
        }
        Command::Pin { device: name, conversations, remove } => {
            let selected = p.pinned.entry(device(&view, &name, false)?.id.clone()).or_default();
            let entries = storage::histories(world, &view).await?;
            for who in conversations {
                let row = find(&entries, &who)?;
                if remove {
                    selected.remove(&row.key);
                } else {
                    selected.insert(row.key.clone());
                }
            }
        }
        Command::Clear { conversations, yes } => {
            let only = if conversations.is_empty() {
                None
            } else {
                let entries = storage::histories(world, &view).await?;
                let mut only = Vec::new();
                for who in conversations {
                    if let Some(key) = &find(&entries, &who)?.cached {
                        only.push(key.clone())
                    }
                }
                Some(only)
            };
            let mut result = storage::cached(world, &view, only, false).await?;
            if yes && result.scopes > 0 {
                result = storage::cached(world, &view, Some(result.keys), true).await?;
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{} cached conversations, about {}. {}",
                    result.scopes,
                    super::size(result.bytes),
                    if result.applied {
                        "Cleared locally."
                    } else if result.scopes > 0 {
                        "Add --yes to clear."
                    } else {
                        "Nothing to clear."
                    }
                );
                for (key, reason) in &result.kept {
                    println!("  {key} kept: {reason}");
                }
            }
            if let Some(reason) = result.failed {
                anyhow::bail!("{reason}")
            }
            return Ok(());
        }
        Command::History => {
            let entries = storage::histories(world, &view).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&entries)?);
            } else {
                for row in entries {
                    let state = if row.local {
                        "source"
                    } else if row.cached.is_some() {
                        "cached"
                    } else if row.readable {
                        "local copy"
                    } else {
                        "remote"
                    };
                    println!("{}@{}  {state}  {}  {}", row.resident, row.machine, super::size(row.bytes), row.title);
                }
            }
            return Ok(());
        }
        other => return files::run(world, &view, other, json).await,
    }
    if p == view.policy {
        return show(&view, json);
    }
    show(&storage::save(world, &view, p).await?, json)
}
