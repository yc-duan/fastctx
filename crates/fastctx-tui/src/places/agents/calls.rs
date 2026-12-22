//! The requests a login made, the newest first, a page at a time: when,
//! for whom, which model, the tokens in and out, what it cost, where it
//! came from and how it ended. They are narrowed by where they came from
//! and how they ended; the conversation a request was made in is opened.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::usage_calls::{CallOutcome, CallSource, UsageCall, UsageCallsPage, UsageCallsQuery};
use fastctx_types::{Address, ResidentId};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Key;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Chose, Item, Menu};
use crate::kit::{
    fields::{Form, Formed},
    save,
};
use crate::pages::{List, Page, Sheet, quiet, sheet, talk, wrong};
use crate::paint::Row;
use crate::view::{Ask, Got, View};
use crate::words::clock;
use crate::{text, who};

/// How many requests a page holds.
const PAGE: u32 = 50;

struct Came(UsageCallsQuery, Result<Box<UsageCallsPage>, String>);
struct Saved(Result<std::path::PathBuf, String>);

/// What the requests are narrowed by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Narrowing {
    All,
    Source(CallSource),
    Outcome(CallOutcome),
}

pub struct CallsPage {
    crumbs: Vec<String>,
    key: Key,
    /// The conversation and turn the requests are of, where the page shows
    /// one turn's.
    of: Option<(ResidentId, String)>,
    narrowing: Narrowing,
    page: u32,
    calls: Option<Box<UsageCallsPage>>,
    failed: Option<String>,
    list: List,
    over: Option<Menu<Narrowing>>,
    saving: Option<Form>,
    saved: Option<String>,
}

impl CallsPage {
    /// The login's requests; with `of`, those of one turn of one
    /// conversation.
    pub fn new(mut crumbs: Vec<String>, key: Key, of: Option<(ResidentId, String)>) -> Self {
        crumbs.push(String::new());
        Self {
            crumbs,
            key,
            of,
            narrowing: Narrowing::All,
            page: 0,
            calls: None,
            failed: None,
            list: List::default(),
            over: None,
            saving: None,
            saved: None,
        }
    }

    fn query(&self) -> UsageCallsQuery {
        let mut query = UsageCallsQuery { page: Some(self.page), size: Some(PAGE), ..Default::default() };
        if let Some((conversation, turn)) = &self.of {
            query.conversation = Some(conversation.clone());
            query.turn = Some(turn.clone());
        }
        match self.narrowing {
            Narrowing::All => {}
            Narrowing::Source(source) => query.source = Some(source),
            Narrowing::Outcome(outcome) => query.outcome = Some(outcome),
        }
        query
    }

    fn read(&self) -> Ask {
        let key = self.key.clone();
        let query = self.query();
        Ask::new(move |world| async move {
            Came(
                query.clone(),
                world
                    .agent_calls(key.written(), key.agent, key.dir, query)
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string()),
            )
        })
    }

    fn rows_of(&self) -> &[UsageCall] {
        self.calls.as_ref().map(|calls| calls.rows.as_slice()).unwrap_or_default()
    }

    /// How many pages there are, where the machine told how many requests.
    fn pages(&self) -> Option<u32> {
        let total = self.calls.as_ref()?.total?;
        Some((total.div_ceil(u64::from(PAGE)).max(1)) as u32)
    }

    fn turn_to(&mut self, page: u32) -> Act {
        self.page = page;
        self.calls = None;
        self.failed = None;
        self.list.selected = 0;
        Act::Ask(self.read())
    }
}

