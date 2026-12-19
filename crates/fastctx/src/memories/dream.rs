//! Scheduled consolidation uses a separate workbench assignment.

use anyhow::{Result, bail};
use fastctx_client::{World, memories::request};
use fastctx_types::{
    AccountName, HubName, MachineName,
    memories::{
        Action, Answer, Overview,
        dream::{Calendar, Change},
    },
};
use std::path::PathBuf;

#[derive(clap::Subcommand)]
pub(super) enum Command {
    /// Show the schedule, running consolidation and last result.
    Status,
    /// Enable Dream using one of the private workbench logins.
    Configure {
        machine: MachineName,
        #[arg(long)]
        home: PathBuf,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        /// Day interval in the selected time zone.
        #[arg(long, default_value_t = 7)]
        every: u16,
        /// Local time of day (HH:MM).
        #[arg(long, default_value = "03:00")]
        at: String,
        /// IANA time zone. Defaults to the local zone.
        #[arg(long)]
        zone: Option<String>,
    },
    /// Enable the existing schedule.
    On,
    /// Disable the schedule and stop any run.
    Off,
    /// Run once as soon as the ordinary memory agents are idle.
    Run,
    /// Cancel this occurrence only.
    Cancel,
}

pub(super) async fn manage(
    world: &World,
    hub: &HubName,
    user: &AccountName,
    view: &Overview,
    command: Option<Command>,
) -> Result<()> {
    let Some(dream) = &view.dream else { bail!("update the hub to use Dream") };
    let change = match command.unwrap_or(Command::Status) {
        Command::Status => {
            println!("{}", serde_json::to_string_pretty(dream)?);
            return Ok(());
        }
        Command::On => Change::Enable { on: true },
        Command::Off => Change::Enable { on: false },
        Command::Run => Change::Request,
        Command::Cancel => Change::Cancel,
        Command::Configure { machine, home, model, effort, every, at, zone } => {
            let (h, m) = at.split_once(':').ok_or_else(|| anyhow::anyhow!("use HH:MM"))?;
            let (hour, minute) = (h.parse::<u16>()?, m.parse::<u16>()?);
            anyhow::ensure!(hour < 24 && minute < 60, "use a time between 00:00 and 23:59");
            let zone = zone
                .or_else(|| jiff::tz::TimeZone::system().iana_name().map(str::to_owned))
                .ok_or_else(|| anyhow::anyhow!("specify an IANA time zone with --zone"))?;
            let calendar = Calendar { every_days: every, minute: hour * 60 + minute, zone };
            let Answer::Logins { choices } = request(world, hub, user, Action::Logins).await? else {
                bail!("missing logins")
            };
            let choice = choices
                .into_iter()
                .find(|c| c.runner.machine == machine && c.runner.dir == home)
                .ok_or_else(|| anyhow::anyhow!("choose an online private workbench login"))?;
            let runner = choice.select(model, effort).map_err(anyhow::Error::msg)?;
            Change::Configure { runner, calendar }
        }
    };
    let action = Action::Dream { expected: dream.version, change };
    let Answer::Saved = request(world, hub, user, action).await? else { bail!("missing Dream receipt") };
    println!("Dream updated.");
    Ok(())
}
