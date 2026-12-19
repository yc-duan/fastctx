//! The network's own settings and records, from any computer of its super
//! administrator: its management log, moving its hub to another machine,
//! sealing its assets as it starts, accounts people open themselves, and
//! the versions its machines update to.

use std::net::SocketAddr;

use clap::{Args, Subcommand};
use fastctx_types::accounts::AccountChange;
use fastctx_types::hub_move::HubMoveRequest;
use fastctx_types::update::{ViewCall, ViewReply};
use fastctx_types::{AccountName, Call, HubName, MachineName, Reply};

/// The network, and the account its change is asked as.
#[derive(Args)]
pub struct Network {
    /// The network, where this computer is on several.
    #[arg(long)]
    hub: Option<HubName>,
    /// The account to ask as, logged in on this computer.
    #[arg(long = "as")]
    by: Option<AccountName>,
}

impl Network {
    fn chosen(self) -> anyhow::Result<(HubName, AccountName)> {
        let seen = crate::targets::network(self.hub.as_ref())?;
        // Where several are logged in here and none is named, this
        // computer's owner asks.
        let by = crate::world::account_or_owner(Some(&seen.name), self.by, seen.me.as_ref())?;
        Ok((seen.name, by))
    }
}

#[derive(Args)]
pub struct LogArgs {
    /// The page before this one, as the page said.
    #[arg(long)]
    before: Option<u64>,
    #[command(flatten)]
    network: Network,
}

#[derive(Subcommand)]
pub enum MoveCommand {
    /// The machines the hub may move to.
    Targets(Network),
    /// Start moving the hub to a machine, reached at the addresses given.
    Start {
        to: MachineName,
        #[arg(long = "at", value_name = "ADDRESS:PORT", required = true)]
        at: Vec<SocketAddr>,
        #[command(flatten)]
        network: Network,
    },
    /// How the move stands.
    Status(Network),
    /// Try the move again where it stopped.
    Retry(Network),
    /// Cancel the move.
    Cancel(Network),
    /// The old hub no longer passes connections on to the new one.
    StopForwarding {
        id: String,
        #[command(flatten)]
        network: Network,
    },
    /// Delete what the old hub kept, once the move is done.
    DeleteOld {
        id: String,
        #[command(flatten)]
        network: Network,
    },
}

#[derive(Args)]
pub struct SealArgs {
    /// on: the hub seals every asset as it starts, until opened; off: no
    /// longer; open: open what it sealed as it started.
    #[arg(value_parser = ["on", "off", "open"])]
    state: String,
    #[command(flatten)]
    network: Network,
}

#[derive(Args)]
pub struct RegistrationArgs {
    #[arg(value_parser = ["on", "off"])]
    state: String,
    #[command(flatten)]
    network: Network,
}

#[derive(Args)]
pub struct UpdatesArgs {
    /// Remind machines below this version to update. Does not change the hub's connection minimum.
    #[arg(long, conflicts_with = "no_minimum")]
    minimum: Option<String>,
    /// Clear the update reminder.
    #[arg(long)]
    no_minimum: bool,
    /// Whether managed machines update by themselves.
    #[arg(long, value_parser = ["on", "off"])]
    managed_auto: Option<String>,
    #[command(flatten)]
    network: Network,
}

#[derive(Args)]
pub struct ScheduleArgs {
    #[arg(required = true)]
    machines: Vec<MachineName>,
    /// The version they update to.
    #[arg(long, required_unless_present = "cancel", conflicts_with = "cancel")]
    version: Option<String>,
    /// Take back the update scheduled for them.
    #[arg(long)]
    cancel: bool,
    #[command(flatten)]
    network: Network,
}

#[derive(Args)]
pub struct RolloutArgs {
    /// The version rolled out; without it, every machine takes each
    /// release as it comes again.
    version: Option<String>,
    /// Machines that take it first.
    #[arg(long, value_name = "MACHINE")]
    first: Vec<MachineName>,
    /// Then the part of the others, in percent.
    #[arg(long, default_value_t = 0)]
    share: u8,
    /// Stop the rollout where it is.
    #[arg(long, conflicts_with_all = ["version", "first", "resume"])]
    pause: bool,
    /// Let a stopped rollout go on.
    #[arg(long, conflicts_with_all = ["version", "first"])]
    resume: bool,
    #[command(flatten)]
    network: Network,
}

#[derive(Args)]
pub struct WithdrawArgs {
    version: String,
    /// Take the withdrawal back.
    #[arg(long)]
    back: bool,
    #[command(flatten)]
    network: Network,
}

#[derive(Args)]
pub struct ReleaseArgs {
    version: String,
    #[command(flatten)]
    network: Network,
}

#[derive(Args)]
pub struct RepairArgs {
    #[arg(required = true)]
    machines: Vec<MachineName>,
    /// The version the repair installs; the network's current one when not given.
    #[arg(long, conflicts_with = "cancel")]
    version: Option<String>,
    /// Take the repair back.
    #[arg(long)]
    cancel: bool,
    #[command(flatten)]
    network: Network,
}

pub fn log(args: LogArgs) -> anyhow::Result<()> {
    let (hub, account) = args.network.chosen()?;
    crate::targets::ask_and_print(Call::MachineLog { hub, account, before: args.before, asset_seals: true })
}

