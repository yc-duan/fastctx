//! The same queue and operation receipts as the interactive clients.
//! Do not include the user's unsent draft or its editing coordinates.

use clap::Args;
use fastctx_client::World;
use fastctx_types::{
    NoticeId,
    composer::{Change, Mutation, Queued, Request},
};
use serde_json::{Value, json};

#[derive(Args)]
pub(super) struct Options {
    conversation: String,
    /// Send this message now, even if the agent is still working.
    #[arg(long, value_name = "MESSAGE", conflicts_with = "remove")]
    send: Option<NoticeId>,
    /// Discard the selected queued message.
    #[arg(long, value_name = "MESSAGE")]
    remove: Option<NoticeId>,
    /// Move a queued message or command before another, or to the end.
    #[arg(long="move",value_name="MESSAGE",conflicts_with_all=["send","remove"])]
    move_id: Option<NoticeId>,
    /// Insert the message immediately before this one.
    #[arg(long, requires = "move_id", value_name = "MESSAGE")]
    before: Option<NoticeId>,
    /// Print a compact JSON snapshot.
    #[arg(long)]
    json: bool,
}

fn summary(entry: &Queued) -> Value {
    json!({
        "id":entry.id, "from":entry.from, "text":entry.draft.text, "sending":entry.sending,
        "files":entry.draft.attachments.iter().map(|f|&f.file.name).collect::<Vec<_>>(),
        "uploads":entry.draft.uploads.len(), "editing":entry.editing, "error":entry.error, "returned":entry.returned,
    })
}

pub(super) fn run(args: Options) -> anyhow::Result<()> {
    let (resident, machine) = crate::targets::conversation(&args.conversation)?;
    let world = World::here()?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    anyhow::ensure!(args.before.is_none() || args.move_id != args.before, "a message cannot be moved before itself");
    let change = args.move_id.map(|id| Change::Move { id, before: args.before }).or_else(|| {
        args.send.map(|id| Change::SendQueued { id }).or_else(|| args.remove.map(|id| Change::Delete { id }))
    });
    let request = match change {
        Some(change) => Request::Mutate {
            mutation: Box::new(Mutation { operation: fastctx_client::composer::watch_id()?, change }),
        },
        None => Request::Read,
    };
    let reply = runtime.block_on(world.composer(resident, machine, request))?;
    let state = reply.composer;
    if args.json {
        println!(
            "{}",
            json!({
                "queue":state.queue.iter().map(summary).collect::<Vec<_>>(),
                "unobserved":state.unobserved.iter().map(summary).collect::<Vec<_>>(),
                "held":state.held, "landed":reply.landed, "delivery":reply.delivery, "commands":state.commands,
            })
        );
        return Ok(());
    }
    if let Some(landed) = reply.landed {
        println!("{}", serde_json::to_string(&landed)?);
    }
    if state.queue.is_empty() && state.unobserved.is_empty() && state.commands.is_empty() {
        println!("No queued input.");
        return Ok(());
    }
    if let Some(why) = state.held {
        println!("{why}");
    }
    let mut commands = state.commands.iter().peekable();
    let mut previous = None;
    for entry in &state.queue {
        while commands.peek().is_some_and(|cmd| cmd.after.as_ref() == previous) {
            println!("{}  queued command", commands.next().expect("peeked command").id);
        }
        print_entry(entry);
        previous = Some(&entry.id);
    }
    for command in commands {
        println!("{}  queued command", command.id);
    }
    if !state.unobserved.is_empty() {
        println!("Delivery unconfirmed (not queued for resending):");
        for entry in &state.unobserved {
            print_entry(entry);
        }
    }
    Ok(())
}

fn print_entry(entry: &Queued) {
    let text = entry.draft.text.lines().next().unwrap_or_default();
    let status = if entry.sending {
        "  [sending]"
    } else if entry.editing {
        "  [editing]"
    } else {
        ""
    };
    println!("{}  {}{status}  {text}", entry.id, entry.from);
    for file in &entry.draft.attachments {
        println!("  {}", file.file.name);
    }
    if !entry.draft.uploads.is_empty() {
        println!("  {} pending uploads", entry.draft.uploads.len());
    }
    if let Some(reason) = &entry.error {
        println!("  {reason}");
    }
}
