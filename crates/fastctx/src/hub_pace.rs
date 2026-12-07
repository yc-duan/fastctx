//! `fastctx hub pace`: how many bytes a second of background sync between
//! machines the hub passes on, at most, as its super administrator sets it
//! for a server whose line serves other work too (`fastctx_hub::data::pace`).
//! Reading a conversation or a page is never limited.

use anyhow::bail;
use fastctx_types::accounts::AccountChange;
use fastctx_types::{Call, HubName, Reply};

/// The least and the most a limit may be, in bytes a second.
const LEAST: u64 = 100_000;
const MOST: u64 = 10_000_000_000;

/// A limit in bytes a second; none for no limit.
#[derive(Clone, Copy, Debug)]
pub struct Limit(pub Option<u64>);

/// A limit as the command line takes it: megabytes a second, or `none`.
pub fn parser(text: &str) -> Result<Limit, String> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("none") {
        return Ok(Limit(None));
    }
    let megabytes: f64 =
        text.parse().map_err(|_| format!("{text} is no number of megabytes a second; say none for no limit"))?;
    let rate = (megabytes * 1_000_000.0).round();
    if !rate.is_finite() || rate < LEAST as f64 || rate > MOST as f64 {
        return Err(format!(
            "a limit is {} to {} MB a second; say none for no limit",
            crate::hub_intake::megabytes_of(LEAST),
            crate::hub_intake::megabytes_of(MOST)
        ));
    }
    Ok(Limit(Some(rate as u64)))
}

/// Sets the limit of `hub`, or of the one hub this computer administers, or
/// says it where none is given.
pub fn run(hub: Option<HubName>, limit: Option<Limit>) -> anyhow::Result<()> {
    let (name, admin, seen) = crate::hub_intake::administered(
        hub.as_ref(),
        "only the network's super administrator limits its hub's background sync",
    )?;
    if !seen.paces {
        bail!("the hub {name} runs an older fastctx that does not pace background sync");
    }
    let Some(Limit(rate)) = limit else {
        said(&name, seen.background_rate);
        return Ok(());
    };
    match crate::ask::call(Call::Account {
        hub: Some(name.clone()),
        account: admin,
        change: AccountChange::BackgroundRate { rate },
    })?
    .0
    {
        Reply::Changed { .. } => {}
        other => bail!("the node answered something else: {other:?}"),
    }
    said(&name, rate);
    Ok(())
}

fn said(name: &HubName, rate: Option<u64>) {
    match rate {
        Some(rate) => println!(
            "the hub {name} passes on {} MB a second of background sync at most",
            crate::hub_intake::megabytes_of(rate)
        ),
        None => println!("the hub {name} passes on background sync without a limit"),
    }
}
