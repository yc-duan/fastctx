//! Background jobs owned by one conversation, across all its machines.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::JobId;
use fastctx_types::access::Written;
use fastctx_types::town::{MachineWho, RunningJob};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Of;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::places::lines::LinesPage;
use crate::text;
use crate::view::{Ask, Got, View};

struct Stopped(Result<(), String>);

pub struct RunningPage {
    of: Of,
    list: List,
    stop: Option<(Confirm, JobId, Written)>,
    said: Option<(String, bool)>,
}

impl RunningPage {
    pub fn new(of: Of) -> Self {
        Self { of, list: List::default(), stop: None, said: None }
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
}

impl View for RunningPage {
    fn of_conversations(&self) -> bool {
        true
    }
    fn animating(&self) -> bool {
        true
    }
    fn typing(&self) -> bool {
        self.stop.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(stopped) = got.downcast::<Stopped>() else { return Act::Stay };
        match (stopped.0, &mut self.stop) {
            (Ok(()), _) => {
                self.stop = None;
                self.said = Some((ctx.words.running_stop_asked().into(), false));
            }
            (Err(error), Some((confirm, ..))) => confirm.failed(crate::problem::said(&ctx.words, &error)),
            (Err(error), None) => self.said = Some((crate::problem::said(&ctx.words, &error), true)),
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some((confirm, job, machine)) = &mut self.stop {
            match confirm.key(&key) {
                Answer::Nothing => {}
                Answer::Left => self.stop = None,
                Answer::Go => {
                    confirm.working();
                    let (job, machine) = (job.clone(), machine.clone());
                    return Act::Ask(Ask::new(move |world| async move {
                        Stopped(world.stop_job(job, Some(machine)).await.map_err(|error| error.to_string()))
                    }));
                }
            }
            return Act::Stay;
        }
        let jobs = self.jobs(ctx);
        if self.list.key(&key, jobs.len()) || key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        if matches!(key.code, KeyCode::Esc | KeyCode::Backspace) {
            return Act::Back;
        }
        let Some(job) = jobs.get(self.list.selected) else { return Act::Stay };
        match key.code {
            KeyCode::Enter => {
                let mut crumbs = self.of.crumbs.clone();
                crumbs.push(text::fit(&text::first_line(&job.command), 40));
                let page =
                    LinesPage::output(crumbs, job.written(), job.output.clone(), job.job.clone(), job.owner.resident());
                return Act::Push(Page::View(Box::new(page)));
            }
            KeyCode::Char('x') => {
                self.stop = Some((
                    Confirm::new(words.running_stop_title(), words.running_stop_what(), words.running_stop()),
                    job.job.clone(),
                    job.written(),
                ));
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
        let mut keys = Vec::new();
        if jobs.is_empty() {
            rows.push(Row::new(quiet(ctx, words.running_none())));
        } else {
            keys.push(("Enter", words.running_key_output()));
            keys.push(("x", words.running_stop()));
        }
        self.list.clamp(jobs.len());
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(words.running_title().to_string());
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs, right: Line::default(), rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        if let Some((confirm, ..)) = &mut self.stop {
            confirm.draw(ctx, frame, area);
        }
    }
}
