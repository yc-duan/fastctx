//! The conversation's commands, as `/` at the head of the words lists
//! them: the few the World does to any conversation it holds (compact,
//! rename, fork, stop, set its goal), each where the conversation takes
//! it; the skills the account keeps in Fastctx; and its host's own, as the
//! host lists them now. A World control stands for its name on every host;
//! the host's command of that name is kept behind it for words the control
//! takes none of (`/compact` with instructions). The model is not chosen
//! here but in its own panel.
//!
//! What came of a command is told in the conversation by its node; beside
//! the place to type is said only what never reached it.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::Address;
use fastctx_types::session::control::{CommandArguments, Control, ControlKind, Controlled, Offers};
use ratatui::text::{Line, Span};

use super::TalkPage;
use crate::app::{Act, Ctx, Job};
use crate::design::Role;
use crate::pages::{Page, quiet, wrong};
use crate::paint::Row;
use crate::text;
use crate::view::Ask;

/// The most commands listed over the place to type at once.
const LISTED: usize = 8;

#[derive(Clone)]
pub(super) struct Command {
    pub name: String,
    pub description: String,
    /// What it takes after its name, as its host hints it.
    pub args: Option<String>,
    pub arguments: CommandArguments,
    pub does: Does,
    /// Where it comes from, said beside it.
    pub source: String,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Does {
    Compact,
    Rename,
    Fork,
    Stop,
    Goal,
    /// One of the account's skills, asked for in the words as `$name`.
    Skill,
    /// The host's own, with the host's identity for it where it is a
    /// skill; `behind`, where a control of the World's stands for its name.
    Host {
        path: Option<String>,
        behind: bool,
    },
}

/// The list under `/` as the keys left it.
#[derive(Default)]
pub(super) struct Slash {
    at: usize,
    /// The words it was closed over with Esc: it stays closed until they
    /// change.
    left: Option<String>,
}

/// What follows a turn taken back.
pub(super) enum After {
    Nothing,
    /// The words go back to the place to type, to be changed.
    Edit(String),
    /// The words are said again.
    Resay(String),
}

/// What came back for the commands.
pub(super) enum Came {
    Offers(Result<Box<Offers>, String>),
    Controlled { control: Control, after: After, result: Result<Controlled, String> },
}

/// A command typed at the head of the words: `/NAME`, the name of letters,
/// digits, `-`, `_` and `:` as the hosts write theirs, then what it takes.
/// Words that begin with a path, such as `/Users/me/notes.md`, are words.
pub(super) fn typed(text: &str) -> Option<(String, String)> {
    let rest = text.strip_prefix('/')?;
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-'))).unwrap_or(rest.len());
    let (name, after) = rest.split_at(end);
    if name.is_empty() || !(after.is_empty() || after.starts_with(char::is_whitespace)) {
        return None;
    }
    Some((name.to_string(), after.trim().to_string()))
}

impl TalkPage {
    /// Asks what the conversation offers now.
    pub(super) fn ask_offers(&mut self) -> Ask {
        self.offers_asked = Some(Instant::now());
        let (resident, machine) = self.target();
        Ask::new(move |world| async move {
            Came::Offers(
                world
                    .offers(resident, Some(machine))
                    .await
                    .map(|(_, offers)| Box::new(offers))
                    .map_err(|error| error.to_string()),
            )
        })
    }

    /// Asks again where what is held is none, was gathered while its host
    /// was not running, or is no longer new.
    pub(super) fn offers_anew(&mut self) -> Option<Ask> {
        let age = self.offers_asked.map(|asked| asked.elapsed().as_secs());
        let stale = match &self.offers {
            None => age.is_none_or(|age| age >= 2),
            Some(offers) if offers.gathering => age.is_none_or(|age| age >= 2),
            Some(_) => age.is_none_or(|age| age >= 30),
        };
        stale.then(|| self.ask_offers())
    }

