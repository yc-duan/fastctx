//! What a conversation started that still runs: its background commands,
//! on whichever machines they run, and the sentinels it left watching. A
//! command's output is read as it is written; a command is stopped and a
//! sentinel withdrawn after being asked.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::JobId;
use fastctx_types::access::Written;
use fastctx_types::sentinel::Kind;
use fastctx_types::sentinel_control::{Phase, Reply, Request, Summary};
use fastctx_types::town::{MachineWho, RunningJob};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Of;
use super::watch::WatchPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::places::lines::LinesPage;
use crate::text;
use crate::view::{Ask, Got, Sub, View};
use crate::words::clock;

enum Came {
    /// The sentinels it left, as their account lists them.
    Listed(Result<Vec<Summary>, String>),
    Stopped(Result<(), String>),
    Withdrawn(Result<(), String>),
}

enum Over {
    Stop(Confirm, JobId, Written),
    Withdraw(Confirm, Box<Summary>),
}

/// The thing the keys are on.
enum Under<'a> {
    Job(&'a RunningJob),
    Watch(&'a Summary),
}

pub struct RunningPage {
    of: Of,
    watches: Vec<Summary>,
    list: List,
    over: Option<Over>,
    /// Said at the foot: what was done, or what went wrong.
    said: Option<(String, bool)>,
}

/// When a sentinel next wakes its conversation at a time set for it.
pub(super) fn next_alarm(summary: &Summary, now: Timestamp) -> Option<Timestamp> {
    let now = now.as_millisecond();
    let next = summary.definition.at.iter().copied().filter(|at| *at > now).min()?;
    Timestamp::from_millisecond(next).ok()
}

/// What a sentinel waits for, in a line: its condition; for a plain alarm,
/// which has none, the line it tells when it wakes its conversation.
pub(crate) fn waits_for(ctx: &Ctx, summary: &Summary) -> String {
    let definition = &summary.definition;
    if !definition.condition.trim().is_empty() {
        definition.condition.clone()
    } else if !definition.at.is_empty() {
        ctx.words.watch_alarm(definition.tell.trim())
    } else {
        summary.plan.clone()
    }
}

/// Whether a sentinel still watches, and so can be withdrawn.
pub(crate) fn watching(phase: &Phase) -> bool {
    matches!(phase, Phase::Starting | Phase::Watching | Phase::Unavailable)
}

/// Asks its account to withdraw the sentinel `summary` tells of.
pub(crate) async fn withdraw(world: fastctx_client::World, summary: &Summary) -> Result<(), String> {
    let definition = &summary.definition;
    let request = Request::Stop { id: definition.id.clone(), home: Some(definition.home.clone()) };
    match world.sentinel(Some(definition.hub.clone()), Some(definition.account.clone()), request).await {
        Ok(Reply::Stopped { .. }) => Ok(()),
        Ok(other) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

impl RunningPage {
    pub fn new(of: Of) -> Self {
        Self { of, watches: Vec::new(), list: List::default(), over: None, said: None }
    }

    /// Its commands that still run, on any machine, the earliest first.
    fn jobs<'a>(&self, ctx: &'a Ctx) -> Vec<&'a RunningJob> {
        let Some(world) = &ctx.world else { return Vec::new() };
        let mut jobs: Vec<&RunningJob> = world
            .who
            .machines
            .iter()
            .filter_map(|machine| match machine {
                MachineWho::Answered { reply, .. } => Some(&reply.jobs),
                _ => None,
            })
            .flatten()
            .filter(|job| job.owner.resident() == Some(&self.of.address))
            .collect();
        jobs.sort_by_key(|job| job.started_at);
        jobs
    }

    fn under<'a>(&'a self, ctx: &'a Ctx) -> Option<Under<'a>> {
        let jobs = self.jobs(ctx);
        match jobs.get(self.list.selected) {
            Some(job) => Some(Under::Job(job)),
            None => self.watches.get(self.list.selected - jobs.len()).map(Under::Watch),
        }
    }

    fn list_watches(&self, ctx: &Ctx) -> Ask {
        let (hub, account) = self.of.account(ctx);
        let owner = self.of.address.clone();
        Ask::new(move |world| async move { Came::Listed(listed(&world, hub, account, owner).await) })
    }
}

/// The sentinels the conversation `owner` left, the goal's own aside: that
/// one is the World's, and is not the conversation's to withdraw.
async fn listed(
    world: &fastctx_client::World,
    hub: Option<fastctx_types::HubName>,
    account: Option<fastctx_types::AccountName>,
    owner: fastctx_types::Address,
) -> Result<Vec<Summary>, String> {
    match world.sentinel(hub, account, Request::List { owner: Some(owner) }).await {
        Ok(Reply::Listed { sentinels, .. }) => {
            Ok(sentinels.into_iter().filter(|summary| summary.definition.kind != Kind::Goal).collect())
        }
        Ok(other) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

impl View for RunningPage {
    fn subs(&self, ctx: &Ctx, _top: bool) -> Vec<Sub> {
        let (hub, account) = self.of.account(ctx);
        let owner = self.of.address.clone();
        vec![Sub::new("sentinels", move |world, tell| async move {
            loop {
                let listed = listed(&world, hub.clone(), account.clone(), owner.clone()).await;
                if !tell.tell(Came::Listed(listed)) {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(20)).await;
            }
        })]
    }

    fn shown(&mut self, ctx: &Ctx) -> Vec<Ask> {
        vec![self.list_watches(ctx)]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn animating(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Listed(Ok(watches)) => self.watches = watches,
            // An account that keeps no sentinels has none to list.
            Came::Listed(Err(_)) => {}
            Came::Stopped(result) | Came::Withdrawn(result) => match (result, &mut self.over) {
                (Ok(()), _) => {
                    let withdrawn = matches!(self.over, Some(Over::Withdraw(..)));
                    self.over = None;
                    self.said = Some((
                        if withdrawn { words.running_withdrawn() } else { words.running_stop_asked() }.into(),
                        false,
                    ));
                    return Act::Ask(self.list_watches(ctx));
                }
                (Err(why), Some(Over::Stop(confirm, ..) | Over::Withdraw(confirm, _))) => {
                    confirm.failed(crate::problem::said(&ctx.words, &why));
                }
                (Err(why), None) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Stop(confirm, job, machine)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        let (job, machine) = (job.clone(), machine.clone());
                        return Act::Ask(Ask::new(move |world| async move {
                            Came::Stopped(world.stop_job(job, Some(machine)).await.map_err(|error| error.to_string()))
                        }));
                    }
                }
                return Act::Stay;
            }
            Some(Over::Withdraw(confirm, summary)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        let summary = summary.clone();
                        return Act::Ask(Ask::new(move |world| async move {
                            Came::Withdrawn(withdraw(world, &summary).await)
                        }));
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        let count = self.jobs(ctx).len() + self.watches.len();
        if self.list.key(&key, count) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Enter => match self.under(ctx) {
                Some(Under::Job(job)) => {
                    let mut crumbs = self.of.crumbs.clone();
                    crumbs.push(text::fit(&text::first_line(&job.command), 40));
                    let page = LinesPage::output(crumbs, job.written(), job.output.clone(), job.job.clone());
                    return Act::Push(Page::View(Box::new(page)));
                }
                Some(Under::Watch(summary)) => {
                    let page = WatchPage::new(ctx, self.of.crumbs.clone(), summary.clone());
                    return Act::Push(Page::View(Box::new(page)));
                }
                None => {}
            },
            KeyCode::Char('x') => {
                self.over = match self.under(ctx) {
                    Some(Under::Job(job)) => Some(Over::Stop(
                        Confirm::new(words.running_stop_title(), words.running_stop_what(), words.running_stop()),
                        job.job.clone(),
                        job.written(),
                    )),
                    Some(Under::Watch(summary)) if watching(&summary.phase) => Some(Over::Withdraw(
                        Confirm::new(
                            words.running_withdraw_title(),
                            words.running_withdraw_what(),
                            words.running_withdraw(),
                        ),
                        Box::new(summary.clone()),
                    )),
                    _ => None,
                };
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let jobs = self.jobs(ctx);
        let mut rows = Vec::new();
        if !jobs.is_empty() {
            paint::open_section(&mut rows, paint::section(words.running_jobs(), look));
        }
        for (item, job) in jobs.iter().enumerate() {
            let left = Line::from(vec![
                Span::styled("◦  ", look.faded(Role::Alive, ctx.breath)),
                Span::styled(text::first_line(&job.command), look.text(Role::Text)),
            ]);
            let right = format!("{}  ·  {}", job.machine, words.since(job.started_at, ctx.now));
            rows.push(Row::new(left).right(Line::from(Span::styled(right, look.text(Role::Faint)))).item(item));
            // Its shell is gone and what it started still runs.
            if job.exited.is_some() {
                let said = words.running_shell_gone(job.remaining.unwrap_or_default());
                rows.push(Row::new(Span::styled(format!("   {said}"), look.text(Role::Muted))).item(item));
            }
        }
        if !self.watches.is_empty() {
            paint::open_section(&mut rows, paint::section(words.running_watches(), look));
        }
        for (at, summary) in self.watches.iter().enumerate() {
            let item = jobs.len() + at;
            let what = waits_for(ctx, summary);
            let mark = match summary.phase {
                Phase::Starting | Phase::Watching => Span::styled("•  ", look.faded(Role::Alive, ctx.breath)),
                Phase::Satisfied => Span::styled("•  ", look.text(Role::Muted)),
                _ => Span::styled("!  ", look.text(Role::Caution)),
            };
            let left = Line::from(vec![mark, Span::styled(text::first_line(&what), look.text(Role::Text))]);
            let mut right = words.watch_phase(&summary.phase).to_string();
            if let Some(next) = next_alarm(summary, ctx.now) {
                right = format!("{right}  ·  {}", words.watch_wakes_at(&clock(next, ctx.now)));
            }
            rows.push(Row::new(left).right(Line::from(Span::styled(right, look.text(Role::Faint)))).item(item));
            // What it last saw, or why it stands as it does.
            let last = summary.latest.as_ref().map(|latest| latest.text.as_str()).or(summary.reason.as_deref());
            if let Some(last) = last.map(text::first_line).filter(|last| !last.is_empty()) {
                rows.push(Row::new(Span::styled(format!("   {last}"), look.text(Role::Muted))).item(item));
            }
        }
        let count = jobs.len() + self.watches.len();
        if count == 0 {
            rows.push(Row::new(quiet(ctx, words.running_none())));
        }
        self.list.clamp(count);
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(words.running_title().to_string());
        let mut keys = Vec::new();
        match self.under(ctx) {
            Some(Under::Job(_)) => {
                keys.push(("Enter", words.running_key_output()));
                keys.push(("x", words.running_stop()));
            }
            Some(Under::Watch(summary)) => {
                keys.push(("Enter", words.running_key_record()));
                if watching(&summary.phase) {
                    keys.push(("x", words.running_withdraw()));
                }
            }
            None => {}
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs, right: Line::default(), rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Stop(confirm, ..) | Over::Withdraw(confirm, _)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
