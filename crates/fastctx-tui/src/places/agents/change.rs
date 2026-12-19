//! The World's tools put into a login, brought up to date, or taken out,
//! and its workbench opened or closed: first what would change is shown,
//! each change with the files it touches as diffs and the commands it
//! runs, and nothing is written until the user says so. Then each step is
//! shown as it was done, and how the whole ended.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::logins::{ChangeEnd, ChangePreview, FileHow, LoginChange, Step, StepState};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::Key;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::diff;
use crate::kit::scroll::Scroll;
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// What is to be done to the login.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    /// The World's tools are put in.
    Apply,
    /// They are brought up to date; what the user changed of them since is
    /// written as this release writes it where `take_back`.
    Update {
        take_back: bool,
    },
    Remove,
    /// Its workbench is opened or closed, the tools staying in.
    Workbench(bool),
}

impl Intent {
    /// Whether the tools are in afterwards, whether the user's changes are
    /// taken back, and what becomes of the workbench.
    fn asked(self) -> (bool, bool, Option<bool>) {
        match self {
            Intent::Apply => (true, false, None),
            Intent::Update { take_back } => (true, take_back, None),
            Intent::Remove => (false, false, None),
            Intent::Workbench(on) => (true, false, Some(on)),
        }
    }
}

enum Came {
    Preview(Result<Box<ChangePreview>, String>),
    Changed(Result<Box<LoginChange>, String>),
}

pub struct ChangePage {
    crumbs: Vec<String>,
    key: Key,
    intent: Intent,
    preview: Option<Box<ChangePreview>>,
    failed: Option<String>,
    /// The change is being made.
    working: bool,
    /// How it was made, once it was.
    change: Option<Box<LoginChange>>,
    scroll: Scroll,
    /// The rows as last laid out, and the width they were laid out for.
    built: Option<(usize, Vec<Row>)>,
}

impl ChangePage {
    pub fn new(crumbs: Vec<String>, key: Key, intent: Intent) -> Self {
        Self {
            crumbs,
            key,
            intent,
            preview: None,
            failed: None,
            working: false,
            change: None,
            scroll: Scroll::default(),
            built: None,
        }
    }

