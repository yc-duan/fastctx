//! What the user asked of a conversation (compact, fork, one of its
//! host's own commands), as its node tells it in the conversation
//! (`fastctx_control`): a breathing mark while it is done; then what came
//! of it in its place, or nothing where the conversation shows that
//! already, as a compaction's own line does or the fork that opens.

use fastctx_types::session::control::{Control, ControlState, Controlled, PendingControl};
use ratatui::text::{Line, Span};

use crate::app::Ctx;
use crate::design::Role;
use crate::{markdown, paint, text};

/// The command as an event's metadata holds it, where it does.
pub fn told(metadata: &serde_json::Value) -> Option<PendingControl> {
    serde_json::from_value(metadata.get("fastctx_control")?.clone()).ok()
}

/// The name a command goes by after its slash.
pub fn name(control: &Control) -> String {
    match control {
        Control::Command { name, .. } => name.clone(),
        Control::Compact => "compact".into(),
        Control::CancelControl { .. } => "cancel".into(),
        Control::Model { .. } => "model".into(),
        Control::Rename { .. } => "rename".into(),
        Control::Fork { .. } => "fork".into(),
        Control::Rewind { .. } => "rewind".into(),
        Control::Agents => "agents".into(),
        Control::AgentMessages { .. } => "agent".into(),
        Control::Answer { .. } => "answer".into(),
        Control::Goal { .. } => "goal".into(),
    }
}

/// What the host said in words as it did the command.
pub fn said(row: &PendingControl) -> Option<&str> {
    match row.result.as_deref() {
        Some(Controlled::Done { said } | Controlled::Reported { said, .. }) => {
            said.as_deref().map(str::trim).filter(|said| !said.is_empty())
        }
        _ => None,
    }
}

/// Whether what the host said is more than a line beside the command
/// holds: it is shown under it, when asked for.
pub fn opens(row: &PendingControl) -> bool {
    row.state == ControlState::Completed
        && !shows_itself(row)
        && said(row).is_some_and(|said| said.chars().count() > 80 || said.contains('\n'))
}

/// Whether the conversation shows what the command did already: the line
/// of a compaction, the new name, the turn a review or a skill starts.
fn shows_itself(row: &PendingControl) -> bool {
    matches!(name(&row.control).as_str(), "compact" | "fork" | "rename" | "model" | "review")
        || matches!(&row.control, Control::Command { path: Some(_), .. })
}

pub fn lines(ctx: &Ctx, row: &PendingControl, open: bool, width: usize) -> Vec<Line<'static>> {
    let look = &ctx.look;
    let words = &ctx.words;
    let name = name(&row.control);
    let one = |mark: Span<'static>, said: String, role: Role, more: Option<&str>| {
        let mut spans = vec![mark, Span::raw(" "), Span::styled(said, look.text(role))];
        if let Some(more) = more.map(text::first_line).filter(|more| !more.is_empty()) {
            spans.push(Span::styled(format!("  {more}"), look.text(Role::Faint)));
        }
        paint::fit_line(&Line::from(spans), width)
    };
    let done = || Span::styled("✓", look.text(Role::Muted));
    let cross = || Span::styled("✕", look.text(Role::Wrong));
    let error = row.error.as_deref();
    match row.state {
        ControlState::Waiting | ControlState::Cancelled => Vec::new(),
        ControlState::Running => {
            let mark = Span::styled("●", look.faded(Role::Alive, ctx.breath));
            vec![one(mark, words.command_running(&name), Role::Muted, None)]
        }
        ControlState::Failed => vec![one(cross(), words.command_failed(&name), Role::Wrong, error)],
        ControlState::Uncertain => {
            let mark = Span::styled("–", look.text(Role::Caution));
            vec![one(mark, words.command_unsure(&name), Role::Caution, error)]
        }
        ControlState::Completed => match row.result.as_deref() {
            // The host's own words, as it said them.
            Some(Controlled::Refused { said, .. }) => {
                let mut lines = text::wrap_plain(said, look.text(Role::Wrong), width.saturating_sub(2));
                for (index, line) in lines.iter_mut().enumerate() {
                    line.spans.insert(0, if index == 0 { Span::raw(" ") } else { Span::raw("  ") });
                    if index == 0 {
                        line.spans.insert(0, cross());
                    }
                }
                lines
            }
            Some(Controlled::Rewound { files_restored, .. }) => {
                vec![one(done(), words.command_rewound(*files_restored).to_string(), Role::Muted, None)]
            }
            Some(Controlled::ForkIncomplete { why, .. }) => {
                vec![one(cross(), words.command_fork_partial().to_string(), Role::Wrong, Some(why))]
            }
            Some(Controlled::SideAnswer { reply }) => {
                let said = reply.get("text").and_then(|text| text.as_str()).map(str::to_string);
                markdown::render(&said.unwrap_or_else(|| reply.to_string()), width, look)
            }
            // What shows itself: the model chosen, the fork opened.
            Some(
                Controlled::Selected { .. }
                | Controlled::ModelMenu { .. }
                | Controlled::Forked { .. }
                | Controlled::Agents { .. }
                | Controlled::AgentMessages { .. },
            ) => Vec::new(),
            _ => {
                if let Control::Goal { objective } = &row.control {
                    return vec![one(done(), words.command_goal_set(&text::first_line(objective)), Role::Muted, None)];
                }
                if shows_itself(row) {
                    return Vec::new();
                }
                let said = said(row);
                if !opens(row) {
                    return vec![one(done(), words.command_ran(&name), Role::Muted, said)];
                }
                let mark = if open { " ▾" } else { " ▸" };
                let mut head = one(done(), words.command_ran(&name), Role::Muted, None);
                head.spans.push(Span::styled(mark, look.text(Role::Faint)));
                let mut lines = vec![head];
                if open {
                    // A host's output, as it wrote it.
                    for line in said.unwrap_or_default().lines() {
                        let line = Line::from(Span::styled(format!("  {line}"), look.text(Role::Muted)));
                        lines.push(paint::fit_line(&line, width));
                    }
                }
                lines
            }
        },
    }
}
