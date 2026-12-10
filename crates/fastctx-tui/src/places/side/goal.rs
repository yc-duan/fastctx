//! A conversation's goal: the words it is kept working toward, how it
//! stands, what stopped it and what its sentinel made of the stop, what it
//! said on being done, and the goals it had before. The user sets one,
//! rewrites it, pauses it, lets it go on and clears it from here.
//!
//! A change is made over the version the page shows; where the goal was
//! changed elsewhere meanwhile it is read again and the change made over
//! that, a few times, unless it is no longer the goal the user was looking
//! at.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_client::World;
use fastctx_types::ResidentId;
use fastctx_types::access::{HubAccount, Written};
use fastctx_types::goals::runtime::Verdict;
use fastctx_types::goals::{
    self, Author, Goal, PastGoal, PastOutcome, PendingAction, Request, Status, StopKind, Updated, UserChange,
};
use fastctx_types::sentinel_settings::{Settings, SettingsReply, SettingsView, WriteSettings};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::Of;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::copy;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Confirm};
use crate::kit::scroll::Scroll;
use crate::paint::{self, Row};
use crate::view::{Ask, Got, Sub, View};
use crate::words::clock;
use crate::{markdown, text, who};

/// What the node says of a standing goal it paused for want of anything to
/// wake it: told apart from the other pauses by these words.
const UNWOKEN: &str = "The standing goal stopped twice in a row with nothing left to wake it.";

/// How often a change is made again over a goal changed elsewhere.
const TRIES: usize = 3;

/// What the user does to the goal.
#[derive(Clone)]
enum Change {
    /// These words are the goal: a new one where none goes on, else the
    /// one that goes on rewritten.
    Write {
        objective: String,
        standing: bool,
    },
    Pause,
    Resume,
    Clear,
}

/// Why a change was not made.
enum Failed {
    /// The goal is another one now, or kept changing.
    Elsewhere,
    Why(String),
}

/// What came back for the page.
enum Came {
    /// The goal as it stands, read or told as it changes.
    Stands(Result<Box<goals::View>, String>),
    Changed(Change, Result<Box<goals::View>, Failed>),
    Past(Result<Vec<PastGoal>, String>),
    /// The account's settings that say whether it keeps goals at all.
    Features(Result<SettingsReply, String>),
}

enum Over {
    Write(Form),
    Clear(Confirm),
}

pub struct GoalPage {
    of: Of,
    view: Option<Box<goals::View>>,
    failed: Option<String>,
    /// The goals it had before, the latest first.
    past: Vec<PastGoal>,
    /// The account's settings, where they were read: goals are kept for an
    /// account only once it turned them on.
    features: Option<SettingsView>,
    over: Option<Over>,
    /// A change is on its way.
    working: bool,
    /// Said at the foot: what was done, or what went wrong.
    said: Option<(String, bool)>,
    scroll: Scroll,
}

/// The goal with `change` made, over the version last seen.
async fn changed(
    world: World,
    resident: ResidentId,
    machine: Written,
    account: Option<HubAccount>,
    mut seen: Option<Box<goals::View>>,
    change: Change,
) -> Result<Box<goals::View>, Failed> {
    let why = |error: fastctx_client::Error| Failed::Why(error.to_string());
    // The goal the user was looking at, where the change is to that one.
    let meant = seen.as_ref().and_then(|view| view.goal.as_ref()).map(|goal| goal.id.clone());
    for _ in 0..TRIES {
        let view = match seen.take() {
            Some(view) => view,
            None => match world
                .goal(resident.clone(), Some(machine.clone()), account.clone(), Request::Read)
                .await
                .map_err(why)?
            {
                Updated::Goal { view } => view,
                _ => return Err(Failed::Elsewhere),
            },
        };
        let stands = view.goal.as_ref();
        let change = match &change {
            Change::Write { objective, standing } => match stands {
                Some(goal) if goal.status != Status::Complete => UserChange::Edit { objective: objective.clone() },
                _ => UserChange::Open { objective: objective.clone(), standing: *standing },
            },
            // Pausing, going on and clearing are meant for the goal that
            // was shown, not for one set since.
            _ if stands.map(|goal| &goal.id) != meant.as_ref() => return Err(Failed::Elsewhere),
            // Already as the user wants it, by another's doing meanwhile.
            Change::Pause if stands.is_some_and(|goal| goal.status == Status::Paused) => return Ok(view),
            Change::Resume if stands.is_some_and(|goal| goal.status == Status::Active) => return Ok(view),
            Change::Pause => UserChange::Pause,
            Change::Resume => UserChange::Resume,
            Change::Clear => UserChange::Clear,
        };
        let operation = fastctx_client::composer::watch_id().map_err(|error| Failed::Why(error.to_string()))?;
        let request = Request::Change { operation, expected: view.version, change };
        // Changed elsewhere meanwhile, it is read again and tried once more.
        let made = world.goal(resident.clone(), Some(machine.clone()), account.clone(), request).await.map_err(why)?;
        if let Updated::Goal { view } = made {
            return Ok(view);
        }
    }
    Err(Failed::Elsewhere)
}

