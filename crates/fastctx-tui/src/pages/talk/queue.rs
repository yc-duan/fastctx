//! The words and commands that wait while the agent works, as the
//! conversation's node keeps them in one line: listed over the place to
//! type, in the order they will go. One of them is steered into the turn
//! at work, changed, removed, or moved before or after its neighbours; a
//! command that waits is withdrawn. Tab leads to the line from the place
//! to type.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::NoticeId;
use fastctx_types::composer::{Change, Composer, Target, Updated};
use fastctx_types::session::control::{Control, ControlState, PendingControl};
use ratatui::text::{Line, Span};

use super::TalkPage;
use super::shared::Base;
use super::slash::After;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::{quiet, wrong};
use crate::paint::Row;
use crate::text;
use crate::transcript::commands;
use crate::view::Ask;

/// One thing that waits in the line.
pub(super) enum Waiting {
    Words {
        id: NoticeId,
        text: String,
        attachments: usize,
        /// Another device is changing it.
        editing: bool,
        /// On its way to the host.
        sending: bool,
        error: Option<String>,
        returned: Option<fastctx_types::composer::Returned>,
        /// Handed over with no outcome learnt: kept apart, never sent again.
        unobserved: bool,
    },
    Command {
        id: String,
        name: String,
        /// Whether the node keeps it a place among the words.
        placed: bool,
    },
}

impl Waiting {
    fn id(&self) -> String {
        match self {
            Waiting::Words { id, .. } => id.to_string(),
            Waiting::Command { id, .. } => id.clone(),
        }
    }
}

/// A queued message being changed here.
pub(super) struct Editing {
    id: NoticeId,
    base: Base,
    /// The words that stood in the place to type, put back afterwards.
    stashed: String,
}

/// What came of a change to the line.
pub(super) enum Came {
    Changed(Result<Box<Updated>, String>),
    /// A queued message's change was written, and its hold let go.
    Edited(Result<Box<Updated>, String>),
}

impl TalkPage {
    /// What waits, in the order it will go: a command with no place among
    /// the words first, then those kept before every word, then each word
    /// with the commands kept after it; last, words whose outcome was never
    /// learnt.
    pub(super) fn waiting(&self) -> Vec<Waiting> {
        let Some(composer) = &self.shared.latest else { return Vec::new() };
        let command = |id: &str| {
            let control = self.controls.get(id).filter(|control| control.state == ControlState::Waiting)?;
            Some(commands::name(&control.control))
        };
        let placed = |after: Option<&NoticeId>| -> Vec<Waiting> {
            composer
                .commands
                .iter()
                .filter(|one| one.after.as_ref() == after)
                .filter_map(|one| {
                    Some(Waiting::Command { id: one.id.to_string(), name: command(one.id.as_str())?, placed: true })
                })
                .collect()
        };
        let mut waiting: Vec<Waiting> = self
            .controls
            .values()
            .filter(|control| control.state == ControlState::Waiting && !control.automatic)
            .filter(|control| !composer.commands.iter().any(|one| one.id.as_str() == control.id))
            .map(|control| Waiting::Command {
                id: control.id.clone(),
                name: commands::name(&control.control),
                placed: false,
            })
            .collect();
        waiting.extend(placed(None));
        let words = |queued: &fastctx_types::composer::Queued, unobserved: bool| Waiting::Words {
            id: queued.id.clone(),
            text: queued.draft.text.clone(),
            attachments: queued.draft.attachments.len(),
            editing: queued.editing,
            sending: queued.sending,
            error: queued.error.clone(),
            returned: queued.returned,
            unobserved,
        };
        for queued in &composer.queue {
            waiting.push(words(queued, false));
            waiting.extend(placed(Some(&queued.id)));
        }
        waiting.extend(composer.unobserved.iter().map(|queued| words(queued, true)));
        waiting
    }

