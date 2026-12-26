//! The World as it is now, the first thing shown: the conversations that
//! wait for the user, those at work, the commands still running in the
//! background, and what happened lately on every machine that answers.
//! A conversation is opened from here and a new one begun; a command's
//! output is read and the command stopped after being asked.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::residents::Origin;
use fastctx_types::run::{EndedHow, ExitStatus};
use fastctx_types::session::TurnHow;
use fastctx_types::since::{MachineSince, SinceEvent, SinceKind, WorldSince};
use fastctx_types::town::{MachineWho, ResidentNow, RunningJob};
use fastctx_types::{Address, JobId};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Place;
use super::lines::LinesPage;
use super::new_talk::NewTalkPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Page, Sheet, quiet, sheet, talk, wrong};
use crate::paint::{self, Row};
use crate::view::{Ask, Got, Sub, View};
use crate::words::clock;
use crate::{text, who};

/// How far back what happened lately is asked for, in hours: the keys `[`
/// and `]` go from one to the next.
const SPANS: [u64; 5] = [1, 6, 24, 72, 168];

/// The most of what happened that is listed.
const LATELY: usize = 200;

enum Came {
    Since(u64, Result<Box<WorldSince>, String>),
    Program(Result<Box<fastctx_types::renewal::Status>, String>),
    /// Whether an old fastctx's tools are still in Codex on this computer.
    OldTools(bool),
    Stopped(Result<(), String>),
}