impl View for CallsPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn typing(&self) -> bool {
        self.over.is_some() || self.saving.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(form) = &mut self.saving {
            form.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let got = match got.downcast::<Saved>() {
            Ok(saved) => {
                match saved.0 {
                    Ok(path) => {
                        self.saving = None;
                        self.saved = Some(ctx.words.talk_exported(&path.to_string_lossy()));
                    }
                    Err(error) => {
                        if let Some(form) = &mut self.saving {
                            form.failed(error);
                        }
                    }
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        if came.0 == self.query() {
            match came.1 {
                Ok(calls) => {
                    self.calls = Some(calls);
                    self.failed = None;
                }
                Err(why) => self.failed = Some(why),
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some(form) = &mut self.saving {
            match form.key(ctx, &key) {
                Formed::Nothing => {}
                Formed::Left => self.saving = None,
                Formed::Send => {
                    let path = save::whole_path(&form.text("path"));
                    form.working(ctx);
                    let key = self.key.clone();
                    let query = self.query();
                    return Act::Ask(Ask::new(move |world| async move {
                        Saved(
                            fastctx_client::calls_csv::save(&world, key.written(), key.agent, key.dir, query, &path)
                                .await
                                .map(|_| path)
                                .map_err(|e| e.to_string()),
                        )
                    }));
                }
            }
            return Act::Stay;
        }
        if let Some(menu) = &mut self.over {
            match menu.key(&key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(narrowing) => {
                    self.over = None;
                    self.narrowing = narrowing;
                    self.calls = None;
                    return self.turn_to(0);
                }
            }
            return Act::Stay;
        }
        if self.list.key(&key, self.rows_of().len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            KeyCode::Char(']') | KeyCode::Right => {
                let more = self.calls.as_ref().is_some_and(|calls| calls.next.is_some())
                    || self.pages().is_some_and(|pages| self.page + 1 < pages);
                if more { self.turn_to(self.page + 1) } else { Act::Stay }
            }
            KeyCode::Char('[') | KeyCode::Left if self.page > 0 => self.turn_to(self.page - 1),
            KeyCode::Char('e') if self.calls.is_some() => {
                self.saving = Some(save::form(
                    ctx,
                    "calls",
                    "csv",
                    words.pick("导出调用记录", "Export calls"),
                    words.pick(
                        "导出最近 30 天内符合当前筛选条件的全部记录。",
                        "All matching calls available in the last 30 days.",
                    ),
                ));
                Act::Stay
            }
            KeyCode::Char('f') => {
                let chosen = self.narrowing;
                let items = vec![
                    Item::new(words.calls_all(), Narrowing::All),
                    Item::new(words.calls_source(CallSource::Main), Narrowing::Source(CallSource::Main)),
                    Item::new(words.calls_source(CallSource::Agent), Narrowing::Source(CallSource::Agent)),
                    Item::new(words.calls_source(CallSource::Background), Narrowing::Source(CallSource::Background)),
                    Item::new(words.calls_outcome(CallOutcome::Failed), Narrowing::Outcome(CallOutcome::Failed)),
                    Item::new(
                        words.calls_outcome(CallOutcome::Interrupted),
                        Narrowing::Outcome(CallOutcome::Interrupted),
                    ),
                ];
                self.over = Some(Menu::new(words.calls_narrow(), items).on(move |narrowing| *narrowing == chosen));
                Act::Stay
            }
            // The conversation the request was made in, where it is told
            // and the World still tells of it.
            KeyCode::Enter => {
                let Some(conversation) =
                    self.rows_of().get(self.list.selected).and_then(|call| call.conversation.clone())
                else {
                    return Act::Stay;
                };
                let address = Address { machine: self.key.machine.clone(), resident: conversation };
                match who::standing(ctx, &address) {
                    Some(resident) if ctx.conversations => {
                        let here = ctx.world.as_ref().map(|world| world.here.clone());
                        Act::Push(Page::Talk(Box::new(talk::TalkPage::new(resident.clone(), None, here))))
                    }
                    _ => Act::Stay,
                }
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let mut rows = Vec::new();
        match (&self.calls, &self.failed) {
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            (Some(calls), _) if calls.rows.is_empty() => rows.push(Row::new(quiet(ctx, words.calls_none()))),
            _ => {}
        }
        for (item, call) in self.rows_of().iter().enumerate() {
            let who = call.who.as_ref().map(|who| who.account.to_string()).unwrap_or_default();
            let mut left = vec![
                Span::styled(format!("{:<12}", clock(call.timing.ended_at, ctx.now)), faint),
                Span::styled(
                    format!("{:<19}", text::fit(call.model.as_deref().unwrap_or_default(), 18)),
                    look.text(Role::Text),
                ),
            ];
            if let Some(tokens) = &call.tokens {
                let input = tokens.input + tokens.cache_read + tokens.cache_write;
                left.push(Span::styled(
                    format!("{:>8} → {:<8}", words.tokens(input), words.tokens(tokens.output + tokens.reasoning)),
                    muted,
                ));
            }
            // What it was for, where it was not the conversation's own turn.
            let mut said = Vec::new();
            if let Some(fast) = call.fast {
                said.push(
                    match fast {
                        fastctx_types::usage_calls::FastBilling::Credits => {
                            words.pick("快速 · 额外用量", "Fast · credits")
                        }
                        fastctx_types::usage_calls::FastBilling::Api => "Fast · API",
                        fastctx_types::usage_calls::FastBilling::Unknown => "Fast",
                    }
                    .to_string(),
                );
            }
            match call.purpose.as_deref().map(|purpose| words.calls_purpose(purpose)) {
                // The conversation's own turn needs no saying.
                Some(purpose) if purpose.is_empty() => {}
                Some(purpose) => said.push(purpose),
                None if call.source != CallSource::Main => said.push(words.calls_source(call.source).to_string()),
                None => {}
            }
            if call.outcome != CallOutcome::Completed {
                said.push(words.calls_outcome(call.outcome).to_string());
            }
            if let Some(conversation) = &call.conversation {
                said.push(text::fit(conversation.as_str(), 16));
            }
            if !who.is_empty() {
                said.push(who);
            }
            if let Some(rate) = &call.codex_rate {
                said.push(if rate.rates.is_some() {
                    format!("×{} ×{}", rate.multiplier, f32::from(rate.speed_tenths) / 10.0)
                } else {
                    "—".to_string()
                });
            }
            let cost = call.usd.map(|usd| format!("   ${:.4}", usd.0 as f64 / 1_000_000.0)).unwrap_or_default();
            let role = if matches!(call.outcome, CallOutcome::Failed) { Role::Wrong } else { Role::Faint };
            let right = Line::from(vec![Span::styled(said.join(" · "), look.text(role)), Span::styled(cost, muted)]);
            rows.push(Row::new(Line::from(left)).right(right).item(item));
        }
        self.list.clamp(self.rows_of().len());
        // The page among its pages, how many requests, what they came to.
        let mut facts = Vec::new();
        match self.pages() {
            Some(pages) => facts.push(words.calls_page_of(self.page + 1, pages)),
            None => facts.push(words.calls_page(self.page + 1)),
        }
        if let Some(calls) = &self.calls {
            facts.extend(calls.total.map(|total| words.calls_total(total)));
            facts.extend(calls.sum.as_ref().map(|sum| format!("${:.2}", sum.usd.0 as f64 / 1_000_000.0)));
        }
        let mut crumbs = self.crumbs.clone();
        if let Some(last) = crumbs.last_mut() {
            *last = words.calls_title().to_string();
        }
        let mut keys = vec![("[ ]", words.calls_key_pages()), ("f", words.calls_narrow())];
        if self.rows_of().get(self.list.selected).is_some_and(|call| call.conversation.is_some()) {
            keys.insert(0, ("Enter", words.key_talk()));
        }
        if self.calls.is_some() {
            keys.push(("e", words.pick("导出 CSV", "Export CSV")));
        }
        keys.push(("Esc", words.kit_back()));
        let right = Line::from(Span::styled(facts.join("  ·  "), muted));
        let note = self.saved.as_ref().map(|s| quiet(ctx, s.clone()));
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        if let Some(menu) = &mut self.over {
            menu.draw(ctx, frame, area);
        }
        if let Some(form) = &mut self.saving {
            form.draw_panel(ctx, frame, area, None);
        }
    }
}