    /// The line as rows over the place to type; under them the reason it
    /// stands still, where it does.
    pub(super) fn queue_rows(&self, ctx: &Ctx) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut rows = Vec::new();
        for (item, waiting) in self.waiting().iter().enumerate() {
            let (left, right) = match waiting {
                Waiting::Words { text, attachments, editing, sending, error, returned, unobserved, .. } => {
                    let mut said = text::first_line(text);
                    if *attachments > 0 {
                        said = format!("{said}  {}", words.queue_attached(*attachments));
                    }
                    let state = match (error, unobserved, sending, editing) {
                        _ if returned.is_some() => {
                            Span::styled(words.queue_returned(*returned), look.text(Role::Caution))
                        }
                        (Some(error), ..) => Span::styled(text::first_line(error), look.text(Role::Wrong)),
                        (None, true, ..) => Span::styled(words.queue_unobserved(), look.text(Role::Caution)),
                        (None, false, true, _) => Span::styled(words.queue_going(), look.text(Role::Faint)),
                        (None, false, false, true) => Span::styled(words.queue_editing(), look.text(Role::Faint)),
                        _ => Span::styled(words.queue_waits(), look.text(Role::Faint)),
                    };
                    (
                        Line::from(vec![
                            Span::styled("◦  ", look.text(Role::Faint)),
                            Span::styled(said, look.text(Role::Muted)),
                        ]),
                        Line::from(state),
                    )
                }
                Waiting::Command { name, .. } => (
                    Line::from(vec![
                        Span::styled("◦  ", look.text(Role::Faint)),
                        Span::styled(format!("/{name}"), look.text(Role::Muted)),
                    ]),
                    Line::from(Span::styled(words.queue_waits(), look.text(Role::Faint))),
                ),
            };
            rows.push(Row::new(left).right(right).item(item));
        }
        if let Some(held) = self.shared.latest.as_ref().and_then(|composer| composer.held.as_ref())
            && !rows.is_empty()
        {
            let reason = self.shared.latest.as_ref().and_then(|c| c.queue.iter().find_map(|q| q.returned));
            let said = if reason.is_some() {
                words.queue_review().to_owned()
            } else {
                format!("{}  {}", words.queue_held(), text::first_line(held))
            };
            rows.push(Row::new(Line::from(Span::styled(said, look.text(Role::Caution)))));
        }
        rows
    }

    /// A change to the line asked of its node.
    pub(super) fn queue_change(&mut self, change: Change) -> Act {
        let (resident, machine) = self.target();
        Act::Ask(Ask::new(move |world| async move {
            let result = match fastctx_client::composer::watch_id() {
                Ok(operation) => world
                    .update_composer(resident, Some(machine), fastctx_types::composer::Mutation { operation, change })
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            Came::Changed(result)
        }))
    }

    /// A key while the line has the keys.
    pub(super) fn queue_key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let waiting = self.waiting();
        let Some(at) = self.queue_at.map(|at| at.min(waiting.len().saturating_sub(1))) else { return Act::Stay };
        let Some(chosen) = waiting.get(at) else {
            self.queue_at = None;
            return Act::Stay;
        };
        self.queue_at = Some(at);
        // Where a thing moved before lands: before the one named, or last.
        let before = |index: usize| -> Option<NoticeId> { waiting.get(index).and_then(|one| one.id().parse().ok()) };
        match (key.code, chosen) {
            (KeyCode::Esc, _) => self.queue_at = None,
            (KeyCode::Tab, _) => {
                self.queue_at = None;
                self.picked = self.colleagues().first().map(fastctx_client::town::address);
            }
            (KeyCode::Up | KeyCode::Char('k'), _) => self.queue_at = Some(at.saturating_sub(1)),
            (KeyCode::Down | KeyCode::Char('j'), _) => self.queue_at = Some((at + 1).min(waiting.len() - 1)),
            // Into the turn at work, at its next opening.
            (KeyCode::Enter, Waiting::Words { id, unobserved: false, sending: false, .. }) => {
                return self.queue_change(Change::SendQueued { id: id.clone() });
            }
            (KeyCode::Char('e'), Waiting::Words { id, unobserved: false, sending: false, .. }) => {
                return self.queue_edit(ctx, id.clone());
            }
            (KeyCode::Char('d') | KeyCode::Delete, Waiting::Words { id, sending: false, .. }) => {
                return self.queue_change(Change::Delete { id: id.clone() });
            }
            (KeyCode::Char('d') | KeyCode::Delete, Waiting::Command { id, .. }) => {
                return self.control(Control::CancelControl { id: id.clone() }, After::Nothing);
            }
            (KeyCode::Char('K'), Waiting::Words { unobserved: false, .. } | Waiting::Command { placed: true, .. })
                if at > 0 =>
            {
                let (Ok(id), Some(before)) = (chosen.id().parse(), before(at - 1)) else { return Act::Stay };
                self.queue_at = Some(at - 1);
                return self.queue_change(Change::Move { id, before: Some(before) });
            }
            (KeyCode::Char('J'), Waiting::Words { unobserved: false, .. } | Waiting::Command { placed: true, .. })
                if at + 1 < waiting.len() =>
            {
                let Ok(id) = chosen.id().parse() else { return Act::Stay };
                self.queue_at = Some(at + 1);
                return self.queue_change(Change::Move { id, before: before(at + 2) });
            }
            _ => {}
        }
        Act::Stay
    }

    /// The keys said at the foot while the line has them.
    pub(super) fn queue_keys<'a>(&self, ctx: &'a Ctx) -> Vec<(&'a str, &'a str)> {
        let words = &ctx.words;
        let waiting = self.waiting();
        let mut keys = Vec::new();
        match self.queue_at.and_then(|at| waiting.get(at)) {
            Some(Waiting::Words { unobserved: false, sending: false, .. }) => {
                keys.push(("Enter", words.queue_key_steer()));
                keys.push(("e", words.key_edit()));
                keys.push(("d", words.queue_key_remove()));
                keys.push(("K J", words.queue_key_move()));
            }
            Some(Waiting::Words { .. }) => keys.push(("d", words.queue_key_remove())),
            Some(Waiting::Command { placed, .. }) => {
                keys.push(("d", words.queue_key_withdraw()));
                if *placed {
                    keys.push(("K J", words.queue_key_move()));
                }
            }
            None => {}
        }
        keys.push(("↑↓", words.key_choose()));
        keys.push(("Esc", words.key_back_to_typing()));
        keys
    }

    /// Takes the queued message `id` into the place to type to be changed:
    /// it is held from going meanwhile.
    fn queue_edit(&mut self, ctx: &Ctx, id: NoticeId) -> Act {
        let Some(watch) = self.shared.watch.clone() else { return Act::Stay };
        let Some(queued) =
            self.shared.latest.as_ref().and_then(|composer| composer.queue.iter().find(|one| one.id == id))
        else {
            return Act::Stay;
        };
        let stashed = self.editor.text().to_string();
        self.editor.set(&queued.draft.text);
        self.editing = Some(Editing { id: id.clone(), base: Base::of(&queued.draft), stashed });
        self.queue_at = None;
        self.note = Some(quiet(ctx, ctx.words.queue_editing_here()));
        self.queue_change(Change::Editing { id, watch, editing: true })
    }

    /// Ends the change of a queued message: written where `save`, and its
    /// hold let go either way; the words that stood here come back.
    pub(super) fn queue_edit_end(&mut self, ctx: &Ctx, save: bool) -> Act {
        let Some(editing) = self.editing.take() else { return Act::Stay };
        let text = self.editor.text().to_string();
        self.editor.set(&editing.stashed);
        self.note = None;
        let Some(watch) = self.shared.watch.clone() else { return Act::Stay };
        let edit = save.then(|| editing.base.edit(Target::Queued { id: editing.id.clone() }, &text)).flatten();
        // Words changed to nothing are the message removed.
        if save && text.trim().is_empty() {
            return self.queue_change(Change::Delete { id: editing.id });
        }
        let _ = ctx;
        let (resident, machine) = self.target();
        let id = editing.id;
        Act::Ask(Ask::new(move |world| async move {
            let update = |change: Change| {
                let (world, resident, machine) = (world.clone(), resident.clone(), machine.clone());
                async move {
                    let operation = fastctx_client::composer::watch_id().map_err(|error| error.to_string())?;
                    world
                        .update_composer(
                            resident,
                            Some(machine),
                            fastctx_types::composer::Mutation { operation, change },
                        )
                        .await
                        .map_err(|error| error.to_string())
                }
            };
            let written = match edit {
                Some(change) => update(change).await.map(Some),
                None => Ok(None),
            };
            // The hold is let go whether or not the change was written.
            let released = update(Change::Editing { id, watch, editing: false }).await;
            Came::Edited(match (written, released) {
                (Err(why), _) => Err(why),
                (Ok(_), Ok(updated)) => Ok(Box::new(updated)),
                (Ok(Some(updated)), Err(_)) => Ok(Box::new(updated)),
                (Ok(None), Err(why)) => Err(why),
            })
        }))
    }

    /// The node's telling of the line after a change to it.
    fn queue_took(&mut self, composer: Composer) {
        if self.shared.latest.as_ref().is_none_or(|latest| composer.revision >= latest.revision) {
            self.shared.latest = Some(composer);
        }
        let count = self.waiting().len();
        self.queue_at = self.queue_at.filter(|_| count > 0).map(|at| at.min(count - 1));
    }

    pub(super) fn queue_came(&mut self, ctx: &Ctx, came: Came) -> Act {
        match came {
            Came::Changed(Ok(updated)) | Came::Edited(Ok(updated)) => self.queue_took(updated.composer),
            Came::Changed(Err(why)) | Came::Edited(Err(why)) => {
                self.note = Some(wrong(ctx, ctx.words.talk_not_done(&crate::problem::said(&ctx.words, &why))));
            }
        }
        Act::Stay
    }

    /// A command moved on, as an event or the node's offers tell it.
    pub(super) fn control_told(&mut self, control: PendingControl) {
        self.controls.insert(control.id.clone(), control);
    }
}
