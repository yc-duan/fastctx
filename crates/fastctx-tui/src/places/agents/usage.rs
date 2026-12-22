//! What a login was used for: this week's total and what the week is
//! reckoned of, then who used it, which models, and each of the last days,
//! as bars beside their figures; the resets made of the week by hand. The
//! week's usage is set back to a part of it, and such a reset taken back.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::usage::{UsageReport, Usd};
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Key;
use super::calls::CallsPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::bar::bar;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::scroll::Scroll;
use crate::pages::Page;
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};
use crate::words::clock;

/// How many of the last days are shown.
const DAYS: usize = 14;

enum Came {
    Report(Result<Box<UsageReport>, String>),
    /// The week was set back, or a reset taken back.
    Reset(Result<(), String>),
}

pub struct UsagePage {
    crumbs: Vec<String>,
    key: Key,
    home: Option<std::path::PathBuf>,
    report: Option<Box<UsageReport>>,
    failed: Option<String>,
    over: Option<Form>,
    said: Option<(String, bool)>,
    scroll: Scroll,
}

/// An amount in millionths of a dollar, as dollars and cents.
fn dollars(usd: Usd) -> String {
    format!("${:.2}", usd.0 as f64 / 1_000_000.0)
}

impl UsagePage {
    pub fn new(mut crumbs: Vec<String>, key: Key, name: &str, home: Option<std::path::PathBuf>) -> Self {
        crumbs.push(name.to_string());
        Self { crumbs, key, home, report: None, failed: None, over: None, said: None, scroll: Scroll::default() }
    }

    fn may_reset(&self) -> bool {
        self.report.as_ref().and_then(|r| r.reckoning.as_ref()).is_some_and(|r| r.resets.is_some())
    }

