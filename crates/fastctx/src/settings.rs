//! `fastctx settings`: what this computer's interfaces remember for it, the
//! language they speak and their optional parts.

use clap::Args;
use fastctx_types::features::{Feature, LANGUAGES};
use fastctx_types::{Call, Reply};

#[derive(Args)]
pub struct SettingsArgs {
    /// The language the interfaces speak: zh or en.
    #[arg(long, value_parser = LANGUAGES)]
    language: Option<String>,
    /// Whether the interfaces show conversations: on or off.
    #[arg(long, value_parser = ["on", "off"])]
    conversations: Option<String>,
}

pub fn run(args: SettingsArgs) -> anyhow::Result<()> {
    let mut reply = None;
    if let Some(language) = args.language {
        reply = Some(crate::ask::call(Call::SetLanguage { language })?.0);
    }
    if let Some(state) = args.conversations {
        reply = Some(crate::ask::call(Call::SetFeature { feature: Feature::Conversations, on: state == "on" })?.0);
    }
    let reply = match reply {
        Some(reply) => reply,
        None => crate::ask::call(Call::Features)?.0,
    };
    let Reply::Features(features) = reply else { anyhow::bail!("the node answered something else") };
    println!(
        "language: {}\nconversations: {}",
        features.language.as_deref().unwrap_or("not chosen"),
        if features.conversations { "on" } else { "off" }
    );
    Ok(())
}
