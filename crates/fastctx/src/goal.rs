//! Agent and user controls share goal state, with distinct authorization.
mod person;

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
    /// Read or manage a goal from the terminal by ID or ID@MACHINE.
    #[arg(long, global = true, value_name = "CONVERSATION")]
    of: Option<String>,
    /// With --of: its goals before this one.
    #[arg(long, requires = "of")]
    past: bool,
    /// Refuse a stale change. Zero means no record yet.
    #[arg(long, global = true)]
    expected: Option<u64>,
    #[command(subcommand)]
    command: Option<GoalCommand>,
}

#[derive(Subcommand)]
enum GoalCommand {
    /// Choose an optional workbench login to review unexplained stops or main-agent claims.
    Reviewer(crate::background::Options),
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
    /// Resume this goal, or a goal you requested from a colleague.
    Resume {
        colleague: Option<ResidentId>,
    },
    /// Show decisions for --of, following previous.key for older pages.
    History {
        #[arg(long)]
        page: Option<String>,
    },
    /// Update the objective for --of, preserving its state.
    Edit(Objective),
    /// Remove the current goal for --of, retaining its history.
    Clear,
    /// Set this conversation a goal while none is in force.
    Set {
        /// Keep this goal active until paused (terminal with --of).
        #[arg(long)]
        standing: bool,
        #[command(flatten)]
        objective: Objective,
    },
}

#[derive(Args)]
struct Objective {
    #[arg(conflicts_with = "file", required_unless_present = "file")]
    words: Vec<String>,
    /// Read UTF-8 text from this file, or - for standard input.
    #[arg(long)]
    file: Option<PathBuf>,
}

impl Objective {
    fn read(self) -> anyhow::Result<String> {
        let text = match self.file {
            Some(file) if file.as_os_str() == "-" => std::io::read_to_string(std::io::stdin())?,
            Some(file) => std::fs::read_to_string(file)?,
            None => self.words.join(" "),
        };
        if text.trim().is_empty() {
            anyhow::bail!("a goal needs words");
        }
        Ok(text)
    }
}

pub fn run(args: GoalArgs) -> anyhow::Result<()> {
    if args.of.is_some() {
        return person::run(args);
    }
    if args.expected.is_some() {
        anyhow::bail!("--expected requires --of ID[@MACHINE]");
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
        Some(GoalCommand::Reviewer(options)) => {
            return crate::background::run(
                fastctx_types::background::Role::Goal,
                args.hub,
                args.account,
                options,
                None,
            );
        }
        Some(GoalCommand::Pause { colleague: Some(colleague) }) => AgentRequest::ControlColleague {
            operation: fastctx_client::composer::watch_id()?,
            colleague,
            control: ColleagueControl::Pause,
        },
        Some(GoalCommand::Resume { colleague }) => AgentRequest::ControlColleague {
            operation: fastctx_client::composer::watch_id()?,
            colleague: match colleague {
                Some(id) => id,
                None => std::env::var("FASTCTX_RESIDENT")
                    .ok()
                    .and_then(|who| who.parse::<fastctx_types::Address>().ok())
                    .map(|who| who.resident)
                    .ok_or_else(|| anyhow::anyhow!("name the conversation with --of ID"))?,
            },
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
        Some(GoalCommand::Set { objective, standing: false }) => {
            AgentRequest::Open { operation: fastctx_client::composer::watch_id()?, objective: objective.read()? }
        }
        Some(_) => anyhow::bail!("use --of ID at a terminal for this goal operation"),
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
