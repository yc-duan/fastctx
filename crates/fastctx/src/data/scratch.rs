//! Local working files are cleared by inventory identity, never by a supplied path.

use fastctx_types::Reply;
use fastctx_types::data::{DataCall, DataReply, DeletionOutcome};

#[derive(clap::Args)]
pub(super) struct Args {
    /// Show this device’s eligible working folders and policy as JSON.
    #[arg(long)]
    json: bool,
    /// Clear the named folders from this list, leaving all conversations intact.
    #[arg(long,num_args=1..,conflicts_with="days")]
    clear: Vec<String>,
    /// Delete these temporary files permanently. Otherwise only preview.
    #[arg(long, requires = "clear")]
    yes: bool,
    /// Remove remote working files after 1, 3, 7, 14 or 30 idle days. 0 disables removal.
    #[arg(long)]
    days: Option<u32>,
}

pub(super) fn run(args: Args) -> anyhow::Result<()> {
    if let Some(days) = args.days {
        let Reply::Data(DataReply::GuestDays { days }) = super::call(DataCall::GuestDays { days })? else {
            anyhow::bail!("unexpected retention reply")
        };
        if args.json {
            println!("{}", serde_json::json!({"guest_days":days}));
        } else if days == 0 {
            println!("remote working files are kept until cleared");
        } else {
            println!("remote working files are kept for {days} idle days");
        }
        return Ok(());
    }
    let mut local =
        super::list()?.local.ok_or_else(|| anyhow::anyhow!("update this machine to manage working files"))?;
    if !args.clear.is_empty() {
        for name in &args.clear {
            anyhow::ensure!(
                local.rooms.iter().any(|r| r.key.room == *name),
                "no working folder {name} in the current list"
            );
        }
        local.rooms.retain(|r| args.clear.contains(&r.key.room));
    }
    if !args.yes {
        if args.json {
            println!("{}", serde_json::to_string_pretty(&local)?);
            return Ok(());
        }
        if let Some(days) = local.guest_days {
            if days == 0 {
                println!("no automatic removal of remote working files")
            } else {
                println!("remote working files expire after {days} idle days");
            }
        }
        for room in &local.rooms {
            println!(
                "{}  {}  {}  {}{}",
                room.key.room,
                super::size(room.bytes),
                if room.guest { "remote" } else { "local" },
                room.title,
                if room.busy { " (busy)" } else { "" }
            );
        }
        if !args.clear.is_empty() {
            println!("add --yes to delete these working files permanently");
        }
        return Ok(());
    }
    let rooms = local.rooms.into_iter().map(|room| room.key).collect();
    let Reply::Data(DataReply::ScratchCleared { results }) = super::call(DataCall::ClearScratch { rooms })? else {
        anyhow::bail!("the cleanup was not confirmed")
    };
    if args.json {
        println!("{}", serde_json::to_string_pretty(&results)?);
    }
    let mut skipped = 0;
    for result in results {
        let status = match result.outcome {
            DeletionOutcome::Deleted { bytes, finishing } => {
                format!("cleared {} {}", super::size(bytes), finishing.unwrap_or_default())
            }
            DeletionOutcome::Failed { why } | DeletionOutcome::Refused { why } => {
                skipped += 1;
                why
            }
        };
        if !args.json {
            println!("{}  {status}", result.name)
        }
    }
    anyhow::ensure!(skipped == 0, "{skipped} working folders were not cleared");
    Ok(())
}