/// The thing the keys are on.
enum Under<'a> {
    Talk(&'a ResidentNow),
    Job(&'a RunningJob),
    /// Something that happened, and the conversation it is of where it is
    /// of one.
    Happened(Option<&'a Address>),
}

pub struct NowPage {
    /// The place in `SPANS` of how far back is asked.
    span: usize,
    lately: Option<Box<WorldSince>>,
    lately_failed: Option<String>,
    program: Option<Result<fastctx_types::renewal::Status, String>>,
    old_tools: bool,
    list: List,
    /// Where the view of what happened lately starts, on the sheet beside
    /// the rest, and whether the screen had room for that sheet when last
    /// drawn.
    lately_top: usize,
    two: bool,
    over: Option<(Confirm, JobId, fastctx_types::access::Written)>,
    said: Option<(String, bool)>,
}

impl Default for NowPage {
    fn default() -> Self {
        Self {
            span: 2,
            lately: None,
            lately_failed: None,
            program: None,
            old_tools: false,
            list: List::default(),
            lately_top: 0,
            two: false,
            over: None,
            said: None,
        }
    }
}

/// The conversation something that happened is of, where it is of one.
fn of(event: &SinceEvent) -> Option<&Address> {
    match &event.what {
        SinceKind::TurnEnded { resident, .. }
        | SinceKind::ResidentBorn { resident, .. }
        | SinceKind::ResidentMoved { resident, .. }
        | SinceKind::SubmissionUncertain { resident, .. } => Some(resident),
        SinceKind::ColleagueAsked { colleague, .. } | SinceKind::AnswerDelivery { colleague, .. } => Some(colleague),
        SinceKind::JobEnded { owner, .. } => owner.resident(),
        _ => None,
    }
}

impl NowPage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open conversations, including colleagues, wherever they live.
    fn talks(ctx: &Ctx) -> Vec<&ResidentNow> {
        let Some(world) = &ctx.world else { return Vec::new() };
        world
            .who
            .machines
            .iter()
            .filter_map(|machine| match machine {
                MachineWho::Answered { reply, .. } => Some(&reply.residents),
                _ => None,
            })
            .flatten()
            .filter(|resident| resident.removed.is_none() && !resident.benched)
            .collect()
    }

    /// Those that wait for the user, then those at work: the longest at it
    /// first.
    fn waiting_and_working(ctx: &Ctx) -> (Vec<&ResidentNow>, Vec<&ResidentNow>) {
        if !ctx.conversations {
            return Default::default();
        }
        let waits = |resident: &&ResidentNow| resident.now.as_ref().is_some_and(|now| now.waiting_for_user);
        let since = |resident: &&ResidentNow| resident.now.as_ref().map(|now| now.since);
        let talks = Self::talks(ctx);
        let mut waiting: Vec<&ResidentNow> = talks.iter().copied().filter(waits).collect();
        let mut working: Vec<&ResidentNow> = talks
            .iter()
            .copied()
            .filter(|resident| !waits(resident) && (resident.turn_queued || fastctx_client::town::busy(resident)))
            .filter(|resident| !resident.about.side)
            .collect();
        waiting.sort_by_key(since);
        working.sort_by_key(since);
        (waiting, working)
    }

    /// A short way back into recent work on an otherwise quiet screen.
    /// Use the standing view only; no histories or extra machine calls.
    fn recent(ctx: &Ctx) -> Vec<&ResidentNow> {
        if !ctx.conversations {
            return Vec::new();
        }
        let mut recent = Self::talks(ctx);
        recent.retain(|r| {
            !r.about.side
                && r.moved.is_none()
                && r.sealed.is_none()
                && !fastctx_client::town::busy(r)
                && !r.now.as_ref().is_some_and(|now| now.waiting_for_user)
        });
        let order = |a: &&ResidentNow, b: &&ResidentNow| {
            fastctx_client::town::latest(b)
                .cmp(&fastctx_client::town::latest(a))
                .then_with(|| a.about.id.cmp(&b.about.id))
                .then_with(|| a.about.machine.cmp(&b.about.machine))
        };
        if recent.len() > 5 {
            recent.select_nth_unstable_by(5, order);
            recent.truncate(5);
        }
        recent.sort_by(order);
        recent
    }

    fn jobs(ctx: &Ctx) -> Vec<&RunningJob> {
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
            .collect();
        jobs.sort_by_key(|job| job.started_at);
        jobs
    }

    /// What happened lately that is told of, the latest first.
    fn happened(&self) -> Vec<&SinceEvent> {
        let Some(lately) = &self.lately else { return Vec::new() };
        let mut events: Vec<&SinceEvent> = lately
            .events
            .iter()
            .filter(|event| match &event.what {
                SinceKind::TurnEnded { .. }
                | SinceKind::JobEnded { .. }
                | SinceKind::ColleagueAsked { .. }
                | SinceKind::ResidentMoved { .. }
                | SinceKind::ProjectVersion { .. }
                | SinceKind::SubmissionUncertain { .. }
                | SinceKind::MachineConnected
                | SinceKind::MachineOffline => true,
                // A colleague's birth is its being asked, said once.
                SinceKind::ResidentBorn { origin, .. } => matches!(origin, Origin::User),
                SinceKind::AnswerDelivery { outcome, .. } => {
                    matches!(outcome, fastctx_types::residents::Outcome::Failed { .. })
                }
                _ => false,
            })
            .collect();
        events.sort_by_key(|event| std::cmp::Reverse(event.at));
        events.truncate(LATELY);
        events
    }

    fn ask_since(&self) -> Ask {
        let hours = SPANS[self.span];
        Ask::new(move |world| async move {
            let since = Timestamp::now() - jiff::SignedDuration::from_hours(hours as i64);
            Came::Since(hours, world.since(since, None).await.map(Box::new).map_err(|error| error.to_string()))
        })
    }

    /// The name a conversation goes by among the things that happened.
    fn who(ctx: &Ctx, address: &Address) -> String {
        match who::standing(ctx, address) {
            Some(resident) => who::talk_name(resident),
            None => who::address_name(ctx, address),
        }
    }

    /// One thing that happened, in a line.
    fn said(&self, ctx: &Ctx, event: &SinceEvent) -> (String, Role) {
        let words = &ctx.words;
        let who = |address: &Address| Self::who(ctx, address);
        match &event.what {
            SinceKind::TurnEnded { resident, end, .. } => {
                let said = end.last_message.as_deref().map(text::first_line).filter(|said| !said.is_empty());
                let reason = end.reason.as_deref().map(text::first_line);
                match &end.how {
                    TurnHow::Completed => (words.now_turn_done(&who(resident), said.as_deref()), Role::Text),
                    TurnHow::Failed => (words.now_turn_failed(&who(resident), reason.as_deref()), Role::Wrong),
                    TurnHow::Interrupted => (words.now_turn_stopped(&who(resident)), Role::Muted),
                    TurnHow::Other(how) => (format!("{}{}{how}", who(resident), words.colon()), Role::Muted),
                }
            }
            SinceKind::JobEnded { how, exit, script, .. } => {
                let ended = match (exit.as_ref().map(|exit| &exit.status), how) {
                    (Some(ExitStatus::Code(code)), _) => words.told_how(&format!("exited {code}")),
                    (Some(ExitStatus::Signal(signal)), _) => words.told_how(&format!("ended by signal {signal}")),
                    (None, EndedHow::Finished) => words.told_how("finished"),
                    (None, EndedHow::Stopped) => words.told_how("stopped"),
                    (None, EndedHow::Interrupted { .. }) => words.told_how("interrupted"),
                    (None, EndedHow::Failed { .. }) => words.told_how("could not run"),
                };
                let failed =
                    matches!(exit.as_ref().map(|exit| &exit.status), Some(ExitStatus::Code(code)) if *code != 0);
                let role = if failed { Role::Caution } else { Role::Muted };
                (words.now_job_ended(event.machine.as_str(), &ended, &text::first_line(script)), role)
            }
            SinceKind::ColleagueAsked { asker, label, .. } => (words.now_asked(&who(asker), label), Role::Muted),
            SinceKind::ResidentBorn { resident, .. } => (words.now_begun(&who(resident)), Role::Muted),
            SinceKind::ResidentMoved { resident, to, .. } => {
                let town = to.as_ref().map(|town| town.to_string());
                (words.now_moved(&who(resident), town.as_deref()), Role::Muted)
            }
            SinceKind::ProjectVersion { name, version, .. } => (words.now_project(name, *version), Role::Muted),
            SinceKind::SubmissionUncertain { resident, .. } => (words.now_uncertain(&who(resident)), Role::Caution),
            SinceKind::AnswerDelivery { colleague, to, .. } => {
                (words.now_undelivered(&who(colleague), &who(to)), Role::Caution)
            }
            SinceKind::MachineConnected => (words.now_machine(event.machine.as_str(), true), Role::Muted),
            SinceKind::MachineOffline => (words.now_machine(event.machine.as_str(), false), Role::Muted),
            _ => (String::new(), Role::Faint),
        }
    }

    fn under<'a>(&'a self, ctx: &'a Ctx) -> Option<Under<'a>> {
        let (waiting, working) = Self::waiting_and_working(ctx);
        let jobs = Self::jobs(ctx);
        let mut at = self.list.selected;
        if let Some(resident) = waiting.iter().chain(working.iter()).nth(at) {
            return Some(Under::Talk(resident));
        }
        at -= waiting.len() + working.len();
        if let Some(job) = jobs.get(at) {
            return Some(Under::Job(job));
        }
        at -= jobs.len();
        let recent = Self::recent(ctx);
        if let Some(resident) = recent.get(at) {
            return Some(Under::Talk(resident));
        }
        at -= recent.len();
        self.happened().get(at).map(|event| Under::Happened(of(event)))
    }

    fn open(ctx: &Ctx, address: &Address) -> Act {
        let here = ctx.world.as_ref().map(|world| world.here.clone());
        let page = match who::standing(ctx, address) {
            Some(resident) => {
                let project = resident
                    .town
                    .as_ref()
                    .and_then(|town| ctx.world.as_ref()?.towns.iter().find(|one| one.town == *town))
                    .map(|town| town.record.name.clone());
                talk::TalkPage::new(resident.clone(), project, here)
            }
            None => {
                let agent = address.resident.as_str().split('-').next().unwrap_or_default();
                talk::TalkPage::at(address.clone(), agent.to_string(), None, None, here)
            }
        };
        Act::Push(Page::Talk(Box::new(page)))
    }
}

impl View for NowPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![
            self.ask_since(),
            Ask::new(|world| async move {
                let root = world.dir().path().parent().map(std::path::Path::to_path_buf);
                Came::Program(match root {
                    Some(root) => fastctx_install::renewal::status(&root)
                        .await
                        .map(Box::new)
                        .map_err(|error| format!("{error:#}")),
                    None => Err(String::new()),
                })
            }),
            // Read from this computer's own files: no node is asked.
            Ask::new(|_| async move {
                let status = crate::sessions::status().await;
                Came::OldTools(status.is_ok_and(|status| status.codex == crate::sessions::Standing::Old))
            }),
        ]
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top {
            return Vec::new();
        }
        // What happened lately is asked again as time passes.
        let hours = SPANS[self.span];
        vec![Sub::new(format!("lately:{hours}"), move |world, tell| async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let since = Timestamp::now() - jiff::SignedDuration::from_hours(hours as i64);
                let lately = world.since(since, None).await.map(Box::new).map_err(|error| error.to_string());
                if !tell.tell(Came::Since(hours, lately)) {
                    return;
                }
            }
        })]
    }

    fn animating(&self) -> bool {
        true
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            // An answer for a span no longer shown is dropped.
            Came::Since(hours, _) if hours != SPANS[self.span] => {}
            Came::Since(_, Ok(lately)) => {
                self.lately = Some(lately);
                self.lately_failed = None;
            }
            Came::Since(_, Err(why)) => self.lately_failed = Some(why),
            Came::Program(status) => {
                self.program =
                    Some(status.map(|status| *status)).filter(|status| !matches!(status, Err(why) if why.is_empty()))
            }
            Came::OldTools(old) => self.old_tools = old,
            Came::Stopped(Ok(())) => {
                self.over = None;
                self.said = Some((words.running_stop_asked().to_string(), false));
            }
            Came::Stopped(Err(why)) => match &mut self.over {
                Some((confirm, ..)) => confirm.failed(crate::problem::said(&ctx.words, &why)),
                None => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some((confirm, job, machine)) = &mut self.over {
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
        let (waiting, working) = Self::waiting_and_working(ctx);
        let alive = waiting.len() + working.len() + Self::jobs(ctx).len() + Self::recent(ctx).len();
        let count = alive + self.happened().len();
        if self.list.key(&key, count) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            // What happened lately lies on the sheet beside the rest: the
            // arrows lead across.
            KeyCode::Right if self.two && self.list.selected < alive && count > alive => {
                self.list.selected = alive;
                Act::Stay
            }
            KeyCode::Left if self.two && self.list.selected >= alive && alive > 0 => {
                self.list.selected = alive - 1;
                Act::Stay
            }
            KeyCode::Char('q') | KeyCode::Esc => Act::Quit,
            KeyCode::Char('n') if ctx.conversations => Act::Push(Page::View(Box::new(NewTalkPage::new(None)))),
            KeyCode::Char('c') => Act::Do(crate::app::Job::Conversations { on: !ctx.conversations }),
            // How far back what happened is told: shorter, longer.
            KeyCode::Char('[') | KeyCode::Char(']') => {
                let span = if key.code == KeyCode::Char('[') {
                    self.span.saturating_sub(1)
                } else {
                    (self.span + 1).min(SPANS.len() - 1)
                };
                if span == self.span {
                    return Act::Stay;
                }
                self.span = span;
                self.lately = None;
                Act::Ask(self.ask_since())
            }
            KeyCode::Enter => match self.under(ctx) {
                Some(Under::Talk(resident)) => Self::open(ctx, &fastctx_client::town::address(resident)),
                Some(Under::Job(job)) => {
                    let crumbs = vec![words.world().to_string(), text::fit(&text::first_line(&job.command), 40)];
                    let page = LinesPage::output(
                        crumbs,
                        job.written(),
                        job.output.clone(),
                        job.job.clone(),
                        job.owner.resident(),
                    );
                    Act::Push(Page::View(Box::new(page)))
                }
                Some(Under::Happened(Some(address))) if ctx.conversations => Self::open(ctx, address),
                _ => Act::Stay,
            },
            KeyCode::Char('x') => {
                if let Some(Under::Job(job)) = self.under(ctx) {
                    let confirm =
                        Confirm::new(words.running_stop_title(), words.running_stop_what(), words.running_stop());
                    self.over = Some((confirm, job.job.clone(), job.written()));
                }
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        // With room for it, what happened lately lies on a sheet beside
        // what is alive now.
        let beside = crate::pages::sheet_width(area);
        self.two = beside.is_some();
        let width = if self.two { crate::pages::width_beside(area) } else { paint::column(area).width as usize };
        let mut rows = Vec::new();
        if let Some(program) = &self.program {
            rows.extend(crate::pages::program::brief(ctx, program, width));
            if !rows.is_empty() {
                rows.push(Row::blank());
            }
        }
        if self.old_tools {
            rows.push(Row::new(Span::styled(words.old_tools(), look.text(Role::Caution))));
        }
        let mut item = 0;
        let project = |resident: &ResidentNow| {
            let town = resident.town.as_ref()?;
            ctx.world.as_ref()?.towns.iter().find(|one| one.town == *town).map(|one| one.record.name.clone())
        };
        let (waiting, working) = Self::waiting_and_working(ctx);
        // A conversation's line: its name and project, then its agent and
        // since when it stands as it does, in columns of one width.
        let listed: Vec<&ResidentNow> = waiting.iter().chain(&working).copied().collect();
        let sinces: Vec<String> = listed
            .iter()
            .map(|resident| {
                if resident.turn_queued {
                    words.waiting_for_slot().to_string()
                } else {
                    resident.now.as_ref().map(|now| words.since(now.since, ctx.now)).unwrap_or_default()
                }
            })
            .collect();
        let since_cells = sinces.iter().map(|since| text::width(since)).max().unwrap_or(0);
        let abouts = who::agent_column(ctx, &listed, width.saturating_sub(3 + 2 + since_cells));
        let talk_row = |resident: &ResidentNow, item: usize, waits: bool| {
            let mark = if waits { Span::styled("•", look.text(Role::Caution)) } else { who::mark(ctx, resident) };
            let mut left = vec![mark, Span::raw("  "), crate::pages::title(ctx, who::talk_name(resident))];
            if let Some(project) = project(resident) {
                left.push(Span::styled(format!("  {project}"), look.text(Role::Faint)));
            }
            let right = Line::from(vec![
                Span::styled(abouts[item].clone(), look.text(Role::Muted)),
                Span::styled(text::flush(&sinces[item], since_cells), look.text(Role::Faint)),
            ]);
            Row::new(Line::from(left)).right(right).item(item)
        };
        if !waiting.is_empty() {
            paint::open_section(&mut rows, paint::section(words.now_waiting(), look));
            for resident in &waiting {
                rows.push(talk_row(resident, item, true));
                item += 1;
            }
        }
        if ctx.conversations {
            paint::open_section(&mut rows, paint::section(words.now_working(), look));
            if working.is_empty() {
                rows.push(Row::new(quiet(ctx, words.now_nobody())));
            }
            for resident in &working {
                rows.push(talk_row(resident, item, false));
                // What it last did, under it.
                if let Some(action) = &resident.last_action {
                    let detail = Line::from(vec![
                        Span::styled("   └ ", look.text(Role::Faint)),
                        Span::styled(format!("{} ", action.hand), look.text(Role::Muted)),
                        Span::styled(text::first_line(&action.what), look.text(Role::Faint)),
                    ]);
                    rows.push(Row::new(detail).item(item));
                }
                item += 1;
            }
        }
        let jobs = Self::jobs(ctx);
        if !jobs.is_empty() {
            paint::open_section(&mut rows, paint::section(words.running_jobs(), look));
            for job in &jobs {
                let left = Line::from(vec![
                    Span::styled("◦  ", look.faded(Role::Alive, ctx.breath)),
                    Span::styled(text::first_line(&job.command), look.text(Role::Text)),
                ]);
                let by = job.owner.resident().map(|owner| who::address_name(ctx, owner)).unwrap_or_default();
                let time = words.since(job.started_at, ctx.now);
                rows.push(Row::new(left).right(quiet(ctx, time)).item(item));
                let second = Line::from(vec![
                    Span::styled(format!("   {}  ", job.job), look.text(Role::Link)),
                    Span::styled(format!("{}   {by}", job.machine), look.text(Role::Faint)),
                ]);
                rows.push(Row::new(second).item(item));
                item += 1;
            }
        }
        let recent = Self::recent(ctx);
        if !recent.is_empty() {
            paint::open_section(&mut rows, paint::section(words.pick("最近对话", "Recent"), look));
            for r in recent {
                let when = words.ago(fastctx_client::town::latest(r), ctx.now);
                let first = Line::from(vec![
                    who::mark(ctx, r),
                    Span::raw("  "),
                    Span::styled(who::talk_name(r), look.text(Role::Text)),
                ]);
                rows.push(Row::new(first).right(quiet(ctx, when)).item(item));
                let label = project(r).map_or_else(String::new, |p| format!("   {p}"));
                rows.push(Row::new(quiet(ctx, format!("   {}{label}", who::resident_name(ctx, r)))).item(item));
                item += 1;
            }
        }
        // What happened lately, and which machines could not tell: on the
        // sheet where there is one, else under the rest.
        let span = Line::from(Span::styled(words.now_span(SPANS[self.span]), look.text(Role::Faint)));
        let mut lately = Vec::new();
        let lately_width = match beside {
            Some(beside) => {
                let title = Span::styled(text::spread(words.now_lately(), 5), look.text(Role::Muted));
                lately.extend([Row::new(Line::from(title)).right(span), Row::blank()]);
                beside
            }
            None => {
                paint::open_section(&mut lately, paint::section(words.now_lately(), look).right(span));
                width
            }
        };
        let rows_alive = std::mem::take(&mut rows);
        let mut rows = lately;
        let alive = item;
        let happened = self.happened();
        match (&self.lately, &self.lately_failed) {
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            (Some(_), _) if happened.is_empty() => rows.push(Row::new(quiet(ctx, words.now_nothing()))),
            _ => {}
        }
        // What happened in one conversation after another is said under
        // its name, which is said once; when, before the name.
        let stamp =
            |event: &SinceEvent| Span::styled(format!("{:>11}  ", clock(event.at, ctx.now)), look.text(Role::Faint));
        let mut last: Option<&Address> = None;
        for event in &happened {
            let (said, role) = self.said(ctx, event);
            match of(event) {
                Some(address) => {
                    let name = Self::who(ctx, address);
                    if last != Some(address) {
                        if last.is_some() || item > alive {
                            rows.push(Row::blank());
                        }
                        let head = Line::from(vec![stamp(event), crate::pages::title(ctx, name.clone())]);
                        rows.push(Row::new(paint::fit_line(&head, lately_width)).item(item));
                    }
                    let rest = match said.strip_prefix(&name) {
                        Some(rest) => rest.trim_start_matches([' ', '：', ':']).to_string(),
                        None => said
                            .strip_suffix(&name)
                            .map_or(said.clone(), |rest| rest.trim_end_matches([' ', '：', ':']).to_string()),
                    };
                    let line = Line::from(vec![Span::raw(" ".repeat(13)), Span::styled(rest, look.text(role))]);
                    rows.push(Row::new(paint::fit_line(&line, lately_width)).item(item));
                    last = Some(address);
                }
                None => {
                    if last.is_some() {
                        rows.push(Row::blank());
                    }
                    let line = Line::from(vec![stamp(event), Span::styled(said, look.text(role))]);
                    rows.push(Row::new(paint::fit_line(&line, lately_width)).item(item));
                    last = None;
                }
            }
            item += 1;
        }
        if let Some(lately) = &self.lately {
            let untold: Vec<String> = lately
                .machines
                .iter()
                .filter_map(|machine| match machine {
                    MachineSince::Offline { machine, .. } => Some(format!("{machine}（{}）", words.offline())),
                    MachineSince::NoAnswer { machine, .. } => Some(format!("{machine}（{}）", words.no_answer())),
                    MachineSince::Answered { .. } => None,
                })
                .collect();
            if !untold.is_empty() {
                rows.push(Row::blank());
                rows.push(Row::new(quiet(ctx, words.now_untold(&untold.join("、")))));
            }
        }
        self.list.clamp(item);
        let mut keys: Vec<(&str, &str)> = Vec::new();
        match self.under(ctx) {
            Some(Under::Talk(_)) | Some(Under::Happened(Some(_))) => keys.push(("Enter", words.key_open())),
            Some(Under::Job(_)) => {
                keys.push(("Enter", words.running_key_output()));
                keys.push(("x", words.running_stop()));
            }
            _ => {}
        }
        if ctx.conversations {
            keys.push(("n", words.new_title()));
        }
        if self.two {
            keys.push(("← →", words.now_key_across()));
        }
        keys.push(("[ ]", words.now_key_span()));
        keys.push(("c", words.key_conversations(ctx.conversations)));
        keys.push(("Tab", words.key_places()));
        keys.push(("Ctrl+K", words.key_palette()));
        keys.push(("q", words.key_quit()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = who::link_line(ctx, ctx.world.as_ref().map(|world| &world.nodes));
        if self.two {
            let page = Sheet { place: Some(Place::World), crumbs: Vec::new(), right, rows: rows_alive, keys, note };
            crate::pages::sheet_two(ctx, frame, area, &page, &mut self.list, &rows, &mut self.lately_top);
        } else {
            let mut all = rows_alive;
            // One blank row is between the two where both say something.
            all.extend(rows);
            let page = Sheet { place: Some(Place::World), crumbs: Vec::new(), right, rows: all, keys, note };
            sheet(ctx, frame, area, &page, &mut self.list);
        }
        if let Some((confirm, ..)) = &mut self.over {
            confirm.draw(ctx, frame, area);
        }
    }
}