    fn ask_preview(&self) -> Ask {
        let key = self.key.clone();
        let (into, take_back, workbench) = self.intent.asked();
        Ask::new(move |world| async move {
            Came::Preview(
                world
                    .preview_agent_change(key.written(), key.agent, key.dir, into, take_back, workbench)
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string()),
            )
        })
    }

    /// Whether it ended well.
    fn done(&self) -> bool {
        matches!(self.change.as_ref().and_then(|change| change.end.as_ref()), Some(ChangeEnd::Done { .. }))
    }

    fn rows(&self, ctx: &Ctx, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let agent = words.agent(self.key.agent.as_str());
        let muted = look.text(Role::Muted);
        let said = |rows: &mut Vec<Row>, text: &str, role: Role| {
            rows.extend(text::wrap_plain(text, look.text(role), width).into_iter().map(Row::new));
        };
        let (into, _, workbench) = self.intent.asked();
        let mut rows = Vec::new();
        // What it is, and where.
        let title = match self.intent {
            Intent::Apply | Intent::Update { .. } => words.change_connect(&agent),
            Intent::Remove => words.change_remove(&agent),
            Intent::Workbench(true) => words.change_bench_open(&agent),
            Intent::Workbench(false) => words.change_bench_close(&agent),
        };
        rows.push(Row::new(Span::styled(title, look.text(Role::Text).add_modifier(Modifier::BOLD))).right(Line::from(
            Span::styled(format!("{} · {}", self.key.machine, self.key.dir.display()), look.text(Role::Faint)),
        )));
        rows.push(Row::blank());
        match workbench {
            Some(true) => said(&mut rows, words.change_bench_what(), Role::Muted),
            Some(false) => said(&mut rows, words.change_bench_closed(), Role::Muted),
            None if into => said(&mut rows, &words.change_about(&agent), Role::Muted),
            None => {}
        }
        let Some(preview) = &self.preview else {
            rows.push(Row::blank());
            rows.push(Row::new(match &self.failed {
                Some(why) => Span::styled(
                    format!("{}{}{}", words.change_unpreviewed(), words.colon(), text::first_line(why)),
                    look.text(Role::Wrong),
                ),
                None => Span::styled(words.lines_reading(), look.text(Role::Faint)),
            }));
            return rows;
        };
        if preview.cards.is_empty() && preview.commands.is_empty() {
            rows.push(Row::blank());
            rows.push(Row::new(Span::styled(words.change_same(), muted)));
        }
        // Each change: what it is, what it means, the files and commands.
        for card in &preview.cards {
            let (name, line) = words.change_card(card.change, preview.into, self.key.agent.as_str(), workbench);
            paint::open_section(&mut rows, paint::section(&name, look));
            said(&mut rows, &line, Role::Muted);
            if matches!(self.intent, Intent::Update { take_back: true })
                && card.change == fastctx_types::logins::Change::Legacy
            {
                said(&mut rows, words.legacy_copy(), Role::Text);
            }
            for file in &card.files {
                let how = match file.how {
                    FileHow::Created => words.changes_added(),
                    FileHow::Changed => words.changes_changed(),
                    FileHow::Removed => words.changes_removed(),
                };
                rows.push(Row::blank());
                rows.push(Row::new(Line::from(vec![
                    Span::styled(file.path.display().to_string(), look.text(Role::Text)),
                    Span::styled(format!("   {how}"), look.text(Role::Faint)),
                ])));
                let lines = diff::kept(&file.lines);
                rows.extend(diff::lines(ctx, &lines, width.saturating_sub(2)).into_iter().map(|mut line| {
                    line.spans.insert(0, Span::raw("  "));
                    Row::new(line)
                }));
                if let Some(more) = file.more {
                    rows.push(Row::new(Span::styled(
                        format!("  {}", words.more_lines_after(more as usize)),
                        look.text(Role::Faint),
                    )));
                }
            }
            for command in &card.commands {
                rows.push(Row::new(Line::from(vec![
                    Span::styled("  $ ", look.text(Role::Faint)),
                    Span::styled(command.clone(), look.text(Role::Text)),
                ])));
            }
        }
        // What stays as the user changed it, and what is asked of them.
        for kept in &preview.kept {
            rows.push(Row::blank());
            said(&mut rows, &words.left_alone(&kept.location, &kept.reason), Role::Muted);
        }
        if let Some(limit) = &preview.output_limit {
            rows.push(Row::blank());
            said(&mut rows, &words.change_raised(limit.current, limit.requested), Role::Caution);
        }
        if preview.keeps_shell {
            rows.push(Row::blank());
            said(&mut rows, words.change_keeps_shell(), Role::Muted);
        }
        if into && workbench.is_none() {
            paint::open_section(&mut rows, paint::section(words.change_never_title(), look));
            said(&mut rows, words.change_never(), Role::Muted);
        }
        // How it was made.
        if let Some(change) = &self.change {
            paint::open_section(&mut rows, paint::section(words.change_steps(), look));
            for step in &change.steps {
                let (mark, role) = match &step.state {
                    StepState::Running => ("…", Role::Muted),
                    StepState::Done => ("•", Role::Alive),
                    StepState::Failed { .. } => ("•", Role::Wrong),
                };
                let what = match &step.step {
                    Step::Program => words.change_step_program().to_string(),
                    Step::Command { command } => words.change_step_command(command),
                    Step::Files { .. } => words.change_step_files().to_string(),
                    Step::Check { scope } => words.change_step_check(scope),
                };
                rows.push(Row::new(Line::from(vec![
                    Span::styled(format!("{mark} "), look.text(role)),
                    Span::styled(what, look.text(Role::Text)),
                ])));
                if let StepState::Failed { reason } = &step.state {
                    said(&mut rows, &format!("  {}", text::first_line(reason)), Role::Wrong);
                }
            }
            rows.push(Row::blank());
            match &change.end {
                Some(ChangeEnd::Done { workbench: effective, leftovers, kept, .. }) => {
                    let verified = !change.steps.iter().any(|step| matches!(step.state, StepState::Failed { .. }));
                    let done = match self.intent {
                        Intent::Remove => words.change_removed(),
                        _ if !verified || workbench.is_some() => match effective.or(workbench) {
                            Some(true) => words.change_bench_opened(),
                            Some(false) => words.change_bench_shut(),
                            None => words.change_saved(),
                        },
                        _ => words.change_done(),
                    };
                    let role = if verified && leftovers.is_empty() { Role::Alive } else { Role::Caution };
                    said(&mut rows, done, role);
                    if !verified {
                        said(&mut rows, words.change_unverified(), Role::Wrong);
                    }
                    if !leftovers.is_empty() {
                        said(&mut rows, words.change_leftovers(), Role::Caution);
                        for detail in leftovers {
                            said(&mut rows, detail, Role::Muted);
                        }
                    }
                    for item in kept {
                        said(&mut rows, &words.left_alone(&item.location, &item.reason), Role::Muted);
                    }
                }
                Some(ChangeEnd::Failed { reason, .. }) => said(
                    &mut rows,
                    &format!("{}{}{}", words.change_failed(), words.colon(), text::first_line(reason)),
                    Role::Wrong,
                ),
                None => rows.push(Row::new(Span::styled(words.kit_working(), look.text(Role::Faint)))),
            }
        } else if !self.working {
            rows.push(Row::blank());
            said(&mut rows, if into { words.change_undo() } else { words.change_sessions_out() }, Role::Faint);
        }
        rows
    }
}

