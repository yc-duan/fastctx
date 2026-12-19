//! A project's history documents: listing them, reading one or an earlier
//! version of it, putting an earlier version back, and deleting one for
//! good, naming its file as `write` and `edit` do; writing the file empty
//! only takes it down.

use clap::{Args, Subcommand};
use fastctx_types::history::{HistoryCall, HistoryReply, Scope};
use fastctx_types::{Call, Reply, TownName};
use std::path::PathBuf;

#[derive(Args)]
pub struct HistoryArgs {
    #[command(subcommand)]
    command: HistoryCommand,
}

#[derive(Subcommand)]
enum HistoryCommand {
    /// The project's history documents, with their versions.
    List {
        #[command(flatten)]
        project: Project,
    },
    /// Export the current, visible notes, with their original Markdown headers.
    Export {
        #[command(flatten)]
        project: Project,
        /// A new ZIP file.
        #[arg(long, value_parser = crate::paths::parser())]
        out: PathBuf,
    },
    /// One document, or the version of it named.
    Read {
        name: String,
        #[arg(long)]
        version: Option<u64>,
        #[command(flatten)]
        project: Project,
    },
    /// Put an earlier version of a document back, as its next version.
    Restore {
        name: String,
        #[arg(long)]
        version: u64,
        #[command(flatten)]
        project: Project,
    },
    /// Deletes the history document whose file is PATH for good: it leaves
    /// every list and none of its versions can be read again. Its name can
    /// be written again as a new document.
    Delete {
        #[arg(value_parser = crate::paths::parser())]
        path: PathBuf,
    },
}

/// Whose history is meant: a conversation's own (ID@MACHINE), a project
/// named, or the project this conversation works in.
#[derive(Args)]
struct Project {
    #[arg(long, conflicts_with = "conversation")]
    project: Option<String>,
    /// A conversation's own history, ID@MACHINE.
    #[arg(long)]
    conversation: Option<String>,
}

impl Project {
    fn scope(self) -> anyhow::Result<Scope> {
        if let Some(conversation) = self.conversation {
            let (resident, machine) = crate::targets::conversation(&conversation)?;
            let machine = machine.ok_or_else(|| anyhow::anyhow!("name the machine it lives on: {resident}@MACHINE"))?;
            return Ok(Scope::Conversation { resident, machine: machine.name });
        }
        let project = match self.project.or_else(|| std::env::var("FASTCTX_TOWN").ok().filter(|town| !town.is_empty()))
        {
            Some(project) => TownName::try_from(project).map_err(anyhow::Error::msg)?,
            None => anyhow::bail!("name the project with --project"),
        };
        Ok(Scope::Project { project })
    }
}

pub fn run(args: HistoryArgs) -> anyhow::Result<()> {
    match args.command {
        HistoryCommand::List { project } => {
            crate::targets::ask_and_print(Call::History(HistoryCall::List { scope: project.scope()? }))
        }
        HistoryCommand::Export { project, out } => {
            export(fastctx_client::archive::Source::Notes { scope: project.scope()? }, out)
        }
        HistoryCommand::Read { name, version, project } => {
            crate::targets::ask_and_print(Call::History(HistoryCall::Read { scope: project.scope()?, name, version }))
        }
        HistoryCommand::Restore { name, version, project } => {
            crate::targets::ask_and_print(Call::History(HistoryCall::Restore {
                scope: project.scope()?,
                name,
                version,
            }))
        }
        HistoryCommand::Delete { path } => match crate::ask::call(Call::HistoryDelete { path })?.0 {
            Reply::History(HistoryReply::Saved { revision }) => {
                println!("deleted the history document {} for good", revision.name);
                Ok(())
            }
            _ => anyhow::bail!("the World did not confirm the deletion"),
        },
    }
}

pub(crate) fn export(source: fastctx_client::archive::Source, out: PathBuf) -> anyhow::Result<()> {
    let world = fastctx_client::World::here()?;
    let count = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(fastctx_client::archive::save(&world, source, &out))?;
    println!("wrote {} ({count} notes)", out.display());
    Ok(())
}
