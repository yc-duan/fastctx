//! Shows the conversation's plan, or another conversation's; a plan changes
//! as its file does (`world-plan.md`).

use clap::Args;
use fastctx_types::{
    AccountName, Call, HubName, MachineName, Reply, ResidentId,
    plan::{Of, Operation, Result, words},
};

#[derive(Args)]
pub(crate) struct PlanArgs {
    #[command(subcommand)]
    command: Option<PlanCommand>,
    #[arg(value_name = "ID", help = words::OF_HELP)]
    of: Option<String>,
    /// Print metadata, version and body as JSON.
    #[arg(long, global = true)]
    json: bool,
    #[arg(long = "as")]
    account: Option<AccountName>,
    #[arg(long)]
    hub: Option<HubName>,
}

#[derive(clap::Subcommand)]
enum PlanCommand {
    /// Read a conversation's plan from a terminal.
    Read { owner: String },
    /// Save UTF-8 Markdown from a file or stdin (-). Version 0 means no record yet.
    Write {
        owner: String,
        #[arg(long, default_value = "-")]
        file: std::path::PathBuf,
        #[arg(long)]
        expected: u64,
    },
    /// Summarize future plan revisions. Each conversation shows one static card.
    /// Drawing a new illustration or correcting one uses additional model calls.
    Summary {
        #[command(flatten)]
        options: crate::background::Options,
        /// With configure, draw illustrations (on) or generate only text (off).
        /// Omit to keep the current choice. New summaries use illustrations by default.
        #[arg(long, global = true, value_parser = ["on", "off"])]
        illustrations: Option<String>,
    },
    /// Show the latest steps and illustration data as JSON, or null if unavailable.
    Overview {
        #[arg(value_name = "ID@MACHINE")]
        owner: fastctx_types::Address,
    },
}

pub(crate) fn run(args: PlanArgs) -> anyhow::Result<()> {
    let mut name = args.of;
    let mut write = None;
    if name.is_some() && args.command.is_some() {
        anyhow::bail!("name the conversation once");
    }
    match args.command {
        Some(PlanCommand::Read { owner }) => name = Some(owner),
        Some(PlanCommand::Write { owner, file, expected }) => {
            name = Some(owner);
            let markdown = if file.as_os_str() == "-" {
                std::io::read_to_string(std::io::stdin())?
            } else {
                std::fs::read_to_string(file)?
            };
            write = Some((markdown, (expected != 0).then_some(expected)));
        }
        Some(PlanCommand::Summary { options, illustrations }) => {
            return crate::background::run(
                fastctx_types::background::Role::Plan,
                args.hub,
                args.account,
                options,
                illustrations.map(|v| v == "on"),
            );
        }
        Some(PlanCommand::Overview { owner }) => return crate::background::show(args.hub, args.account, owner),
        None => {}
    }
    let of = match &name {
        Some(named) => Some(match named.split_once('@') {
            Some((resident, machine)) => {
                Of { resident: ResidentId::try_from(resident)?, machine: Some(MachineName::try_from(machine)?) }
            }
            None => Of { resident: ResidentId::try_from(named.as_str())?, machine: None },
        }),
        None => None,
    };
    let call = if std::env::var_os("FASTCTX_RESIDENT").is_some() {
        if write.is_some() {
            anyhow::bail!("edit the plan file named in this conversation's context");
        }
        Call::Plan { hub: args.hub, account: args.account, operation: Operation::Read, of: of.clone() }
    } else {
        let of = of.as_ref().ok_or_else(|| anyhow::anyhow!("name the conversation: fastctx plan ID[@MACHINE]"))?;
        let (hub, account, owner, machine) = (args.hub, args.account, of.resident.clone(), of.machine.clone());
        match write {
            Some((markdown, expected)) => Call::PlanWrite { hub, account, owner, machine, expected, markdown },
            None => Call::PlanRead { hub, account, owner, machine },
        }
    };
    let (reply, _) = crate::ask::call(call)?;
    match reply {
        Reply::Plan { result: Result::Page { page } } => {
            if of.as_ref().is_some_and(|of| page.owner != of.resident) {
                anyhow::bail!(words::OLDER);
            }
            if args.json {
                println!("{}", serde_json::to_string_pretty(&page)?);
                return Ok(());
            }
            match &of {
                Some(of) => println!("{}", words::version_of(&of.resident, page.version())),
                None => println!("{}", words::version(page.version())),
            }
            if let Some(body) = page.body {
                print!("\n{}", body.markdown);
            }
            Ok(())
        }
        Reply::Plan { result: Result::Conflict { current } } => {
            eprintln!("{}", serde_json::to_string(&current)?);
            anyhow::bail!(words::CONFLICT)
        }
        _ => anyhow::bail!(words::REPLY),
    }
}
