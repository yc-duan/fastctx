//! `fastctx relay`: one of an owner's machines passes their others on to the
//! hub, at addresses on its own network; or no longer.

use clap::Args;
use fastctx_types::accounts::AccountChange;
use fastctx_types::{AccountName, Call, HubName, MachineName, Reply};

#[derive(Args)]
pub struct RelayArgs {
    /// The machine that relays.
    machine: MachineName,
    /// Where the owner's other machines reach it, ADDRESS or ADDRESS:PORT.
    #[arg(long, required_unless_present = "off", conflicts_with = "off")]
    at: Vec<String>,
    /// It no longer relays.
    #[arg(long)]
    off: bool,
    /// The machine's owner, logged in on this computer.
    #[arg(long = "as")]
    account: Option<AccountName>,
    /// The network, where this computer is on several.
    #[arg(long)]
    hub: Option<HubName>,
}

pub fn run(args: RelayArgs) -> anyhow::Result<()> {
    let account = crate::world::account_or_owner(args.hub.as_ref(), args.account, Some(&args.machine))?;
    let mut at = Vec::new();
    for text in &args.at {
        let address = match text.parse::<std::net::SocketAddr>() {
            Ok(address) => address,
            Err(_) => std::net::SocketAddr::new(
                text.parse().map_err(|_| anyhow::anyhow!("{text} is not an IP address, with or without a port"))?,
                fastctx_net::peer::DEFAULT_PORT,
            ),
        };
        at.push(address);
    }
    let change = AccountChange::Relay { machine: args.machine.clone(), at: at.clone() };
    match crate::ask::call(Call::Account { hub: args.hub, account, change })?.0 {
        Reply::Changed { .. } | Reply::Done => {}
        other => anyhow::bail!("the node answered something else: {other:?}"),
    }
    if at.is_empty() {
        println!("{} no longer relays", args.machine);
    } else {
        let list = at.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        println!("{} relays its owner's other machines at {list}", args.machine);
    }
    Ok(())
}
