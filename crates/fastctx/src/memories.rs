//! Personal memories through the same account API as the two interfaces.

mod activity;
mod dream;

use anyhow::{Result, bail};
use clap::Subcommand;
use fastctx_client::{
    World,
    memories::{Pages, request},
};
use fastctx_types::{
    AccountName, Call, HubName, MachineName, Reply, TownName,
    memories::{Action, Answer, PERSONAL, Selection},
};
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Args {
    #[arg(long, global = true)]
    hub: Option<HubName>,
    #[arg(long, global = true)]
    account: Option<AccountName>,
    #[arg(long, global = true)]
    project: Option<TownName>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the assignment, last update and measured usage.
    Status,
    /// Configure scheduled consolidation of all your memory archives.
    Dream {
        #[command(subcommand)]
        command: Option<dream::Command>,
    },
    /// Recent organizer activity and topic ids in the personal archive or selected project.
    Activity {
        /// Include all visible projects and personal memories.
        #[arg(long, conflicts_with = "project")]
        all: bool,
        /// Include only events that changed the archive.
        #[arg(long)]
        changes: bool,
    },
    /// Read your organizer correspondence or send a message as the signed-in owner.
    Organizer {
        /// Message to the organizer in the selected project, or your personal organizer.
        #[arg(long)]
        send: Option<String>,
    },
    /// List eligible workbench logins and the models they offer.
    Logins,
    /// Organize private workbench messages and visible replies using Codex or Antigravity. With --project NAME, override just that project.
    Configure {
        machine: MachineName,
        #[arg(long)]
        home: PathBuf,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        /// Start with existing notes. Required when classic notes exist.
        /// Starting migration permanently replaces classic notes on this account.
        #[arg(long)]
        migrate: bool,
    },
    /// Use the default organizer again for --project NAME.
    Inherit,
    /// Resume processing from now on.
    On,
    /// Stop automatic organization and archive access by agents, retaining the collection.
    Off,
    /// Ask the selected computer to process pending conversations now.
    Run,
    /// Offer a finding or correction for the memory agent to evaluate.
    Note {
        #[arg(num_args = 1.., required = true)]
        words: Vec<String>,
    },
    /// Print a synchronized Markdown folder. Defaults to this conversation's project.
    Files {
        #[arg(long, conflicts_with = "project")]
        personal: bool,
    },
    /// List the personal or selected project's memory articles.
    List,
    /// Search the archive, or omit words to browse. Quote '#p42' (personal) or '#t42' (project) to open a topic.
    Search {
        /// Show one text page, starting at 1.
        #[arg(long)]
        page: Option<std::num::NonZeroU32>,
        words: Vec<String>,
    },
    /// Add a personal note or revise an existing memory.
    Save {
        title: String,
        /// A short purpose and search terms, up to 80 characters.
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        id: Option<u64>,
        #[arg(long, required_unless_present = "file", conflicts_with = "file")]
        text: Option<String>,
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Delete an article by its numeric id.
    Delete { id: u64 },
    /// Clear the selected collection, leaving past chats untouched.
    Clear {
        #[arg(long, required = true)]
        confirm: bool,
    },
    /// Write a complete collection to a new JSON file.
    Export { path: PathBuf },
}

pub fn run(args: Args) -> Result<()> {
    if let Command::Files { personal } = &args.command {
        use fastctx_types::memories::Folder;
        anyhow::ensure!(
            args.account.is_none() && args.hub.is_none(),
            "memory files uses the current private account; omit --hub and --account"
        );
        let folder = if *personal { Folder::Personal } else { Folder::Current };
        let (Reply::Recalled { text }, _) = crate::ask::call(Call::Recall {
            folder: Some(folder),
            query: String::new(),
            project: args.project.clone(),
            page: None,
            source: None,
        })?
        else {
            bail!("the node did not return a memory folder")
        };
        anyhow::ensure!(
            std::path::Path::new(&text).is_absolute() && !text.contains(['\r', '\n']),
            "update the local node to open memory files"
        );
        println!("{text}");
        return Ok(());
    }
    if let Command::Note { words } = &args.command {
        anyhow::ensure!(
            args.project.is_none() && args.account.is_none() && args.hub.is_none(),
            "memory note uses this conversation's account and project; omit --hub, --account and --project"
        );
        let (Reply::Recalled { text }, _) = crate::ask::call(Call::MemoryNote { text: words.join(" ") })? else {
            bail!("the node did not acknowledge the memory note");
        };
        println!("{text}");
        return Ok(());
    }
    if let Command::Search { words, page } = &args.command
        && std::env::var_os("FASTCTX_RESIDENT").is_some()
    {
        anyhow::ensure!(
            args.account.is_none() && args.hub.is_none(),
            "memory search in a conversation uses its account; omit --hub and --account"
        );
        let (Reply::Recalled { text }, _) = crate::ask::call(Call::Recall {
            folder: None,
            query: words.join(" "),
            project: args.project.clone(),
            page: *page,
            source: None,
        })?
        else {
            bail!("the node did not answer the memory search");
        };
        println!("{text}");
        return Ok(());
    }
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(manage(args))
}

async fn manage(args: Args) -> Result<()> {
    let world = World::here()?;
    let accounts = world.accounts().await?;
    let logins: Vec<_> = accounts
        .hubs
        .iter()
        .filter(|network| args.hub.as_ref().is_none_or(|hub| *hub == network.name))
        .flat_map(|network| network.logins.iter().map(move |user| (&network.name, user)))
        .filter(|(_, user)| args.account.as_ref().is_none_or(|account| account == *user))
        .collect();
    let [(hub, user)] = logins.as_slice() else { bail!("choose one signed-in account with --hub and --account") };
    let ask = |action| request(&world, hub, user, action);
    let Answer::Overview { view } = ask(Action::Overview).await? else { bail!("missing memory settings") };
    let key = match args.project {
        None => PERSONAL.to_string(),
        Some(town) => view
            .projects
            .iter()
            .find(|p| p.name == town)
            .ok_or_else(|| anyhow::anyhow!("no accessible project called {town}"))?
            .id
            .to_string(),
    };
    let expected =
        || view.version.ok_or_else(|| anyhow::anyhow!("choose a workbench login with fastctx memory configure first"));
    let version = view.collections.iter().find(|c| c.key == key).map(|c| c.version);
    let existing = || version.ok_or_else(|| anyhow::anyhow!("this collection is empty"));
    let action = match args.command {
        Command::Dream { command } => return dream::manage(&world, hub, user, &view, command).await,
        Command::Activity { all, changes } => return activity::show(&view, &key, all, changes),
        Command::Status => {
            let mut status = serde_json::to_value(&view)?;
            if let Some(fields) = status["settings"].as_object_mut() {
                fields.remove("daily");
            }
            if let Some(fields) = status["intake"].as_object_mut() {
                fields.remove("plans");
            }
            println!("{}", serde_json::to_string_pretty(&status)?);
            return Ok(());
        }
        Command::Organizer { send: None } => Action::Dialogue { key },
        Command::Organizer { send: Some(text) } => {
            let id = fastctx_net::sign::random::<16>().map_err(|_| anyhow::anyhow!("could not create a message id"))?;
            let id = id.iter().map(|b| format!("{b:02x}")).collect();
            Action::Tell { key, expected: expected()?, id, text }
        }
        Command::Logins => Action::Logins,
        Command::Files { .. } | Command::Note { .. } => bail!("leave a note from a conversation"),
        Command::Configure { machine, home, model, effort, migrate } => {
            if migrate && view.version.is_some() {
                bail!("migration was already requested or memory was enabled; see fastctx memory status");
            }
            if !migrate && view.intake.as_ref().is_some_and(|i| i.notes > 0) {
                bail!("use --migrate to organize existing notes first; originals are kept, activation is permanent");
            }
            let Answer::Logins { choices } = ask(Action::Logins).await? else { bail!("missing workbench logins") };
            let choice = choices
                .into_iter()
                .find(|c| c.runner.machine == machine && c.runner.dir == home)
                .ok_or_else(|| anyhow::anyhow!("choose an online workbench login listed by fastctx memory logins"))?;
            let runner = choice.select(model, effort).map_err(anyhow::Error::msg)?;
            if key != PERSONAL {
                anyhow::ensure!(!migrate, "migration applies to the whole account");
                Action::ProjectRunner { expected: expected()?, project: key, runner: Some(runner) }
            } else if migrate {
                Action::Migrate { runner }
            } else {
                Action::Configure { expected: view.version, runner }
            }
        }
        Command::Inherit => {
            anyhow::ensure!(key != PERSONAL, "choose a project with --project NAME");
            Action::ProjectRunner { expected: expected()?, project: key, runner: None }
        }
        Command::On => Action::Enable { expected: expected()?, on: true },
        Command::Off => Action::Enable { expected: expected()?, on: false },
        Command::Run => Action::Run { expected: expected()? },
        command @ (Command::List | Command::Search { .. } | Command::Export { .. }) => {
            if view.settings.as_ref().is_some_and(|s| s.import.is_some()) {
                bail!("memory migration has not finished; see fastctx memory status");
            }
            let Answer::Collection { collection } = ask(Action::Directory { key }).await? else {
                bail!("missing collection")
            };
            let pages = Pages::new(&world, hub, user, &collection);
            match command {
                Command::List => pages.print(None).await.map_err(anyhow::Error::msg)?,
                Command::Search { words, page, .. } => {
                    let query = words.join(" ");
                    if page.is_some() || !matches!(Selection::parse(&query), Selection::Words(_)) {
                        let page = page.unwrap_or(std::num::NonZeroU32::MIN);
                        println!("{}", pages.lookup(&query, page).await.map_err(anyhow::Error::msg)?);
                    } else {
                        pages.print(Some(&query)).await.map_err(anyhow::Error::msg)?;
                    }
                }
                Command::Export { path } => {
                    let path = std::path::absolute(path)?;
                    pages.export(&path).await.map_err(anyhow::Error::msg)?;
                    println!("Saved {} memories to {}", collection.entries.len(), path.display());
                }
                _ => unreachable!(),
            }
            return Ok(());
        }
        Command::Save { title, description, id, text, file } => {
            let text = match file {
                Some(file) => std::fs::read_to_string(file)?,
                None => text.unwrap_or_default(),
            };
            Action::Save { key, expected: version, id, title, description, text }
        }
        Command::Delete { id } => Action::Delete { key, expected: existing()?, id },
        Command::Clear { confirm: true } => Action::Clear { key, expected: existing()? },
        Command::Clear { confirm: false } => bail!("confirm removal with --confirm"),
    };
    println!("{}", serde_json::to_string_pretty(&ask(action).await?)?);
    Ok(())
}