    fn read(&self) -> Ask {
        let key = self.key.clone();
        Ask::new(move |world| async move {
            Came::Report(
                world
                    .agent_usage(key.written(), key.agent, key.dir, true)
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string()),
            )
        })
    }

    /// Sets the week's usage back to `to_tenths` of it under a new id, or
    /// with none takes the reset `id` back.
    fn reset(&self, id: String, to_tenths: Option<u32>) -> Act {
        let key = self.key.clone();
        // The week and the vendor account the user saw: a week that turned
        // meanwhile, or another account's, is not written to.
        let report = self.report.as_ref();
        let week_end = report.and_then(|report| report.week.end);
        let holder = report.and_then(|report| report.reckoning.as_ref()).and_then(|reckoning| reckoning.holder.clone());
        Act::Ask(Ask::new(move |world| async move {
            Came::Reset(
                world
                    .reset_agent_usage(key.written(), key.agent, key.dir, id, to_tenths, week_end, holder)
                    .await
                    .map(|_| ())
                    .map_err(|error| error.to_string()),
            )
        }))
    }

    /// The last reset made by hand that still stands.
    fn standing_reset(&self) -> Option<String> {
        let resets = self.report.as_ref()?.reckoning.as_ref()?.resets.as_ref()?;
        resets.iter().rev().find(|reset| reset.undone.is_none()).map(|reset| reset.id.clone())
    }

    fn rows(&self, ctx: &Ctx, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let cells = (width / 3).clamp(10, 36);
        let mut rows = Vec::new();
        let Some(report) = &self.report else {
            rows.push(Row::new(match &self.failed {
                Some(why) => Span::styled(text::first_line(why), look.text(Role::Wrong)),
                None => Span::styled(words.lines_reading(), faint),
            }));
            return rows;
        };
        // A figure with its bar: a share of the largest beside it.
        let figure = |name: String, usd: Option<Usd>, tokens: u64, most: u64| {
            let part = if most > 0 { usd.map_or(tokens, |usd| usd.0) as f64 / most as f64 } else { 0.0 };
            let mut line = vec![Span::styled(format!("{:<24}", text::fit(&name, 23)), look.text(Role::Text))];
            line.extend(bar(ctx, part.min(0.999), cells));
            let said = match usd {
                Some(usd) => format!("  {}   {} token", dollars(usd), words.tokens(tokens)),
                None => format!("  {} token", words.tokens(tokens)),
            };
            line.push(Span::styled(said, muted));
            Row::new(Line::from(line))
        };
        // The week: when it runs, what went into it, what it is reckoned of.
        let week = &report.week;
        let span = match (week.start, week.end) {
            (Some(start), Some(end)) => words.goal_span(&clock(start, ctx.now), &clock(end, ctx.now)),
            _ => String::new(),
        };
        paint::open_section(
            &mut rows,
            paint::section(words.usage_week(), look).right(Line::from(Span::styled(span, faint))),
        );
        let total: u64 = week.went.models.iter().filter_map(|model| model.sum.usd).map(|usd| usd.0).sum();
        let tokens = week.went.tokens.total();
        rows.push(Row::new(Line::from(vec![
            Span::styled(
                if week.went.models.iter().any(|m| m.sum.usd.is_some()) { dollars(Usd(total)) } else { String::new() },
                look.text(Role::Text),
            ),
            Span::styled(format!("   {} token", words.tokens(tokens)), muted),
        ])));
        if let Some(reckoning) = &report.reckoning {
            if self.key.agent.as_str() == "codex" {
                if let Some(world) = ctx.world.as_ref()
                    && let Some((account, grant)) =
                        crate::reach::lent(world, &self.key.machine, &self.key.agent, self.home.as_deref())
                    && let Some(share) = grant.share
                {
                    let spent = report
                        .people
                        .iter()
                        .find(|p| p.account.as_ref() == Some(&account))
                        .and_then(|p| p.counted.as_ref().map(|v| v.week).or(p.week.usd))
                        .unwrap_or_default();
                    let max = Usd(reckoning.week.0 * u64::from(share) / 100);
                    rows.push(Row::new(Span::styled(
                        words.assist_codex_mine(share, &dollars(spent), &dollars(max)),
                        muted,
                    )));
                }
                rows.extend(text::wrap_plain(words.assist_codex_rates(), faint, width).into_iter().map(Row::new));
            }
            rows.push(Row::new(Span::styled(
                words.usage_reckoned(&dollars(reckoning.week), &dollars(reckoning.base), reckoning.swing),
                faint,
            )));
        }
        // Who used it.
        if !report.people.is_empty() {
            paint::open_section(&mut rows, paint::section(words.usage_people(), look));
            let most = report
                .people
                .iter()
                .map(|person| {
                    person.counted.as_ref().map(|c| c.week).or(person.week.usd).map_or(person.week.tokens, |usd| usd.0)
                })
                .max();
            for person in &report.people {
                let name = match &person.account {
                    Some(account) => account.account.to_string(),
                    None => words.usage_machine_itself().to_string(),
                };
                rows.push(figure(
                    name,
                    person.counted.as_ref().map(|c| c.week).or(person.week.usd),
                    person.week.tokens,
                    most.unwrap_or(0),
                ));
            }
        }
        // Which models.
        if !week.went.models.is_empty() {
            paint::open_section(&mut rows, paint::section(words.usage_models(), look));
            let most = week.went.models.iter().map(|model| model.sum.usd.map_or(model.sum.tokens, |usd| usd.0)).max();
            for model in &week.went.models {
                let name =
                    if model.model.is_empty() { words.usage_model_unknown().to_string() } else { model.model.clone() };
                rows.push(figure(name, model.sum.usd, model.sum.tokens, most.unwrap_or(0)));
            }
        }
        // Each of the last days, by this computer's clock.
        let zone = TimeZone::system();
        let mut days: BTreeMap<jiff::civil::Date, (u64, u64)> = BTreeMap::new();
        for hour in &report.hours {
            let day = hour.at.to_zoned(zone.clone()).date();
            let entry = days.entry(day).or_default();
            entry.0 += hour.sum.usd.map_or(0, |usd| usd.0);
            entry.1 += hour.sum.tokens;
        }
        if !days.is_empty() {
            paint::open_section(&mut rows, paint::section(words.usage_days(), look));
            let shown: Vec<_> = days.iter().rev().take(DAYS).collect();
            let most = shown.iter().map(|(_, (usd, tokens))| if *usd > 0 { *usd } else { *tokens }).max().unwrap_or(0);
            // The days at a glance, the oldest first, a cell each: a day
            // without use is a quiet floor.
            let today = ctx.now.to_zoned(zone.clone()).date();
            let used: Vec<(i64, u64)> = (0..DAYS as i64)
                .rev()
                .filter_map(|back| {
                    let day = today.checked_sub(jiff::Span::new().days(back)).ok()?;
                    Some((back, days.get(&day).map_or(0, |(usd, tokens)| if *usd > 0 { *usd } else { *tokens })))
                })
                .collect();
            let peak = used.iter().map(|(_, used)| *used).max().unwrap_or(0);
            let mut glance = Vec::new();
            for (back, used) in used {
                let (mark, role) = match used {
                    0 => ("▁", Role::Rule),
                    used => {
                        // No half block among them: plain letters tell
                        // that by a blank (`crate::plain`).
                        const LEVELS: [&str; 6] = ["▁", "▂", "▃", "▅", "▇", "█"];
                        let level = ((used as f64 / peak.max(1) as f64) * 5.0).round() as usize;
                        (LEVELS[level.min(5)], if back == 0 { Role::Text } else { Role::Muted })
                    }
                };
                glance.push(Span::styled(mark, look.text(role)));
            }
            rows.push(Row::new(Line::from(glance)));
            rows.push(Row::blank());
            for (day, (usd, tokens)) in shown {
                let usd = (*usd > 0).then_some(Usd(*usd));
                rows.push(figure(day.strftime("%m-%d").to_string(), usd, *tokens, most));
            }
        }
        // The resets made by hand.
        let hand = report.reckoning.as_ref().and_then(|reckoning| reckoning.resets.as_ref());
        if let Some(resets) = hand.filter(|resets| !resets.is_empty()) {
            paint::open_section(&mut rows, paint::section(words.usage_resets_title(), look));
            for reset in resets.iter().rev() {
                let mut said = words.usage_reset_said(
                    &clock(reset.at, ctx.now),
                    (reset.from_tenths + 5) / 10,
                    (reset.to_tenths + 5) / 10,
                    reset.by.as_deref(),
                );
                if reset.undone.is_some() {
                    said = format!("{said}  ·  {}", words.usage_reset_undone());
                }
                rows.push(Row::new(Span::styled(said, if reset.undone.is_some() { faint } else { muted })));
            }
        }
        rows
    }
}