    /// The commands the conversation offers now: the World's for the
    /// controls it takes, the account's skills, then its host's.
    pub(super) fn commands(&self, ctx: &Ctx) -> Vec<Command> {
        let words = &ctx.words;
        let Some(offers) = &self.offers else { return Vec::new() };
        // Compaction, and a review that starts a turn of its own, wait for
        // the turn at work to end; a node that keeps them until then takes
        // them at any time.
        let busy = self.busy();
        let waits = |name: &str| busy && !offers.control_queue && matches!(name, "compact" | "review");
        let takes = |kind: ControlKind| offers.controls.contains(&kind);
        let world = |name: &str, description: &str, args: Option<&str>, does: Does| Command {
            name: name.to_string(),
            description: description.to_string(),
            args: args.map(str::to_string),
            arguments: if args.is_some() { CommandArguments::Required } else { CommandArguments::None },
            does,
            source: "Fastctx".to_string(),
        };
        let mut commands = Vec::new();
        if takes(ControlKind::Compact) && !waits("compact") {
            commands.push(world("compact", words.slash_compact(), None, Does::Compact));
        }
        if takes(ControlKind::Rename) {
            commands.push(world("rename", words.slash_rename(), Some(words.slash_rename_args()), Does::Rename));
        }
        if takes(ControlKind::Fork) {
            commands.push(world("fork", words.slash_fork(), None, Does::Fork));
        }
        commands.push(world("stop", words.slash_stop(), None, Does::Stop));
        if offers.control_goal {
            commands.push(world("goal", words.slash_goal(), Some(words.slash_goal_args()), Does::Goal));
        }
        let standing: Vec<String> = commands.iter().map(|command| command.name.clone()).collect();
        for skill in &offers.skills {
            commands.push(Command {
                name: skill.name.clone(),
                description: skill.description.clone(),
                args: None,
                arguments: CommandArguments::Optional,
                does: Does::Skill,
                source: words.slash_skill().to_string(),
            });
        }
        // The model is chosen in its panel alone: no `/model`, the World's
        // or the host's.
        for command in &offers.commands {
            if command.path.is_none() && (command.name == "model" || waits(&command.name)) {
                continue;
            }
            commands.push(Command {
                name: command.name.clone(),
                description: command.description.clone(),
                args: command.args.clone(),
                arguments: command.arguments,
                does: Does::Host {
                    path: command.path.clone(),
                    // A skill keeps its own name even where it is a
                    // control's: it is the host's file, not the command.
                    behind: command.path.is_none() && standing.contains(&command.name),
                },
                source: command.source.clone().unwrap_or_default(),
            });
        }
        commands
    }

    /// What runs for `/name args`: the World's control, unless words follow
    /// that it takes none of and the host's command of that name takes them.
    fn command_for(&self, ctx: &Ctx, name: &str, args: &str) -> Option<Command> {
        let commands: Vec<Command> = self.commands(ctx).into_iter().filter(|command| command.name == name).collect();
        let behind = |command: &Command| matches!(command.does, Does::Host { behind: true, .. });
        let first = commands.iter().find(|command| !behind(command))?;
        if !args.is_empty()
            && first.arguments == CommandArguments::None
            && !matches!(first.does, Does::Host { .. } | Does::Skill)
            && let Some(host) =
                commands.iter().find(|command| behind(command) && command.arguments != CommandArguments::None)
        {
            return Some(host.clone());
        }
        Some(first.clone())
    }

    /// The commands whose names answer what is typed after `/`, where the
    /// list is open: nothing but a name begun stands in the place to type.
    pub(super) fn listed(&self, ctx: &Ctx) -> Option<Vec<Command>> {
        if self.cursor.is_some() || self.gone.is_some() {
            return None;
        }
        let typed = self.editor.text();
        let begun = typed.strip_prefix('/')?;
        if !begun.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-')) {
            return None;
        }
        if self.slash.left.as_deref() == Some(typed) {
            return None;
        }
        let begun = begun.to_lowercase();
        let commands: Vec<Command> = self
            .commands(ctx)
            .into_iter()
            .filter(|command| !matches!(command.does, Does::Host { behind: true, .. }))
            .collect();
        // Names that begin with what is typed, then those that hold it.
        let (mut first, mut then) = (Vec::new(), Vec::new());
        for command in commands {
            let name = command.name.to_lowercase();
            if name.starts_with(&begun) {
                first.push(command);
            } else if name.contains(&begun) {
                then.push(command);
            }
        }
        first.append(&mut then);
        Some(first)
    }

    /// A key while the list is open; none where the key is for the words.
    pub(super) fn slash_key(&mut self, ctx: &Ctx, key: &KeyEvent, listed: &[Command]) -> Option<Act> {
        let last = listed.len().saturating_sub(1);
        self.slash.at = self.slash.at.min(last);
        match key.code {
            KeyCode::Esc => self.slash.left = Some(self.editor.text().to_string()),
            KeyCode::Up if !listed.is_empty() => self.slash.at = self.slash.at.saturating_sub(1),
            KeyCode::Down if !listed.is_empty() => self.slash.at = (self.slash.at + 1).min(last),
            KeyCode::Tab => {
                let command = listed.get(self.slash.at)?;
                self.editor.set(&format!("/{} ", command.name));
            }
            KeyCode::Enter => {
                let Some(command) = listed.get(self.slash.at).cloned() else {
                    // Nothing answers the name, as the list says: it is not
                    // said to the agent.
                    return Some(match self.offers_anew() {
                        Some(ask) => Act::Ask(ask),
                        None => Act::Stay,
                    });
                };
                return Some(self.run_command(ctx, command, String::new()));
            }
            _ => {
                self.slash.at = 0;
                return None;
            }
        }
        Some(Act::Stay)
    }

