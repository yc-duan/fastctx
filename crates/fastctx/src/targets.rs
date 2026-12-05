//! What the commands that do what the app does name: a conversation as
//! `fastctx w` names it, the network and the account a change is made as,
//! and what the node answered, printed whole.

use fastctx_types::access::{HubAccount, Written};
use fastctx_types::accounts::HubAccounts;
use fastctx_types::{AccountName, Call, HubName, MachineName, Reply, ResidentId};

/// `ID` or `ID@MACHINE`: a conversation, and the machine it lives on where
/// it is named.
pub(crate) fn conversation(text: &str) -> anyhow::Result<(ResidentId, Option<Written>)> {
    Ok(match text.split_once('@') {
        Some((resident, machine)) => (
            ResidentId::try_from(resident).map_err(anyhow::Error::msg)?,
            Some(Written::parse(machine).map_err(anyhow::Error::msg)?),
        ),
        None => (ResidentId::try_from(text).map_err(anyhow::Error::msg)?, None),
    })
}

/// The network named, or this computer's only one, as this computer sees it.
pub(crate) fn network(hub: Option<&HubName>) -> anyhow::Result<HubAccounts> {
    let Reply::Accounts(reply) = crate::ask::call(Call::Accounts)?.0 else {
        anyhow::bail!("the node answered something else")
    };
    let mut hubs: Vec<_> = reply.hubs.into_iter().filter(|seen| hub.is_none_or(|hub| seen.name == *hub)).collect();
    match hubs.len() {
        1 => Ok(hubs.remove(0)),
        0 => match hub {
            Some(hub) => anyhow::bail!("this computer is not on the network {hub}"),
            None => anyhow::bail!("this computer is on no network"),
        },
        many => anyhow::bail!("this computer is on {many} networks; name one with --hub"),
    }
}

/// The account a change is made as, with its network: the one named, or
/// the one that holds `machine` among this computer's logins, or this
/// computer's one login there.
pub(crate) fn account(
    hub: Option<&HubName>,
    named: Option<AccountName>,
    machine: Option<&MachineName>,
) -> anyhow::Result<HubAccount> {
    let seen = network(hub)?;
    let account = crate::world::account_or_owner(Some(&seen.name), named, machine)?;
    Ok(HubAccount { hub: seen.hub, account })
}

/// What the node answered, whole, as JSON.
pub(crate) fn print(reply: &Reply) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(reply)?);
    Ok(())
}

/// Asks the node, and prints what it answered, whole.
pub(crate) fn ask_and_print(call: Call) -> anyhow::Result<()> {
    print(&crate::ask::call(call)?.0)
}
