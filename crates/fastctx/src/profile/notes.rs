//! `fastctx profile notes`: whether the account keeps notes, the history its
//! conversations read and write.

use clap::Args;
use fastctx_types::{AccountName, Call, HubName, Reply};

#[derive(Args)]
pub(crate) struct NotesArgs {
    /// on or off; without it, which it is.
    #[arg(value_parser = ["on", "off"])]
    state: Option<String>,
}

pub(super) fn run(hub: Option<HubName>, account: Option<AccountName>, args: NotesArgs) -> anyhow::Result<()> {
    if let Some(state) = args.state {
        crate::ask::call(Call::HistorySwitchWrite { hub: hub.clone(), account: account.clone(), on: state == "on" })?;
    }
    let Reply::HistorySwitch(switch) = crate::ask::call(Call::HistorySwitchRead { hub, account })?.0 else {
        anyhow::bail!("the node answered something else")
    };
    println!("notes are {}", if switch.on { "on" } else { "off" });
    Ok(())
}