    /// The words typed are a command: it is run, not said.
    pub(super) fn run_typed(&mut self, ctx: &Ctx, name: &str, args: String) -> Act {
        match self.command_for(ctx, name, &args) {
            Some(command) => self.run_command(ctx, command, args),
            None => {
                let words = &ctx.words;
                let said =
                    if self.offers.is_some() { words.slash_unknown(name) } else { words.slash_unread().to_string() };
                self.note = Some(wrong(ctx, said));
                match self.offers_anew() {
                    Some(ask) => Act::Ask(ask),
                    None => Act::Stay,
                }
            }
        }
    }

    fn run_command(&mut self, ctx: &Ctx, command: Command, args: String) -> Act {
        let words = &ctx.words;
        if command.arguments == CommandArguments::Required && args.is_empty() {
            // It waits in the place to type for what it takes.
            self.editor.set(&format!("/{} ", command.name));
            let usage = format!("/{} {}", command.name, command.args.clone().unwrap_or_default());
            self.note = Some(quiet(ctx, words.slash_needs(usage.trim_end())));
            return Act::Stay;
        }
        self.editor.clear();
        self.slash = Slash::default();
        self.note = None;
        let control = match command.does {
            Does::Stop => return self.stop(ctx),
            Does::Skill => return self.say(format!("${} {args}", command.name).trim_end().to_string()),
            Does::Compact => Control::Compact,
            Does::Rename => Control::Rename { name: args },
            Does::Fork => Control::Fork { through: None, side: false },
            Does::Goal => Control::Goal { objective: args },
            Does::Host { path, .. } => Control::Command { name: command.name, args, path },
        };
        self.control(control, After::Nothing)
    }

    /// Asks the conversation's node to do `control`.
    pub(super) fn control(&mut self, control: Control, after: After) -> Act {
        let (resident, machine) = self.target();
        let asked = control.clone();
        Act::Ask(Ask::new(move |world| async move {
            let result = world
                .control(resident, Some(machine), asked)
                .await
                .map(|(_, controlled)| controlled)
                .map_err(|error| error.to_string());
            Came::Controlled { control, after, result }
        }))
    }

    /// Asks its turn to stop.
    pub(super) fn stop(&mut self, ctx: &Ctx) -> Act {
        self.stopping = true;
        self.note = Some(quiet(ctx, ctx.words.stopping()));
        Act::Do(Job::Stop { resident: self.address.resident.clone(), machine: self.address.machine.clone() })
    }