impl View for UsagePage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(form) = &mut self.over {
            form.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Report(Ok(report)) => {
                self.report = Some(report);
                self.failed = None;
            }
            Came::Report(Err(why)) => self.failed = Some(why),
            Came::Reset(Ok(())) => {
                self.over = None;
                self.said = Some((words.usage_reset_done().to_string(), false));
                return Act::Ask(self.read());
            }
            Came::Reset(Err(why)) => match &mut self.over {
                Some(form) => form.failed(crate::problem::said(&ctx.words, &why)),
                None => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some(form) = &mut self.over {
            match form.key(ctx, &key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let Ok(percent) = form.text("to").trim_end_matches('%').parse::<u32>() else {
                        form.wrong("to", words.login_number_wrong());
                        return Act::Stay;
                    };
                    if percent > 100 {
                        form.wrong("to", words.usage_reset_hint());
                        return Act::Stay;
                    }
                    let Ok(id) = fastctx_client::composer::watch_id() else { return Act::Stay };
                    form.working(ctx);
                    return self.reset(id, Some(percent * 10));
                }
            }
            return Act::Stay;
        }
        if self.scroll.key(&key) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            KeyCode::Char('c') => {
                let page = CallsPage::new(self.crumbs.clone(), self.key.clone(), None);
                Act::Push(Page::View(Box::new(page)))
            }
            KeyCode::Char('r') if self.may_reset() => {
                let fields =
                    vec![Field::text("to", words.usage_reset_to(), "0").hint(words.usage_reset_hint()).needed()];
                self.over = Some(Form::new(words.usage_reset(), words.usage_reset(), fields));
                Act::Stay
            }
            KeyCode::Char('u') => match self.standing_reset() {
                Some(id) => self.reset(id, None),
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let parts = paint::frame(area);
        let rows = self.rows(ctx, parts.body.width as usize);
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, look, &self.crumbs, &Line::default());
        self.scroll.draw(ctx, buffer, parts.body, &rows);
        let mut keys: Vec<(&str, &str)> = vec![("c", words.usage_key_calls())];
        if self.may_reset() {
            keys.push(("r", words.usage_reset()));
        }
        if self.standing_reset().is_some() {
            keys.push(("u", words.usage_reset_undo()));
        }
        keys.push(("Esc", words.kit_back()));
        if let Some((said, wrong)) = &self.said {
            let role = if *wrong { Role::Wrong } else { Role::Faint };
            let line = Line::from(Span::styled(said.clone(), look.text(role)));
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &line, &Line::default(), false, look);
        }
        paint::footer(buffer, parts.footer, look, &keys);
        if let Some(form) = &mut self.over {
            form.draw_panel(ctx, frame, area, None);
        }
    }
}
