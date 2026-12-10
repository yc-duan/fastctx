//! Prints a conversation as the terminal interface lays it out, every item
//! in turn, as plain text: what is compared with the host's own record of
//! the conversation (`tui-plan/tools/transcript_agree.py`):
//! `cargo run -p fastctx-tui --features preview --example transcript_text --
//! <resident> <machine> [width]`.

use anyhow::Context;
use fastctx_client::conversation::Conversation;
use fastctx_client::{Update, World};
use fastctx_tui::app::Ctx;
use fastctx_tui::design::{Depth, Look, Theme};
use fastctx_tui::transcript::{Seen, Transcript};
use fastctx_tui::words::{Lang, Words};
use fastctx_types::{MachineName, ResidentId};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let resident: ResidentId = args.next().context("which conversation?")?.parse()?;
    let machine: MachineName = args.next().context("on which machine?")?.parse()?;
    let width = args.next().map(|cells| cells.parse()).transpose()?.unwrap_or(200usize);
    let world = World::here_keeping().context("finding this user's World")?;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let (mut conversation, mut history) =
        runtime.block_on(Conversation::open(&world, resident.clone(), (&machine).into()))?;
    // What this device keeps comes first, its latest part; the whole history
    // follows, as the conversation page takes it. Read until nothing more
    // comes for a few seconds.
    runtime.block_on(async {
        loop {
            match tokio::time::timeout(std::time::Duration::from_secs(2), conversation.update()).await {
                Ok(Ok(Update::History(whole))) => history = whole,
                Ok(Ok(Update::Extended(more))) => history.extend(more),
                Ok(Ok(Update::Moment(moment))) => history.push(moment.event),
                Ok(Ok(_)) => {}
                Ok(Err(_)) | Err(_) => break,
            }
        }
    });
    // `TRANSCRIPT_EVENTS=1` prints the events as they came instead, one a
    // line and cut short, to see the order the record holds them in.
    if std::env::var_os("TRANSCRIPT_EVENTS").is_some() {
        for event in &history {
            let said = serde_json::to_string(event)?;
            let most = if std::env::var_os("TRANSCRIPT_WHOLE").is_some() { usize::MAX } else { 220 };
            println!("{}", said.chars().take(most).collect::<String>());
        }
        return Ok(());
    }
    let ctx = Ctx {
        look: Look { depth: Depth::Mono, theme: Theme::WarmBlack },
        words: Words::new(Lang::Zh),
        now: jiff::Timestamp::now(),
        breath: 0.0,
        frame: 0,
        conversations: true,
        world: None,
    };
    // `TRANSCRIPT_EXPORT=1` prints the conversation's Markdown export instead.
    if std::env::var_os("TRANSCRIPT_EXPORT").is_some() {
        print!("{}", fastctx_client::conversation::export::markdown(&resident, &history));
        return Ok(());
    }
    let mut transcript = Transcript::new(Some(machine));
    transcript.history(history);
    // `TRANSCRIPT_KINDS=1` heads each item's lines with what it is.
    let kinds = std::env::var_os("TRANSCRIPT_KINDS").is_some();
    for (index, block) in transcript.blocks(&ctx, width).iter().enumerate() {
        if kinds {
            let kind = match transcript.seen(index) {
                Seen::Heard { .. } => "heard",
                Seen::Message { .. } => "message",
                _ => "other",
            };
            println!("\u{1}{kind}");
        }
        for line in block.lines.iter() {
            let text: String = line.spans.iter().map(|span| span.content.as_ref()).collect();
            println!("{}", text.trim_end());
        }
    }
    Ok(())
}
