//! `fastctx profile sentinels`: the account's sentinels, where they live,
//! their model and search and the keys these take, and trying them once.

use clap::{Args, Subcommand};
use fastctx_types::sentinel_settings::{KeyName, Secret, SettingsReply, WriteSettings};
use fastctx_types::{AccountName, Call, HubName, Reply};

#[derive(Args)]
pub(crate) struct SentinelsArgs {
    #[command(subcommand)]
    command: Option<SentinelsCommand>,
}

#[derive(Subcommand)]
enum SentinelsCommand {
    /// Write the settings in this JSON file, as `fastctx profile sentinels`
    /// shows their `settings`.
    Set {
        #[arg(value_parser = crate::paths::parser())]
        file: std::path::PathBuf,
    },
    /// Keep the key of their model or of their search where they live, read
    /// from standard input; or take it away.
    Key {
        #[arg(value_parser = ["model", "search"])]
        which: String,
        #[arg(long)]
        clear: bool,
    },
    /// Try their model and their search once, from where they live.
    Try,
}

pub(super) fn run(hub: Option<HubName>, account: Option<AccountName>, args: SentinelsArgs) -> anyhow::Result<()> {
    match args.command {
        None => crate::targets::ask_and_print(Call::SentinelSettings { hub, account, change: None }),
        Some(SentinelsCommand::Set { file }) => {
            let settings = serde_json::from_slice(&std::fs::read(&file)?)
                .map_err(|error| anyhow::anyhow!("{} is not the settings as JSON: {error}", file.display()))?;
            let Reply::SentinelSettings(read) =
                crate::ask::call(Call::SentinelSettings { hub: hub.clone(), account: account.clone(), change: None })?
                    .0
            else {
                anyhow::bail!("the node answered something else")
            };
            let SettingsReply::View { view } = *read else { anyhow::bail!("the settings could not be read") };
            let change = WriteSettings { expected: view.version, settings };
            match crate::ask::call(Call::SentinelSettings { hub, account, change: Some(change) })?.0 {
                Reply::SentinelSettings(reply) => match *reply {
                    SettingsReply::View { view } => {
                        println!("written, version {}", view.version.unwrap_or_default());
                        Ok(())
                    }
                    SettingsReply::Conflict { .. } => anyhow::bail!("they changed meanwhile; read them again"),
                },
                other => anyhow::bail!("the node answered something else: {other:?}"),
            }
        }
        Some(SentinelsCommand::Key { which, clear }) => {
            let key = if which == "model" { KeyName::Model } else { KeyName::Search };
            let value = if clear { None } else { Some(Secret(crate::secret::read_password("the key: ")?)) };
            crate::ask::call(Call::SentinelKey { hub, account, key, value })?;
            println!("{}", if clear { "the key is taken away" } else { "the key is kept" });
            Ok(())
        }
        Some(SentinelsCommand::Try) => crate::targets::ask_and_print(Call::SentinelTry { hub, account }),
    }
}
