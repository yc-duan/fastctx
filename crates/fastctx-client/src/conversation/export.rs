//! A conversation as Markdown, to keep or hand on: who said what in the
//! order it was said, its plans, and what the agent did as one line each.
//! Thinking and tool output are left out.

use fastctx_types::ResidentId;
use fastctx_types::session::{Happened, SessionEvent, Speaker, ToolStatus, What};

/// The Markdown of `events`, the history of `resident`.
pub fn markdown(resident: &ResidentId, events: &[SessionEvent]) -> String {
    let agent = match resident.as_str().split('-').next() {
        Some("claude") => "Claude",
        Some("codex") => "Codex",
        Some("antigravity") => "Antigravity",
        _ => "Agent",
    };
    let mut writing = Writing { out: vec![format!("# {resident}")], speaker: String::new(), tools: Vec::new() };
    for event in said_order(events) {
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
                    let detail = crate::shown::tool_detail(tool);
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

/// The events in the order the conversation was said: the user's words that
/// began a turn before what the turn did, where the World heard them only
/// after the turn's first steps, as the host's own record has them. Words
/// said into a turn already begun keep their place.
fn said_order(events: &[SessionEvent]) -> Vec<&SessionEvent> {
    let mut order: Vec<&SessionEvent> = Vec::with_capacity(events.len());
    for event in events {
        if let Happened::Heard { turn: Some(turn), from: Some(Speaker::User { .. }), .. } = &event.happened {
            let begun =
                order.iter().any(|seen| matches!(&seen.happened, Happened::Heard { turn: Some(t), .. } if t == turn));
            let first =
                order.iter().position(|seen| matches!(&seen.happened, Happened::Finished { turn: t, .. } if t == turn));
            if let (false, Some(at)) = (begun, first) {
                order.insert(at, event);
                continue;
            }
        }
        order.push(event);
    }
    order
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
