//! The main agent reads or marks its goal, or sets itself one while none is in force; the owning user
//! opens and resumes goals through the interface.

use clap::{Args, Subcommand};
use fastctx_types::goals::{AgentRequest, ColleagueControl, Mark, Updated};
use fastctx_types::run_facts::GoalMark;
use fastctx_types::{AccountName, Call, HubName, Reply, ResidentId};
use std::path::PathBuf;

#[derive(Args)]
#[command(after_help = fastctx_types::goals::words::HELP)]
pub struct GoalArgs {
    #[arg(long)]
    hub: Option<HubName>,
    #[arg(long = "as")]
    account: Option<AccountName>,
    /// Read another conversation's goal, ID or ID@MACHINE.
    #[arg(long, value_name = "CONVERSATION")]
    of: Option<String>,
    /// With --of: its goals before this one.
    #[arg(long, requires = "of")]
    past: bool,
    #[command(subcommand)]
    command: Option<GoalCommand>,
}

#[derive(Subcommand)]
enum GoalCommand {
    Complete {
        #[arg(long, value_parser = crate::paths::parser())]
        file: PathBuf,
    },
    Blocked {
        #[arg(long, value_parser = crate::paths::parser())]
        file: PathBuf,
    },
    Pause {
        colleague: Option<ResidentId>,
    },
    Resume {
        colleague: ResidentId,
    },
    /// Set this conversation a goal while none is in force.
    Set {
        /// The goal, in words.
        #[arg(conflicts_with = "file", required_unless_present = "file")]
        words: Vec<String>,
        /// The goal, read from this file.
        #[arg(long, value_parser = crate::paths::parser())]
        file: Option<PathBuf>,
    },
}

pub fn run(args: GoalArgs) -> anyhow::Result<()> {
    if let Some(of) = &args.of {
        if args.command.is_some() {
            anyhow::bail!("--of reads another conversation's goal; it marks nothing");
        }
        let (resident, machine) = crate::targets::conversation(of)?;
        let request = if args.past { fastctx_types::goals::Request::Past } else { fastctx_types::goals::Request::Read };
        let account = match (&args.account, &args.hub) {
            (None, None) => None,
            (account, hub) => Some(crate::targets::account(hub.as_ref(), account.clone(), None)?),
        };
        return crate::targets::ask_and_print(Call::Goal { resident, machine, account, request });
    }
    // What this conversation marks of its own goal is a step of its run.
    let marked = match &args.command {
        Some(GoalCommand::Complete { .. }) => Some(GoalMark::Complete),
        Some(GoalCommand::Blocked { .. }) => Some(GoalMark::Blocked),
        Some(GoalCommand::Pause { colleague: None }) => Some(GoalMark::Pause),
        _ => None,
    };
    let request = match args.command {
        None => AgentRequest::Read,
        Some(GoalCommand::Pause { colleague: Some(colleague) }) => AgentRequest::ControlColleague {
            operation: fastctx_client::composer::watch_id()?,
            colleague,
            control: ColleagueControl::Pause,
        },
        Some(GoalCommand::Resume { colleague }) => AgentRequest::ControlColleague {
            operation: fastctx_client::composer::watch_id()?,
            colleague,
            control: ColleagueControl::Resume,
        },
        Some(GoalCommand::Complete { file }) => AgentRequest::Mark {
            operation: fastctx_client::composer::watch_id()?,
            mark: Mark::Complete { statement: draft(file)? },
        },
        Some(GoalCommand::Blocked { file }) => AgentRequest::Mark {
            operation: fastctx_client::composer::watch_id()?,
            mark: Mark::Blocked { statement: draft(file)? },
        },
        Some(GoalCommand::Pause { colleague: None }) => {
            AgentRequest::Mark { operation: fastctx_client::composer::watch_id()?, mark: Mark::Pause }
        }
        Some(GoalCommand::Set { words, file }) => {
            let objective = match file {
                Some(file) => draft(file)?,
                None => words.join(" "),
            };
            if objective.trim().is_empty() {
                anyhow::bail!("a goal needs words");
            }
            AgentRequest::Open { operation: fastctx_client::composer::watch_id()?, objective }
        }
    };
    let job = std::env::var("FASTCTX_JOB").ok().filter(|job| !job.is_empty()).map(|job| job.parse()).transpose()?;
    let began = marked.and_then(|_| crate::steps::began());
    match crate::ask::call(Call::GoalCommand { hub: args.hub, account: args.account, job, request })?.0 {
        Reply::Goal { updated } => {
            println!("{}", serde_json::to_string_pretty(&updated)?);
            if matches!(*updated, Updated::Conflict { .. }) {
                anyhow::bail!(fastctx_types::goals::words::CLI_CONFLICT);
            }
            if let (Some(began), Some(mark)) = (began, marked) {
                began.tell(fastctx_types::run_facts::StepDid::Goal { mark });
            }
        }
        reply => anyhow::bail!("unexpected goal reply: {reply:?}"),
    }
    Ok(())
}

fn draft(path: PathBuf) -> anyhow::Result<String> {
    let path = crate::paths::absolute("goal", &path)?;
    Ok(std::fs::read_to_string(path)?)
}