impl View for ChangePage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.ask_preview()]
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        self.built = None;
        match *came {
            Came::Preview(Ok(preview)) => {
                self.preview = Some(preview);
                self.failed = None;
            }
            Came::Preview(Err(why)) => self.failed = Some(why),
            Came::Changed(Ok(change)) => {
                self.working = false;
                self.change = Some(change);
            }
            Came::Changed(Err(why)) => {
                self.working = false;
                self.failed = Some(why);
                self.preview = None;
            }
        }
        Act::Stay
    }

    fn key(&mut self, _ctx: &Ctx, key: KeyEvent) -> Act {
        if self.scroll.key(&key) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') if !self.working => Act::Back,
            KeyCode::Enter if !self.working && !self.done() && (self.failed.is_some() || self.change.is_some()) => {
                self.failed = None;
                self.change = None;
                self.preview = None;
                self.built = None;
                self.scroll = Scroll::default();
                Act::Ask(self.ask_preview())
            }
            KeyCode::Enter if !self.working && self.change.is_none() => {
                let Some(preview) = &self.preview else { return Act::Stay };
                self.working = true;
                self.built = None;
                let key = self.key.clone();
                let (into, take_back, workbench) = self.intent.asked();
                // The limit is raised where the preview asked for it: the
                // user saw what it becomes.
                let raise = preview.output_limit.is_some();
                let expected = preview.fingerprint.clone();
                Act::Ask(Ask::new(move |world| async move {
                    Came::Changed(
                        world
                            .change_agent_login(
                                key.written(),
                                key.agent,
                                key.dir,
                                into,
                                raise,
                                take_back,
                                expected,
                                workbench,
                            )
                            .await
                            .map(Box::new)
                            .map_err(|error| error.to_string()),
                    )
                }))
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let width = parts.body.width as usize;
        if self.built.as_ref().is_none_or(|(built, _)| *built != width) {
            self.built = Some((width, self.rows(ctx, width)));
        }
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, look, &self.crumbs, &Line::default());
        let body = Rect { height: parts.body.height + 1, ..parts.body };
        if let Some((_, rows)) = &self.built {
            self.scroll.draw(ctx, buffer, body, rows);
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if !self.working && !self.done() && (self.failed.is_some() || self.change.is_some()) {
            keys.push(("Enter", words.change_review()));
        } else if self.preview.is_some() && self.change.is_none() && !self.working {
            keys.push((
                "Enter",
                match self.intent {
                    Intent::Apply => words.change_go_apply(),
                    Intent::Update { .. } => words.key_update_login(),
                    Intent::Remove => words.change_go_remove(),
                    Intent::Workbench(true) => words.change_go_open(),
                    Intent::Workbench(false) => words.change_go_close(),
                },
            ));
        }
        keys.push(("↑↓", words.key_scroll()));
        keys.push(("Esc", if self.done() { words.kit_close() } else { words.kit_back() }));
        paint::footer(buffer, parts.footer, look, &keys);
    }
}
