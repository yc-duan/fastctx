//! Render the installer's plan without publishing it or starting a node.

use super::{Places, homes::Homes, shown};
use fastctx_install::apply::{self, Edits, Host};
use fastctx_types::logins::{Change, ChangePreview, FileHow};

pub(super) fn show(places: &Places, homes: &Homes, into: bool, workbench: bool, take_back: bool) -> anyhow::Result<()> {
    let edits = if take_back { Edits::TakeBack } else { Edits::Keep };
    let others = homes.others()?;
    let mut plans = Vec::new();
    for (mut places, hosts) in homes.places(places, into)? {
        if workbench {
            places.workbench = Some(true);
        }
        for (host, selected) in [(Host::Codex, hosts.codex), (Host::Claude, hosts.claude)] {
            if selected {
                plans.push(apply::preview(&places, host, into, edits)?);
            }
        }
    }
    for (agent, home) in others {
        plans.push(apply::agent_preview(places, agent, &home, into, take_back)?);
    }
    println!("Preview only. No changes will be made.");
    for plan in plans {
        print_plan(&plan, workbench, take_back);
    }
    Ok(())
}

fn print_plan(plan: &ChangePreview, workbench: bool, take_back: bool) {
    println!("\n{}  {}", plan.agent, shown(&plan.dir));
    if plan.into {
        if take_back && plan.cards.iter().any(|card| card.change == Change::Legacy) {
            println!(
                "  Save the Codex configuration, instructions and earlier registration in the Fastctx kept directory before restoring the integration."
            );
        }
        println!("  Connect the run tool using Fastctx's MCP server.");
        if workbench {
            println!("  Open the workbench. Fastctx may run conversations and read usage with this login.");
        }
        if plan.keeps_shell {
            println!("  This agent keeps its own shell. Activity shows only commands run through Fastctx.");
        } else if plan.cards.iter().any(|card| card.change == Change::Shell) {
            println!("  Disable the agent's built-in shell. Commands will depend on Fastctx.");
        }
        if plan.cards.iter().any(|card| card.change == Change::Consent) {
            println!("  Fastctx-managed conversations can execute without per-action approval.");
        }
    } else {
        println!("  Close the workbench where open and restore settings owned by Fastctx.");
    }
    for file in &plan.files {
        let action = match file.how {
            FileHow::Created => "create",
            FileHow::Changed => "edit",
            FileHow::Removed => "remove",
        };
        println!("  {action} {}", shown(&file.path));
        for entry in &file.items {
            println!("    {}", entry.item);
        }
    }
    for command in &plan.commands {
        println!("  run {command}");
    }
    if let Some(limit) = &plan.output_limit {
        println!("  shared output limit {} to {} (requires --raise-output-limit)", limit.current, limit.requested);
    }
    for kept in &plan.kept {
        println!("  keep {} ({})", kept.location, kept.reason);
    }
    if plan.files.is_empty() && plan.commands.is_empty() {
        println!("  No host file changes.");
    }
}
