//! A conversation as Markdown, as the app exports it, to keep or hand on:
//! who said what in the order it was said, its plans, and what the agent
//! did as one line each. Thinking and tool output are left out.

use std::path::PathBuf;

use fastctx_client::{Conversation, World};
use fastctx_types::ResidentId;
use fastctx_types::session::{Happened, SessionEvent, Speaker, ToolStatus, What};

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

/// The Markdown of `events`, the history of `resident`.
fn markdown(resident: &ResidentId, events: &[SessionEvent]) -> String {
    let agent = match resident.as_str().split('-').next() {
        Some("claude") => "Claude",
        Some("codex") => "Codex",
        Some("antigravity") => "Antigravity",
        _ => "Agent",
    };
    let mut writing = Writing { out: vec![format!("# {resident}")], speaker: String::new(), tools: Vec::new() };
    for event in events {
        match &event.happened {
            Happened::Heard { from, text, .. } => {
                let who = match from {
                    None | Some(Speaker::User { .. }) => "You".to_string(),
                    Some(Speaker::World) => "The World".to_string(),
                    Some(Speaker::Page { page }) => page.to_string(),
                    Some(Speaker::Resident { address }) => format!("{} ({})", address.resident, address.machine),
                };
                writing.turn_to(&who);
                writing.out.push(text.clone());
            }
            Happened::Finished { item, .. } => match &item.what {
                What::Message { text } if !text.trim().is_empty() => {
                    writing.turn_to(agent);
                    writing.out.push(text.clone());
                }
                What::Plan { text } => {
                    writing.turn_to(agent);
                    writing.out.push(format!("**Plan**\n\n{text}"));
                }
                What::Tool(tool) => {
                    if writing.speaker != agent {
                        writing.turn_to(agent);
                    }
                    let failed = matches!(tool.status, ToolStatus::Failed | ToolStatus::Declined);
                    let detail = fastctx_client::shown::tool_detail(tool);
                    writing.tools.push(format!("- {} {detail}{}", tool.name, if failed { " (failed)" } else { "" }));
                }
                _ => {}
            },
            _ => {}
        }
    }
    writing.flush();
    let mut text = writing.out.join("\n\n");
    text.push('\n');
    text
}

struct Writing {
    out: Vec<String>,
    speaker: String,
    tools: Vec<String>,
}

impl Writing {
    /// What the agent did goes as one list, between what was said.
    fn flush(&mut self) {
        if !self.tools.is_empty() {
            self.out.push(self.tools.join("\n"));
            self.tools.clear();
        }
    }

    fn turn_to(&mut self, who: &str) {
        self.flush();
        if who != self.speaker {
            self.out.push(format!("## {who}"));
            self.speaker = who.to_string();
        }
    }
}
