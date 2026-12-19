//! The plan and goal commands each control their own background assignment.

use anyhow::{Result, bail};
use clap::{Args, Subcommand};
use fastctx_client::{World, background::request};
use fastctx_types::{
    AccountName, Address, HubName, MachineName,
    background::{Action, Answer, Role},
};
use std::path::PathBuf;

#[derive(Args)]
pub(crate) struct Options {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Show the selected private computer and workbench login.
    Status,
    /// List eligible workbench logins and models.
    Logins,
    /// Enable this task for this account on the network. The provider receives the plan or goal
    /// evidence and uses the allowance of the selected login.
    Configure {
        machine: MachineName,
        #[arg(long)]
        home: PathBuf,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
    },
    /// Resume on the previously selected computer.
    On,
    /// Stop the background model, keeping the plan and goal themselves.
    Off,
}

pub(crate) fn run(
    role: Role,
    hub: Option<HubName>,
    account: Option<AccountName>,
    options: Options,
    illustrate: Option<bool>,
) -> Result<()> {
    if illustrate.is_some() && !matches!(&options.command, Some(Command::Configure { .. })) {
        bail!("use --illustrations with plan summary configure")
    }
    execute(role, hub, account, options.command.unwrap_or(Command::Status), None, illustrate)
}

pub(crate) fn show(hub: Option<HubName>, account: Option<AccountName>, owner: Address) -> Result<()> {
    execute(Role::Plan, hub, account, Command::Status, Some(owner), None)
}

fn execute(
    role: Role,
    hub: Option<HubName>,
    account: Option<AccountName>,
    command: Command,
    owner: Option<Address>,
    illustrate: Option<bool>,
) -> Result<()> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async move {
        let world = World::here()?;
        let accounts = world.accounts().await?;
        let logins = accounts
            .hubs
            .iter()
            .filter(|h| hub.as_ref().is_none_or(|n| n == &h.name))
            .flat_map(|h| h.logins.iter().map(move |user| (&h.name, user)))
            .filter(|(_, user)| account.as_ref().is_none_or(|a| a == *user))
            .collect::<Vec<_>>();
        let [(network, user)] = logins.as_slice() else { bail!("choose a signed-in account with --hub and --as") };
        let ask = |action| request(&world, network, user, action);
        if let Some(owner) = owner {
            let Answer::Brief { result } = ask(Action::Brief { owner }).await? else { bail!("missing plan summary") };
            println!("{}", serde_json::to_string_pretty(&result)?);
            return Ok(());
        }
        let Answer::View { view } = ask(Action::View { role }).await? else { bail!("missing background assignment") };
        let action = match command {
            Command::Status => {
                println!("{}", serde_json::to_string_pretty(&view)?);
                return Ok(());
            }
            Command::Logins => Action::Logins,
            Command::Configure { machine, home, model, effort } => {
                let Answer::Logins { choices } = ask(Action::Logins).await? else { bail!("missing workbench logins") };
                let Some(choice) = choices.into_iter().find(|c| c.runner.machine == machine && c.runner.dir == home)
                else {
                    bail!("choose an online workbench login listed by this command's logins option")
                };
                let runner = choice.select(model, effort).map_err(anyhow::Error::msg)?;
                Action::Configure { role, expected: view.version, runner, illustrate }
            }
            c @ (Command::On | Command::Off) => {
                let Some(expected) = view.version else { bail!("configure this task first") };
                Action::Enable { role, expected, on: matches!(c, Command::On) }
            }
        };
        println!("{}", serde_json::to_string_pretty(&ask(action).await?)?);
        Ok(())
    })
}