pub fn moving(command: MoveCommand) -> anyhow::Result<()> {
    let (network, request) = match command {
        MoveCommand::Targets(network) => (network, HubMoveRequest::Targets),
        MoveCommand::Start { to, at, network } => (network, HubMoveRequest::Start { to, addresses: at }),
        MoveCommand::Status(network) => (network, HubMoveRequest::Status),
        MoveCommand::Retry(network) => (network, HubMoveRequest::Retry),
        MoveCommand::Cancel(network) => (network, HubMoveRequest::Cancel),
        MoveCommand::StopForwarding { id, network } => (network, HubMoveRequest::StopForwarding { id }),
        MoveCommand::DeleteOld { id, network } => (network, HubMoveRequest::DeleteOld { id }),
    };
    let (hub, account) = network.chosen()?;
    crate::targets::ask_and_print(Call::HubMove { hub: Some(hub), account, request })
}

pub fn seal(args: SealArgs) -> anyhow::Result<()> {
    let (change, said) = match args.state.as_str() {
        "on" => (AccountChange::AssetSeal { at_start: true }, "the hub seals every asset as it starts, until opened"),
        "off" => (AccountChange::AssetSeal { at_start: false }, "the hub no longer seals its assets as it starts"),
        _ => (AccountChange::OpenAssets, "the assets the hub sealed as it started are open"),
    };
    changed(args.network, change, said)
}

pub fn registration(args: RegistrationArgs) -> anyhow::Result<()> {
    let open = args.state == "on";
    let said =
        if open { "people may open accounts of their own" } else { "accounts are opened by the super administrator" };
    changed(args.network, AccountChange::Settings { self_registration: open }, said)
}

pub fn updates(args: UpdatesArgs) -> anyhow::Result<()> {
    let (hub, account) = args.network.chosen()?;
    let ask = |request| match crate::ask::call(Call::NetworkUpdates {
        hub: hub.clone(),
        account: account.clone(),
        request,
    }) {
        Ok((Reply::NetworkUpdates(reply), _)) => Ok(reply),
        Ok((other, _)) => anyhow::bail!("the node answered something else: {other:?}"),
        Err(error) => Err(error),
    };
    let ViewReply::View { view } = ask(ViewCall::View)? else {
        anyhow::bail!("the node did not answer the network's updates")
    };
    if args.minimum.is_none() && !args.no_minimum && args.managed_auto.is_none() {
        println!("{}", serde_json::to_string_pretty(&view)?);
        return Ok(());
    }
    let policy = view.policy.unwrap_or_default();
    let minimum = if args.no_minimum { None } else { args.minimum.or(policy.minimum) };
    let managed_auto = args.managed_auto.map_or(policy.managed_auto, |state| state == "on");
    ask(ViewCall::Policy { minimum: minimum.clone(), managed_auto })?;
    println!(
        "{}. Managed machines {}",
        minimum.map_or_else(
            || "Update reminder cleared".to_string(),
            |v| format!("Update reminder set for devices below {v}")
        ),
        if managed_auto { "update by themselves" } else { "update when told" }
    );
    Ok(())
}

pub fn schedule(args: ScheduleArgs) -> anyhow::Result<()> {
    let (hub, account) = args.network.chosen()?;
    let version = if args.cancel { None } else { args.version };
    let request = ViewCall::Schedule { machines: args.machines, version };
    crate::targets::ask_and_print(Call::NetworkUpdates { hub, account, request })
}

pub fn repair(args: RepairArgs) -> anyhow::Result<()> {
    let (hub, account) = args.network.chosen()?;
    let request = if args.cancel {
        ViewCall::CancelRepair { machines: args.machines }
    } else {
        ViewCall::Repair { machines: args.machines, version: args.version }
    };
    crate::targets::ask_and_print(Call::NetworkUpdates { hub, account, request })
}

pub fn rollout(args: RolloutArgs) -> anyhow::Result<()> {
    let (hub, account) = args.network.chosen()?;
    let request = if args.pause || args.resume {
        ViewCall::Pause { paused: args.pause }
    } else {
        if args.share > 100 {
            anyhow::bail!("the part of the others is at most 100 percent, not {}", args.share);
        }
        ViewCall::Rollout { version: args.version, first: args.first, share: args.share }
    };
    crate::targets::ask_and_print(Call::NetworkUpdates { hub, account, request })
}

pub fn withdraw(args: WithdrawArgs) -> anyhow::Result<()> {
    let (hub, account) = args.network.chosen()?;
    let request = ViewCall::Withdraw { version: args.version, withdrawn: !args.back };
    crate::targets::ask_and_print(Call::NetworkUpdates { hub, account, request })
}

pub fn release(args: ReleaseArgs) -> anyhow::Result<()> {
    let (hub, account) = args.network.chosen()?;
    crate::targets::ask_and_print(Call::NetworkUpdates {
        hub,
        account,
        request: ViewCall::Release { version: args.version },
    })
}

fn changed(network: Network, change: AccountChange, said: &str) -> anyhow::Result<()> {
    let (hub, account) = network.chosen()?;
    match crate::ask::call(Call::Account { hub: Some(hub), account, change })?.0 {
        Reply::Changed { .. } | Reply::Done => {
            println!("{said}");
            Ok(())
        }
        other => anyhow::bail!("the node answered something else: {other:?}"),
    }
}
