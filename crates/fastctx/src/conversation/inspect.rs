//! Conversation details use the reader's own authorization and bounded
//! pages. Unavailable history is distinct from a known empty history.

use fastctx_client::World;
use fastctx_types::{
    Call, Reply,
    session::Watched,
    timeline_pages::{FILES_ITEMS, TimelineAsk, TimelineTold},
};
use serde_json::json;

pub(super) fn files(to: &str, after: u64, limit: u32) -> anyhow::Result<()> {
    anyhow::ensure!((1..=FILES_ITEMS).contains(&limit), "--limit must be from 1 to {FILES_ITEMS}");
    let (resident, machine) = crate::targets::conversation(to)?;
    let world = World::here()?;
    let answer = tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            world.timeline(machine, TimelineAsk::Files { resident, after, max_items: limit }),
        )
        .await
    })??;
    match answer {
        TimelineTold::Files { known, changes, through, more } => {
            println!(
                "{}",
                json!({"known":known,"changes":changes,"through":through.to_string(),"more":more,"reread":false})
            );
            anyhow::ensure!(known, "file history is unavailable on this machine");
        }
        TimelineTold::Reread => {
            println!("{}", json!({"known":true,"changes":[],"through":"0","more":true,"reread":true}));
            anyhow::bail!("the file history has changed; start again without --after");
        }
        _ => anyhow::bail!("the machine did not answer with file changes"),
    }
    Ok(())
}

pub(super) fn item(to: &str, turn: Option<String>, item: String) -> anyhow::Result<()> {
    let (resident, machine) = crate::targets::conversation(to)?;
    let Reply::ItemDetail { detail, .. } = crate::ask::call(Call::ItemDetail { resident, machine, turn, item })?.0
    else {
        anyhow::bail!("the machine did not return the item")
    };
    println!("{}", serde_json::to_string_pretty(&detail)?);
    anyhow::ensure!(detail.is_some(), "the host has no saved details for this item");
    Ok(())
}

/// Live-only watches avoid loading a conversation's entire history or draft.
pub(super) fn notices(to: &str) -> anyhow::Result<()> {
    let (resident, machine) = crate::targets::conversation(to)?;
    let world = World::here()?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(30), async {
            let mut watch = world.watch_live(resident, machine).await?;
            while let Some(event) = watch.next().await? {
                if let Watched::Now { kept, .. } = event {
                    let pending: Vec<_> = kept
                        .into_iter()
                        .filter_map(|word| {
                            word.undelivered.map(|failure| json!({"id":word.id,"at":failure.at,"job":failure.job}))
                        })
                        .collect();
                    println!("{}", serde_json::to_string_pretty(&pending)?);
                    return Ok(());
                }
            }
            anyhow::bail!("the conversation closed before reporting pending notices")
        })
        .await?
    })
}
