//! Every sentinel there is for this computer's accounts, watching or ended:
//! what each waits for, where it lives, how it stands, how often it woke in
//! the last days and what that took. One is opened to read what it did, or
//! withdrawn after being asked.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::sentinel::Kind;
use fastctx_types::sentinel_control::{Reply, Request, Summary, Watched};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::places::side::running::{waits_for, watching, withdraw};
use crate::places::side::watch::WatchPage;
use crate::text;
use crate::view::{Ask, Got, Sub, View};
use crate::words::clock;

/// How many days back the wakes are counted: the keys `[` and `]` go from
/// one to the other.
const SPANS: [i64; 2] = [7, 30];

const DAY: i64 = 24 * 60 * 60 * 1000;

enum Came {
    /// The sentinels, and the machines that could not be asked.
    Overview(Result<(Vec<Watched>, Vec<String>), String>),
    Withdrawn(Result<(), String>),
}

async fn overview(world: &fastctx_client::World) -> Came {
    Came::Overview(match world.sentinel(None, None, Request::Overview).await {
        Ok(Reply::Overview { watched, unavailable }) => Ok((watched, unavailable)),
        Ok(other) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    })
}

/// When a sentinel last woke, in milliseconds; none where it never did.
fn last_wake(watched: &Watched) -> Option<i64> {
    watched.wakes.iter().map(|wake| wake.at).max()
}

/// How often it woke since `from`, and the tokens that took: by the days
/// its home counted where it counted them, else by the wakes told.
fn took(watched: &Watched, from: i64) -> (u64, u64) {
    if !watched.days.is_empty() {
        let days = watched.days.iter().filter(|day| day.day + DAY > from);
        return days.fold((0, 0), |(wakes, tokens), day| (wakes + day.wakes, tokens + day.input + day.output));
    }
    let wakes = watched.wakes.iter().filter(|wake| wake.at >= from);
    wakes.fold((0, 0), |(count, tokens), wake| (count + 1, tokens + wake.input + wake.output))
}

pub struct WatchedPage {
    crumbs: Vec<String>,
    /// The place in `SPANS` of how far back wakes are counted.
    span: usize,
    watched: Option<Vec<Watched>>,
    unavailable: Vec<String>,
    failed: Option<String>,
    list: List,
    over: Option<(Confirm, Summary)>,
    said: Option<(String, bool)>,
}

impl WatchedPage {
    /// The page as it shows `watched`, for the preview's scenes.
    #[cfg(feature = "preview")]
    pub(crate) fn showing(crumbs: Vec<String>, name: &str, watched: Vec<Watched>) -> Self {
        let mut page = Self::new(crumbs, name);
        page.watched = Some(watched);
        page
    }

    pub fn new(mut crumbs: Vec<String>, name: &str) -> Self {
        crumbs.push(name.to_string());
        Self {
            crumbs,
            span: 0,
            watched: None,
            unavailable: Vec::new(),
            failed: None,
            list: List::default(),
            over: None,
            said: None,
        }
    }

    /// The sentinels listed, those that watch first, each part the latest
    /// wake first: one that ended is listed while it woke in the days
    /// counted. A goal's own sentinel is not one of them.
    fn listed(&self, now: Timestamp) -> (Vec<&Watched>, usize) {
        let from = now.as_millisecond() - SPANS[self.span] * DAY;
        let all = self.watched.iter().flatten().filter(|one| one.summary.definition.kind != Kind::Goal);
        let (mut live, mut ended): (Vec<&Watched>, Vec<&Watched>) = all.partition(|one| watching(&one.summary.phase));
        ended.retain(|one| last_wake(one).is_some_and(|at| at >= from));
        live.sort_by_key(|one| std::cmp::Reverse(last_wake(one)));
        ended.sort_by_key(|one| std::cmp::Reverse(last_wake(one)));
        let watching = live.len();
        live.extend(ended);
        (live, watching)
    }
}