/// How the goal stands as the user is told: a stop seen here and not yet in
/// its record shows as the pause it will be.
pub fn status(view: &goals::View) -> Option<Status> {
    let goal = view.goal.as_ref()?;
    let pausing = view.pending.as_ref().is_some_and(|pending| pending.action == PendingAction::Pause);
    Some(if pausing { Status::Paused } else { goal.status })
}

/// Why the goal is paused, in the interface's words: the agent pauses only
/// at the user's word; a review, or assistance that ended, is the World's,
/// left for the user to decide.
pub fn paused(ctx: &Ctx, view: &goals::View) -> String {
    let words = &ctx.words;
    let stop = match (&view.pending, &view.goal) {
        (None, Some(goal)) => goal.stop.as_ref(),
        _ => None,
    };
    let Some(stop) = stop else { return words.goal_paused_asked().to_string() };
    match stop.kind {
        StopKind::Review if stop.reason == UNWOKEN => words.goal_paused_unwoken().to_string(),
        StopKind::User => words.goal_paused_by_hand().to_string(),
        StopKind::Quota => words.goal_paused_quota(stop.resume_at.map(|at| clock(at, ctx.now)).as_deref()),
        StopKind::Review | StopKind::Assistance => words.goal_paused_world().to_string(),
        _ => words.goal_paused_asked().to_string(),
    }
}

impl GoalPage {
    pub fn new(of: Of) -> Self {
        Self {
            of,
            view: None,
            failed: None,
            past: Vec::new(),
            features: None,
            over: None,
            working: false,
            said: None,
            scroll: Scroll::default(),
        }
    }

    fn target(&self) -> (ResidentId, Written) {
        (self.of.address.resident.clone(), Written::from(&self.of.address.machine))
    }

    fn goal(&self) -> Option<&Goal> {
        self.view.as_ref().and_then(|view| view.goal.as_ref())
    }

    fn status(&self) -> Option<Status> {
        self.view.as_ref().and_then(|view| status(view))
    }

    fn read(&self, ctx: &Ctx) -> Ask {
        let (resident, machine) = self.target();
        let account = self.of.working_for(ctx);
        Ask::new(move |world| async move {
            Came::Stands(match world.goal(resident, Some(machine), account, Request::Read).await {
                Ok(Updated::Goal { view }) => Ok(view),
                Ok(other) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            })
        })
    }

    /// Reads the account's settings, or writes them as `change` has them.
    fn features(&self, ctx: &Ctx, change: Option<WriteSettings>) -> Ask {
        let (hub, account) = self.of.account(ctx);
        Ask::new(move |world| async move {
            Came::Features(world.sentinel_settings(hub, account, change).await.map_err(|error| error.to_string()))
        })
    }

    /// Whether the account is known to keep no goals.
    fn off(&self) -> bool {
        self.features.as_ref().is_some_and(|view| !view.settings.goals)
    }

    fn read_past(&self, ctx: &Ctx) -> Ask {
        let (resident, machine) = self.target();
        let account = self.of.working_for(ctx);
        Ask::new(move |world| async move {
            Came::Past(match world.goal(resident, Some(machine), account, Request::Past).await {
                Ok(Updated::Past { past }) => Ok(past.goals),
                Ok(_) => Ok(Vec::new()),
                Err(error) => Err(error.to_string()),
            })
        })
    }

    fn change(&mut self, ctx: &Ctx, change: Change) -> Act {
        if self.working {
            return Act::Stay;
        }
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let (resident, machine) = self.target();
        let account = self.view.as_ref().map(|view| view.account.clone()).or_else(|| self.of.working_for(ctx));
        let seen = self.view.clone();
        Act::Ask(Ask::new(move |world| async move {
            let result = changed(world, resident, machine, account, seen, change.clone()).await;
            Came::Changed(change, result)
        }))
    }