    pub(super) fn slash_came(&mut self, ctx: &Ctx, came: Came) -> Act {
        let words = &ctx.words;
        match came {
            Came::Offers(Ok(offers)) => {
                if offers.model.is_some() {
                    self.model = offers.model.clone();
                }
                // The commands that wait, as the node holds them now.
                for control in offers.pending_controls.iter().chain(&offers.pending_newer) {
                    self.control_told(control.clone());
                }
                self.offers = Some(*offers);
            }
            // The commands are asked for again when next needed.
            Came::Offers(Err(_)) => {}
            Came::Controlled { control, after, result } => {
                let name = crate::transcript::commands::name(&control);
                // A node that tells commands in the conversation shows them
                // there, as they run and as they end.
                let told = self.offers.as_ref().is_some_and(|offers| offers.controls_told);
                // The conversation is back before the turn: what was to
                // follow does. A host says so in its own way, some with no
                // more than that it was done.
                let rewound = matches!(control, Control::Rewind { .. })
                    && matches!(
                        result,
                        Ok(Controlled::Rewound { .. }
                            | Controlled::Done { .. }
                            | Controlled::Reported { queued: None, .. })
                    );
                if rewound {
                    self.cursor = None;
                    self.top = None;
                    match after {
                        After::Nothing => {}
                        After::Edit(said) => {
                            if self.editor.is_empty() {
                                self.editor.set(&said);
                            }
                        }
                        After::Resay(said) => return self.say(said),
                    }
                    return match self.offers_anew_after() {
                        Some(ask) => Act::Ask(ask),
                        None => Act::Stay,
                    };
                }
                match result {
                    Err(why) => {
                        self.note = Some(wrong(ctx, words.talk_not_done(&crate::problem::said(&ctx.words, &why))))
                    }
                    Ok(Controlled::Refused { said, .. }) => {
                        if !told {
                            self.note = Some(wrong(ctx, text::first_line(&said)));
                        }
                    }
                    Ok(Controlled::Forked { resident }) => return self.open_fork(ctx, resident, None),
                    Ok(Controlled::ForkIncomplete { resident, why }) => {
                        return self.open_fork(ctx, resident, Some(why));
                    }
                    Ok(Controlled::ModelMenu { models, model, effort, service_tier }) => {
                        if let Some(offers) = &mut self.offers {
                            offers.models = models;
                            offers.model = model;
                            offers.effort = effort;
                            offers.service_tier = service_tier;
                        }
                        return self.chosen(ctx, "model");
                    }
                    Ok(Controlled::Selected { model, effort }) => {
                        if let Some(offers) = &mut self.offers {
                            offers.model = model.clone().or(offers.model.take());
                            offers.effort = effort;
                        }
                        if model.is_some() {
                            self.model = model;
                        }
                        self.note = Some(quiet(ctx, words.model_next_turn(&self.model_said(ctx))));
                    }
                    Ok(Controlled::Rewound { .. }) => {}
                    Ok(Controlled::Reported { queued: Some(_), .. }) => {
                        self.note = Some(quiet(ctx, words.slash_queued(&name)));
                    }
                    Ok(Controlled::Done { said } | Controlled::Reported { said, .. }) => {
                        // The speed chosen is the login's from now on.
                        let tier = matches!(&control, Control::Command { name, .. } if name == "tier");
                        if tier {
                            if let (Some(offers), Control::Command { args, .. }) = (&mut self.offers, &control) {
                                offers.service_tier = Some(args.clone());
                            }
                            self.note = Some(quiet(ctx, words.model_next_turn(&self.model_said(ctx))));
                        } else if !told {
                            let said = said.as_deref().map(text::first_line).filter(|said| !said.is_empty());
                            self.note = Some(quiet(ctx, said.unwrap_or_else(|| words.command_ran(&name))));
                        }
                    }
                    Ok(Controlled::SideAnswer { reply }) => {
                        if !told {
                            let said = reply.get("text").and_then(|text| text.as_str()).unwrap_or_default();
                            self.transcript.note(said.to_string(), Role::Text);
                        }
                    }
                    Ok(Controlled::Agents { .. } | Controlled::AgentMessages { .. }) => {}
                }
                // What it offers may have changed with what was done.
                if let Some(ask) = self.offers_anew_after() {
                    return Act::Ask(ask);
                }
            }
        }
        Act::Stay
    }

    /// Asks what it offers again after something was done to it, where
    /// that was not asked a moment ago.
    fn offers_anew_after(&mut self) -> Option<Ask> {
        self.offers_asked.is_none_or(|asked| asked.elapsed().as_millis() >= 500).then(|| self.ask_offers())
    }

    /// The fork opens over this conversation, a conversation of its own.
    fn open_fork(&mut self, ctx: &Ctx, fork: Address, partial: Option<String>) -> Act {
        let mut page =
            TalkPage::at(fork, self.agent.clone(), self.town.clone(), self.project.clone(), self.here.clone());
        page.held_by_world = self.held_by_world;
        if let Some(why) = partial {
            let said = format!(
                "{}{}{}",
                ctx.words.command_fork_partial(),
                ctx.words.colon(),
                crate::problem::said(&ctx.words, &why)
            );
            page.note = Some(wrong(ctx, said));
        }
        Act::Push(Page::Talk(Box::new(page)))
    }

    /// The list under `/` as rows over the place to type, and which of them
    /// is chosen; at most `LISTED`, those around the one chosen.
    pub(super) fn slash_rows(&self, ctx: &Ctx, listed: &[Command]) -> (Vec<Row>, Option<usize>) {
        let look = &ctx.look;
        let words = &ctx.words;
        if listed.is_empty() {
            let said = if self.offers.is_some() { words.slash_none() } else { words.slash_reading() };
            return (vec![Row::new(quiet(ctx, said))], None);
        }
        let at = self.slash.at.min(listed.len() - 1);
        let first = (at + 1).saturating_sub(LISTED).min(listed.len().saturating_sub(LISTED));
        let rows = listed
            .iter()
            .enumerate()
            .skip(first)
            .take(LISTED)
            .map(|(index, command)| {
                let mut left = vec![Span::styled(format!("/{}", command.name), look.text(Role::Text))];
                if let Some(args) = command.args.as_deref().filter(|args| !args.is_empty()) {
                    left.push(Span::styled(format!(" {args}"), look.text(Role::Faint)));
                }
                left.push(Span::styled(
                    format!("   {}", text::first_line(&command.description)),
                    look.text(Role::Muted),
                ));
                Row::new(Line::from(left))
                    .right(Line::from(Span::styled(command.source.clone(), look.text(Role::Faint))))
                    .item(index - first)
            })
            .collect();
        (rows, Some(at - first))
    }
}
