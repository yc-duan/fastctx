//! Prints a conversation as the terminal interface lays it out, every item
//! in turn, as plain text: what is compared with the host's own record of
//! the conversation (`tui-plan/tools/transcript_agree.py`):
//! `cargo run -p fastctx-tui --features preview --example transcript_text --
//! <resident> <machine> [width]`.

use anyhow::Context;
use fastctx_client::World;
use fastctx_client::conversation::Conversation;
use fastctx_tui::app::Ctx;
use fastctx_tui::design::{Depth, Look, Theme};
use fastctx_tui::transcript::Transcript;
use fastctx_tui::words::{Lang, Words};
use fastctx_types::{MachineName, ResidentId};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let resident: ResidentId = args.next().context("which conversation?")?.parse()?;
    let machine: MachineName = args.next().context("on which machine?")?.parse()?;
    let width = args.next().map(|cells| cells.parse()).transpose()?.unwrap_or(200usize);
    let world = World::here_keeping().context("finding this user's World")?;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let (_conversation, history) = runtime.block_on(Conversation::open(&world, resident, (&machine).into()))?;
    let ctx = Ctx {
        look: Look { depth: Depth::Mono, theme: Theme::WarmBlack },
        words: Words::new(Lang::Zh),
        now: jiff::Timestamp::now(),
        breath: 0.0,
        frame: 0,
        conversations: true,
        world: None,
    };
    let mut transcript = Transcript::new(Some(machine));
    transcript.history(history);
    for line in transcript.lines(&ctx, width).iter() {
        let text: String = line.spans.iter().map(|span| span.content.as_ref()).collect();
        println!("{}", text.trim_end());
    }
    Ok(())
}