    /// The form the goal is written in: a new one may be a standing one.
    fn write(&mut self, ctx: &Ctx) {
        let words = &ctx.words;
        let going = self.goal().filter(|goal| goal.status != Status::Complete);
        let mut fields = vec![
            Field::lines(
                "objective",
                words.goal_title(),
                going.map(|goal| goal.objective.as_str()).unwrap_or_default(),
            )
            .hint(words.goal_ask())
            .needed(),
        ];
        let (title, finish) = match going {
            Some(_) => (words.goal_rewrite(), words.kit_save()),
            None => {
                fields.push(Field::toggle("standing", words.goal_standing(), false).hint(words.goal_standing_tip()));
                (words.goal_set(), words.goal_set())
            }
        };
        self.over = Some(Over::Write(Form::new(title, finish, fields)));
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        match &mut self.over {
            Some(Over::Write(form)) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let change = Change::Write { objective: form.text("objective"), standing: form.on("standing") };
                    form.working(ctx);
                    return self.change(ctx, change);
                }
            },
            Some(Over::Clear(confirm)) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    return self.change(ctx, Change::Clear);
                }
            },
            None => {}
        }
        Act::Stay
    }

    /// Who set the goal.
    fn author(&self, ctx: &Ctx, goal: &Goal) -> String {
        let words = &ctx.words;
        match &goal.created_by {
            Author::User { .. } => words.you().to_string(),
            Author::Resident { address } if *address == self.of.address => words.goal_by_itself().to_string(),
            Author::Resident { address } => who::address_name(ctx, address),
            Author::World => words.the_world().to_string(),
        }
    }

    fn rows(&self, ctx: &Ctx, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut rows = Vec::new();
        let muted = look.text(Role::Muted);
        let said = |rows: &mut Vec<Row>, text: &str, role: Role| {
            rows.extend(text::wrap_plain(text, look.text(role), width).into_iter().map(Row::new));
        };
        match (self.goal(), self.status()) {
            (Some(goal), Some(status)) => {
                let (mark, role) = match status {
                    Status::Active => ("•", Role::Alive),
                    Status::Paused => ("◦", Role::Caution),
                    Status::Blocked => ("!", Role::Caution),
                    Status::Complete => ("•", Role::Muted),
                };
                let mut left = vec![
                    Span::styled(format!("{mark} "), look.text(role)),
                    Span::styled(words.goal_state(status), look.text(Role::Text).add_modifier(Modifier::BOLD)),
                ];
                if goal.standing {
                    left.push(Span::styled(format!("  ·  {}", words.goal_standing_goal()), muted));
                }
                if let (Status::Paused, Some(view)) = (status, &self.view) {
                    left.push(Span::styled(format!("  ·  {}", paused(ctx, view)), muted));
                }
                let right = format!("{}  ·  {}", self.author(ctx, goal), words.ago(goal.created_at, ctx.now));
                rows.push(Row::new(Line::from(left)).right(Line::from(Span::styled(right, look.text(Role::Faint)))));
                rows.push(Row::blank());
                said(&mut rows, &goal.objective, Role::Text);
                // What stopped it, where that says more than the state does.
                let pending = self.view.as_ref().and_then(|view| view.pending.as_ref());
                let reason = pending.map(|pending| pending.reason.as_str()).or(goal
                    .stop
                    .as_ref()
                    // The user's own pause and the one for want of
                    // anything to wake it are said by the state's line.
                    .filter(|stop| status == Status::Paused && stop.kind != StopKind::User && stop.reason != UNWOKEN)
                    .map(|stop| stop.reason.as_str()));
                if let Some(reason) = reason.filter(|reason| !reason.trim().is_empty()) {
                    rows.push(Row::blank());
                    said(&mut rows, reason, Role::Muted);
                }
                let stated = match status {
                    Status::Complete => Some(words.goal_done_said()),
                    Status::Blocked => Some(words.goal_blocked_said()),
                    _ => None,
                };
                if let (Some(title), Some(statement)) = (stated, &goal.statement)
                    && !statement.trim().is_empty()
                {
                    paint::open_section(&mut rows, paint::section(title, look));
                    rows.extend(markdown::render(statement, width, look).into_iter().map(Row::new));
                }
                // What its sentinel last made of a stop.
                if let Some(review) = &goal.runtime.last_review {
                    let looked = match &review.verdict {
                        Verdict::Sound { reason } => vec![(None, reason.as_str())],
                        Verdict::Advice { looked, saw, thinks } => vec![
                            (Some(words.goal_looked()), looked.as_str()),
                            (Some(words.goal_saw()), saw.as_str()),
                            (Some(words.goal_thinks()), thinks.as_str()),
                        ],
                        Verdict::Failed { .. } => Vec::new(),
                    };
                    if !looked.is_empty() {
                        let at = Span::styled(words.goal_looked_at(&clock(review.at, ctx.now)), look.text(Role::Faint));
                        let title = paint::section(words.goal_sentinel(), look).right(Line::from(at));
                        paint::open_section(&mut rows, title);
                        for (label, text) in looked {
                            if let Some(label) = label {
                                rows.push(Row::new(Span::styled(label, muted)));
                            }
                            said(&mut rows, text, Role::Text);
                        }
                    }
                }
            }
            _ if self.off() => {
                rows.push(Row::new(Span::styled(words.goal_off(), look.text(Role::Text))));
                rows.push(Row::blank());
                said(&mut rows, words.goal_off_what(), Role::Muted);
            }
            _ if self.view.is_some() => rows.push(Row::new(Span::styled(words.goal_none(), look.text(Role::Faint)))),
            _ => match &self.failed {
                Some(why) => rows.push(Row::new(Span::styled(
                    format!("{}{}{}", words.goal_unreadable(), words.colon(), text::first_line(why)),
                    look.text(Role::Wrong),
                ))),
                None => rows.push(Row::new(Span::styled(words.goal_reading(), look.text(Role::Faint)))),
            },
        }
        if !self.past.is_empty() {
            paint::open_section(&mut rows, paint::section(words.goal_earlier(), look));
            for past in &self.past {
                let outcome = match past.outcome {
                    PastOutcome::Complete => words.goal_state(Status::Complete),
                    PastOutcome::Dropped => words.goal_dropped(),
                };
                let span = words.goal_span(&clock(past.created_at, ctx.now), &clock(past.closed_at, ctx.now));
                let mut left = vec![Span::styled(outcome, muted)];
                if past.standing {
                    left.push(Span::styled(format!("  ·  {}", words.goal_standing_goal()), muted));
                }
                rows.push(Row::new(Line::from(left)).right(Line::from(Span::styled(span, look.text(Role::Faint)))));
                said(&mut rows, &past.objective, Role::Text);
                if let Some(statement) = past.statement.as_ref().filter(|statement| !statement.trim().is_empty()) {
                    said(&mut rows, statement, Role::Muted);
                }
                rows.push(Row::blank());
            }
        }
        rows
    }
}