impl View for WatchedPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![Ask::new(|world| async move { overview(&world).await })]
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![Ask::new(|world| async move { overview(&world).await })]
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top {
            return Vec::new();
        }
        vec![Sub::new("watched", |world, tell| async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                if !tell.tell(overview(&world).await) {
                    return;
                }
            }
        })]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Overview(Ok((watched, unavailable))) => {
                self.watched = Some(watched);
                self.unavailable = unavailable;
                self.failed = None;
            }
            Came::Overview(Err(why)) => self.failed = Some(why),
            Came::Withdrawn(Ok(())) => {
                self.over = None;
                self.said = Some((words.running_withdrawn().to_string(), false));
                return Act::Ask(Ask::new(|world| async move { overview(&world).await }));
            }
            Came::Withdrawn(Err(why)) => match &mut self.over {
                Some((confirm, _)) => confirm.failed(crate::problem::said(&ctx.words, &why)),
                None => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some((confirm, summary)) = &mut self.over {
            match confirm.key(&key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let summary = summary.clone();
                    return Act::Ask(Ask::new(
                        move |world| async move { Came::Withdrawn(withdraw(world, &summary).await) },
                    ));
                }
            }
            return Act::Stay;
        }
        let (shown, _) = self.listed(ctx.now);
        let under = shown.get(self.list.selected).map(|one| one.summary.clone());
        let count = shown.len();
        if self.list.key(&key, count) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Char('[') => self.span = self.span.saturating_sub(1),
            KeyCode::Char(']') => self.span = (self.span + 1).min(SPANS.len() - 1),
            KeyCode::Enter => {
                if let Some(summary) = under {
                    let page = WatchPage::new(ctx, self.crumbs.clone(), summary);
                    return Act::Push(Page::View(Box::new(page)));
                }
            }
            KeyCode::Char('x') => {
                if let Some(summary) = under.filter(|summary| watching(&summary.phase)) {
                    let confirm = Confirm::new(
                        words.running_withdraw_title(),
                        words.running_withdraw_what(),
                        words.running_withdraw(),
                    );
                    self.over = Some((confirm, summary));
                }
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let width = paint::column(area).width as usize;
        let from = ctx.now.as_millisecond() - SPANS[self.span] * DAY;
        let (shown, live) = self.listed(ctx.now);
        let mut rows = Vec::new();
        match (&self.watched, &self.failed) {
            (Some(_), _) => {
                if shown.is_empty() {
                    rows.push(Row::new(quiet(ctx, words.watched_none())));
                }
                for (item, one) in shown.iter().enumerate() {
                    if item == 0 && live > 0 {
                        paint::open_section(&mut rows, paint::section(words.watched_watching(), look));
                    }
                    if item == live {
                        paint::open_section(&mut rows, paint::section(words.watched_ended(), look));
                    }
                    let summary = &one.summary;
                    let mark = if watching(&summary.phase) {
                        Span::styled("•  ", look.text(Role::Alive))
                    } else {
                        Span::styled("◦  ", faint)
                    };
                    let (wakes, tokens) = took(one, from);
                    let last = last_wake(one).and_then(|at| Timestamp::from_millisecond(at).ok());
                    // Where the name would keep too little, the machine gives
                    // way, then what its wakes took.
                    let said = |home: bool, cost: bool| {
                        let mut right = Vec::new();
                        if home {
                            right.push(Span::styled(format!("{}   ", summary.definition.home), faint));
                        }
                        right.push(Span::styled(words.watch_phase(&summary.phase).to_string(), muted));
                        if cost {
                            right.push(Span::styled(
                                format!("   {}", words.watched_took(wakes, &words.tokens(tokens))),
                                faint,
                            ));
                        }
                        if let Some(at) = last {
                            right.push(Span::styled(format!("   {}", clock(at, ctx.now)), faint));
                        }
                        right
                    };
                    let mut right = said(true, true);
                    for (home, cost) in [(false, true), (false, false)] {
                        if width.saturating_sub(text::line_width(&Line::from(right.clone())) + 6) >= 16 {
                            break;
                        }
                        right = said(home, cost);
                    }
                    let room = width.saturating_sub(text::line_width(&Line::from(right.clone())) + 6);
                    let waits = text::fit(&text::first_line(&waits_for(ctx, summary)), room.max(12));
                    let left = Line::from(vec![mark, Span::styled(waits, look.text(Role::Text))]);
                    rows.push(Row::new(left).right(Line::from(right)).item(item));
                }
                if !self.unavailable.is_empty() {
                    rows.push(Row::blank());
                    rows.push(Row::new(Span::styled(words.watched_unavailable(), look.text(Role::Caution))));
                }
            }
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
        }
        // Whether the one the keys are on still watches, and so may be
        // withdrawn.
        let count = shown.len();
        let under = shown.get(self.list.selected.min(count.saturating_sub(1))).map(|one| watching(&one.summary.phase));
        self.list.clamp(count);
        let mut keys = Vec::new();
        if let Some(watches) = under {
            keys.push(("Enter", words.running_key_record()));
            if watches {
                keys.push(("x", words.running_withdraw()));
            }
        }
        keys.push(("[ ]", words.watched_key_span()));
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = Line::from(Span::styled(words.watched_span(SPANS[self.span]), muted));
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        if let Some((confirm, _)) = &mut self.over {
            confirm.draw(ctx, frame, area);
        }
    }
}
