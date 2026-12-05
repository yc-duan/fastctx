//! `fastctx profile collab`: the account's model collaboration, which logins
//! may ask colleagues and which colleagues they ask, as JSON.

use clap::Args;
use fastctx_types::{AccountName, Call, HubName, Reply};

#[derive(Args)]
pub(crate) struct CollabArgs {
    /// Write the settings in this JSON file, as `fastctx profile collab`
    /// shows their `collab`, its `version` the one read.
    #[arg(long, value_parser = crate::paths::parser())]
    set: Option<std::path::PathBuf>,
}

pub(super) fn run(hub: Option<HubName>, account: Option<AccountName>, args: CollabArgs) -> anyhow::Result<()> {
    let Some(path) = args.set else {
        return crate::targets::ask_and_print(Call::CollabRead { hub, account });
    };
    let collab = serde_json::from_slice(&std::fs::read(&path)?)
        .map_err(|error| anyhow::anyhow!("{} is not the settings as JSON: {error}", path.display()))?;
    match crate::ask::call(Call::CollabWrite { hub, account, collab })?.0 {
        Reply::CollabWritten { version } => {
            println!("written, version {version}");
            Ok(())
        }
        other => anyhow::bail!("the node answered something else: {other:?}"),
    }
}