impl View for GoalPage {
    fn start(&mut self, ctx: &Ctx) -> Vec<Ask> {
        vec![self.read(ctx), self.read_past(ctx), self.features(ctx, None)]
    }

    fn subs(&self, ctx: &Ctx, _top: bool) -> Vec<Sub> {
        let (resident, machine) = self.target();
        let account = self.of.working_for(ctx);
        vec![Sub::new("goal", move |world, tell| async move {
            loop {
                match world.watch_goal(resident.clone(), Some(machine.clone()), account.clone()).await {
                    Ok((mut watch, first)) => {
                        if !tell.tell(Came::Stands(Ok(Box::new(first)))) {
                            return;
                        }
                        while let Ok(Some(view)) = watch.next().await {
                            if !tell.tell(Came::Stands(Ok(Box::new(view)))) {
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        if !tell.tell(Came::Stands(Err(error.to_string()))) {
                            return;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        })]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn unsaved(&self) -> bool {
        matches!(&self.over, Some(Over::Write(form)) if form.changed())
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Write(form)) => form.paste(&pasted),
            Some(Over::Clear(confirm)) => confirm.paste(&pasted),
            None => {}
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Stands(Ok(view)) => {
                // An older telling does not take the place of a newer one;
                // a newer one makes what was said of the last change stale.
                let held = self.view.as_ref().map(|held| held.version);
                if held.is_none_or(|held| view.version >= held) {
                    if held.is_some_and(|held| view.version > held) && !self.working {
                        self.said = None;
                    }
                    self.view = Some(view);
                }
                self.failed = None;
            }
            Came::Stands(Err(why)) => self.failed = Some(why),
            Came::Past(Ok(mut past)) => {
                past.reverse();
                self.past = past;
            }
            Came::Past(Err(_)) => {}
            Came::Features(Ok(SettingsReply::View { view })) => {
                if self.working && view.settings.goals {
                    self.said = Some((words.goal_turned_on().to_string(), false));
                }
                self.working = false;
                self.features = Some(view);
            }
            // Written elsewhere meanwhile: read as they are now.
            Came::Features(Ok(SettingsReply::Conflict { .. })) => {
                self.working = false;
                self.said = None;
                return Act::Ask(self.features(ctx, None));
            }
            Came::Features(Err(why)) => {
                if std::mem::take(&mut self.working) {
                    self.said = Some((crate::problem::said(&ctx.words, &why), true));
                }
            }
            Came::Changed(change, result) => {
                self.working = false;
                match result {
                    Ok(view) => {
                        self.view = Some(view);
                        self.over = None;
                        self.scroll.reset();
                        self.said = Some((
                            match change {
                                Change::Write { .. } => words.goal_saved(),
                                Change::Pause => words.goal_paused_said(),
                                Change::Resume => words.goal_resumed_said(),
                                Change::Clear => words.goal_cleared(),
                            }
                            .to_string(),
                            false,
                        ));
                        // A goal cleared or set anew moves the one before
                        // it among those it had.
                        return Act::Ask(self.read_past(ctx));
                    }
                    Err(failed) => {
                        let why = match failed {
                            Failed::Elsewhere => words.goal_changed_elsewhere().to_string(),
                            // The account keeps no goals: said in the
                            // interface's words, and the page shows it.
                            Failed::Why(why) if why.contains(goals::words::DISABLED) => {
                                if let Some(view) = &mut self.features {
                                    view.settings.goals = false;
                                }
                                self.over = None;
                                self.said = Some((words.goal_off().to_string(), true));
                                return Act::Ask(self.features(ctx, None));
                            }
                            Failed::Why(why) => crate::problem::said(&ctx.words, &why),
                        };
                        match &mut self.over {
                            Some(Over::Write(form)) => form.failed(why),
                            Some(Over::Clear(confirm)) => confirm.failed(why),
                            None => self.said = Some((format!("{}{}{why}", words.goal_failed(), words.colon()), true)),
                        }
                    }
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        if self.scroll.key(&key) {
            return Act::Stay;
        }
        let words = &ctx.words;
        let status = self.status();
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Char('o') if self.off() && !self.working => {
                let Some(view) = &self.features else { return Act::Stay };
                let settings = Settings { goals: true, ..view.settings.clone() };
                self.working = true;
                self.said = Some((words.kit_working().to_string(), false));
                return Act::Ask(self.features(ctx, Some(WriteSettings { expected: view.version, settings })));
            }
            KeyCode::Char('e') if self.view.is_some() && !self.off() => self.write(ctx),
            KeyCode::Char('p') if status == Some(Status::Active) => return self.change(ctx, Change::Pause),
            KeyCode::Char('r') if status.is_some_and(|status| status != Status::Active) => {
                return self.change(ctx, Change::Resume);
            }
            KeyCode::Char('x') if status.is_some() => {
                self.over = Some(Over::Clear(Confirm::new(
                    words.goal_clear_title(),
                    words.goal_clear_what(),
                    words.goal_clear(),
                )));
            }
            KeyCode::Char('y') => {
                if let Some(goal) = self.goal() {
                    self.said = Some(match copy::copy(&goal.objective) {
                        copy::Copied::Here => (words.copied_here().to_string(), false),
                        copy::Copied::Terminal => (words.copied_terminal().to_string(), false),
                        copy::Copied::Not(why) => (format!("{}{}{why}", words.not_copied(), words.colon()), true),
                    });
                }
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(words.goal_title().to_string());
        let rows = self.rows(ctx, parts.body.width as usize);
        let status = self.status();
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, look, &crumbs, &Line::default());
        self.scroll.draw(ctx, buffer, parts.body, &rows);
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if self.off() {
            keys.push(("o", words.goal_turn_on()));
        } else if self.view.is_some() {
            let going = self.goal().is_some_and(|goal| goal.status != Status::Complete);
            keys.push(("e", if going { words.goal_rewrite() } else { words.goal_set() }));
        }
        match status {
            Some(Status::Active) => keys.push(("p", words.goal_pause())),
            Some(_) => keys.push(("r", words.goal_resume())),
            None => {}
        }
        if status.is_some() {
            keys.push(("x", words.goal_clear()));
            keys.push(("y", words.key_copy()));
        }
        keys.push(("Esc", words.kit_back()));
        if let Some((said, wrong)) = &self.said {
            let role = if *wrong { Role::Wrong } else { Role::Faint };
            let line = Line::from(Span::styled(said.clone(), look.text(role)));
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &line, &Line::default(), false, look);
        }
        paint::footer(buffer, parts.footer, look, &keys);
        match &mut self.over {
            Some(Over::Write(form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Clear(confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
