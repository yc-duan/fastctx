//! `fastctx conversation export`: a conversation as Markdown
//! (`fastctx_client::conversation::export`), printed or written to a file.

use std::path::PathBuf;

use fastctx_client::conversation::export::markdown;
use fastctx_client::{Conversation, World};

pub(crate) fn run(conversation: &str, out: Option<PathBuf>) -> anyhow::Result<()> {
    let (resident, machine) = crate::targets::conversation(conversation)?;
    let world = World::here()?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let history = runtime
        .block_on(async { Conversation::watch(&world, resident.clone(), machine).await.map(|(_, history)| history) })?;
    let markdown = markdown(&resident, &history);
    match out {
        Some(path) => {
            std::fs::write(&path, markdown)?;
            println!("wrote {}", path.display());
        }
        None => print!("{markdown}"),
    }
    Ok(())
}
