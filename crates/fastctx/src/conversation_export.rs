//! `fastctx conversation export`: a conversation as Markdown
//! (`fastctx_client::conversation::export`), printed or written to a file.

use std::path::PathBuf;

use fastctx_client::World;

pub(crate) fn run(conversation: &str, out: Option<PathBuf>) -> anyhow::Result<()> {
    let (resident, machine) = crate::targets::conversation(conversation)?;
    let world = World::here()?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    match out {
        Some(path) => {
            runtime.block_on(fastctx_client::conversation::export::save(&world, resident, machine, &path))?;
            println!("wrote {}", path.display());
        }
        None => {
            let ready = runtime.block_on(fastctx_client::conversation::export::prepare(&world, resident, machine))?;
            ready.write_to(std::io::stdout().lock())?;
        }
    }
    Ok(())
}
