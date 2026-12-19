//! A conversation's plan: read as the file it is, written where it is read
//! or in the user's own editor, and the questions it asks the user
//! answered from here, as the user's own words to the conversation.
//!
//! What the user saves is the plan's next version; one written elsewhere
//! meanwhile is said, and saving again writes over it.

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::account_records::Metadata;
use fastctx_types::plan::{self, Author};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Of;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::doc::Doc;
use crate::kit::outside;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::kit::viewer::{Read, Viewer};
use crate::view::{Ask, Got, Returned, Sub, View};
use crate::{paint, text, who};

/// What came back for the page.
enum Came {
    Read(Result<Box<plan::Page>, String>),
    Saved(Result<plan::Result, String>),
    /// The plan as it now stands, told as it changes.
    Stands(Option<Metadata>),
    Answered(Result<(), String>),
}

struct Writing {
    doc: Doc,
    /// The version the writing began on: what a save is written over.
    base: Option<u64>,
    saving: bool,
    /// The file its text is in while the user's own editor has it.
    outside: Option<PathBuf>,
}

/// A question the plan asks the user.
struct Asked {
    question: String,
    /// What can be answered, each with whether the plan suggests it.
    options: Vec<(String, bool)>,
}

enum Over {
    /// Leaving what was written unsaved.
    Discard(Confirm),
    /// The questions, where there are several.
    Asks(Menu<usize>),
    /// The answers to one of them.
    Options(usize, Menu<usize>),
}

pub struct PlanPage {
    of: Of,
    page: Option<Box<plan::Page>>,
    failed: Option<String>,
    reading: bool,
    viewer: Option<Viewer>,
    writing: Option<Writing>,
    over: Option<Over>,
    /// Said at the foot: what was done, or what went wrong.
    said: Option<(String, bool)>,
}

impl PlanPage {
    pub fn new(of: Of) -> Self {
        Self { of, page: None, failed: None, reading: false, viewer: None, writing: None, over: None, said: None }
    }

    fn read(&mut self, ctx: &Ctx) -> Ask {
        self.reading = true;
        let (hub, account) = self.of.account(ctx);
        let (owner, machine) = (self.of.address.resident.clone(), self.of.address.machine.clone());
        Ask::new(move |world| async move {
            Came::Read(
                world
                    .plan_read(hub, account, owner, Some(machine))
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string()),
            )
        })
    }

    /// The plan's text as it stands; nothing where there is none.
    fn markdown(&self) -> &str {
        match &self.page {
            Some(page) if !page.deleted() => page.body.as_ref().map(|body| body.markdown.as_str()).unwrap_or_default(),
            _ => "",
        }
    }

    fn version(&self) -> Option<u64> {
        self.page.as_ref().and_then(|page| page.version())
    }

    /// The questions the plan asks: each a fenced block named `ask`, the
    /// question on its first lines, then `* suggested` and `- other`.
    fn asks(&self) -> Vec<Asked> {
        let mut asks = Vec::new();
        let mut block: Option<Vec<&str>> = None;
        for line in self.markdown().lines() {
            let trimmed = line.trim();
            match &mut block {
                None => {
                    let named = trimmed.strip_prefix("```").map(|info| info.trim());
                    if named.is_some_and(|info| info.split_whitespace().next() == Some("ask")) {
                        block = Some(Vec::new());
                    }
                }
                Some(lines) if trimmed.starts_with("```") => {
                    let mut question = Vec::new();
                    let mut options = Vec::new();
                    for line in lines.iter().map(|line| line.trim()).filter(|line| !line.is_empty()) {
                        let option = line
                            .strip_prefix("* ")
                            .map(|said| (said, true))
                            .or_else(|| line.strip_prefix("- ").map(|said| (said, false)));
                        match option {
                            // What follows `|` is a note on the option, not
                            // part of the answer.
                            Some((said, suggested)) => {
                                let said = said.split('|').next().unwrap_or_default().trim();
                                options.push((said.to_string(), suggested));
                            }
                            None if options.is_empty() => question.push(line),
                            None => {}
                        }
                    }
                    if !question.is_empty() && !options.is_empty() {
                        asks.push(Asked { question: question.join(" "), options });
                    }
                    block = None;
                }
                Some(lines) => lines.push(line),
            }
        }
        asks
    }

    fn options(&self, ctx: &Ctx, at: usize) -> Option<Over> {
        let words = &ctx.words;
        let asks = self.asks();
        let ask = asks.get(at)?;
        let items = ask
            .options
            .iter()
            .enumerate()
            .map(|(index, (said, suggested))| {
                Item::new(said.clone(), index).about(if *suggested { words.plan_suggested() } else { "" })
            })
            .collect();
        let suggested = ask.options.iter().position(|(_, suggested)| *suggested);
        Some(Over::Options(at, Menu::new(ask.question.clone(), items).on(move |index| Some(*index) == suggested)))
    }

    fn save(&mut self, ctx: &Ctx) -> Act {
        let Some(writing) = &mut self.writing else { return Act::Stay };
        if writing.saving {
            return Act::Stay;
        }
        let markdown = writing.doc.text().to_string();
        if let Err(why) = plan::validate(&markdown) {
            self.said = Some((why, true));
            return Act::Stay;
        }
        writing.saving = true;
        self.said = Some((ctx.words.plan_saving().to_string(), false));
        let (hub, account) = self.of.account(ctx);
        let (owner, machine) = (self.of.address.resident.clone(), self.of.address.machine.clone());
        let expected = writing.base;
        Act::Ask(Ask::new(move |world| async move {
            Came::Saved(
                world
                    .plan_write(hub, account, owner, expected, markdown, Some(machine))
                    .await
                    .map_err(|error| error.to_string()),
            )
        }))
    }

    fn took(&mut self, page: Box<plan::Page>) {
        let markdown = match &page.body {
            Some(body) if !page.deleted() => body.markdown.clone(),
            _ => String::new(),
        };
        self.viewer = (!markdown.trim().is_empty()).then(|| Viewer::new("plan.md", &markdown));
        self.page = Some(page);
        self.failed = None;
    }

    fn key_written(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        let Some(writing) = &mut self.writing else { return Act::Stay };
        if writing.saving {
            return Act::Stay;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc if writing.doc.changed() => {
                self.over =
                    Some(Over::Discard(Confirm::new(words.kit_discard_title(), "", words.kit_discard()).grave()));
            }
            KeyCode::Esc => {
                self.writing = None;
                self.said = None;
            }
            KeyCode::Char('s') if control => return self.save(ctx),
            KeyCode::Char('e') if control => {
                return match outside::begin(writing.doc.text(), "plan.md") {
                    Ok((file, command)) => {
                        writing.outside = Some(file);
                        Act::HandOver(command)
                    }
                    Err(error) => {
                        self.said = Some((error.to_string(), true));
                        Act::Stay
                    }
                };
            }
            _ => {
                self.said = None;
                writing.doc.key(&key);
            }
        }
        Act::Stay
    }

    fn key_over(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let asks = self.asks();
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Discard(confirm) => match confirm.key(&key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    self.over = None;
                    self.writing = None;
                    self.said = None;
                }
            },
            Over::Asks(menu) => match menu.key(&key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(at) => self.over = self.options(ctx, at),
            },
            Over::Options(at, menu) => match menu.key(&key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(option) => {
                    let answer =
                        asks.get(*at).and_then(|ask| Some((ask.question.clone(), ask.options.get(option)?.0.clone())));
                    self.over = None;
                    let Some((question, option)) = answer else { return Act::Stay };
                    // The answer goes to the conversation as the user's words.
                    let said = ctx.words.plan_reply(&question, &option);
                    self.said = Some((ctx.words.plan_answering().to_string(), false));
                    let (to, machine) = (self.of.address.resident.clone(), self.of.address.machine.clone());
                    return Act::Ask(Ask::new(move |world| async move {
                        let id = Some(fastctx_client::attachments::words_id());
                        Came::Answered(
                            world
                                .talk_long(to, Some(machine.into()), said, id)
                                .await
                                .map(|_| ())
                                .map_err(|error| error.to_string()),
                        )
                    }));
                }
            },
        }
        Act::Stay
    }
}

impl View for PlanPage {
    fn start(&mut self, ctx: &Ctx) -> Vec<Ask> {
        vec![self.read(ctx)]
    }

    fn subs(&self, ctx: &Ctx, _top: bool) -> Vec<Sub> {
        let (hub, account) = self.of.account(ctx);
        let owner = self.of.address.resident.clone();
        vec![Sub::new("plan", move |world, tell| async move {
            loop {
                if let Ok(mut watch) = world.watch_plan(hub.clone(), account.clone(), owner.clone()).await {
                    while let Ok(stands) = watch.next().await {
                        if !tell.tell(Came::Stands(stands)) {
                            return;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        })]
    }

    fn typing(&self) -> bool {
        self.writing.is_some() || self.viewer.as_ref().is_some_and(Viewer::typing)
    }

    fn unsaved(&self) -> bool {
        self.writing.as_ref().is_some_and(|writing| writing.doc.changed())
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        match (&mut self.over, &mut self.writing) {
            (Some(Over::Discard(confirm)), _) => confirm.paste(&text),
            (Some(Over::Asks(menu) | Over::Options(_, menu)), _) => menu.paste(&text),
            (None, Some(writing)) if !writing.saving => writing.doc.paste(&text),
            (None, _) => {
                if let Some(viewer) = &mut self.viewer {
                    viewer.paste(&text);
                }
            }
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let got = match got.downcast::<Returned>() {
            Ok(returned) => {
                // The user's editor gave the terminal back: what it wrote
                // is the text now.
                let Some(writing) = &mut self.writing else { return Act::Stay };
                let Some(file) = writing.outside.take() else { return Act::Stay };
                match (returned.0, outside::end(&file)) {
                    (Ok(_), Ok(written)) => writing.doc.set(&written),
                    (Err(why), _) => self.said = Some((why, true)),
                    (_, Err(error)) => self.said = Some((error.to_string(), true)),
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Read(Ok(page)) => {
                self.reading = false;
                self.took(page);
            }
            Came::Read(Err(why)) => {
                self.reading = false;
                if self.page.is_none() {
                    self.failed = Some(why);
                }
            }
            Came::Saved(Ok(plan::Result::Page { page })) => {
                self.writing = None;
                self.took(Box::new(page));
                self.said = Some((words.plan_saved().to_string(), false));
            }
            Came::Saved(Ok(plan::Result::Conflict { current })) => {
                // Written elsewhere meanwhile: the user's text stands here,
                // and saving again writes it over that version.
                if let Some(writing) = &mut self.writing {
                    writing.saving = false;
                    writing.base = current.map(|current| current.version);
                }
                self.said = Some((words.plan_conflict().to_string(), true));
            }
            Came::Saved(Err(why)) => {
                if let Some(writing) = &mut self.writing {
                    writing.saving = false;
                }
                self.said = Some((crate::problem::said(&ctx.words, &why), true));
            }
            Came::Stands(stands) => {
                let version = stands.as_ref().map(|stands| stands.version);
                if version != self.version() && !self.reading && self.writing.is_none() {
                    return Act::Ask(self.read(ctx));
                }
            }
            Came::Answered(Ok(())) => self.said = Some((words.plan_answered().to_string(), false)),
            Came::Answered(Err(why)) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.key_over(ctx, key);
        }
        if self.writing.is_some() {
            return self.key_written(ctx, key);
        }
        if key.code == KeyCode::Char('C') && !self.typing() {
            return super::background::open(ctx, &self.of, fastctx_types::background::Role::Plan);
        }
        if let Some(viewer) = &mut self.viewer
            && let Read::Took = viewer.key(ctx, &key)
        {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Char('e') if self.page.is_some() => {
                self.writing = Some(Writing {
                    doc: Doc::new(self.markdown()),
                    base: self.version(),
                    saving: false,
                    outside: None,
                });
                self.said = None;
            }
            KeyCode::Char('a') => {
                let asks = self.asks();
                self.over = match asks.len() {
                    0 => None,
                    1 => self.options(ctx, 0),
                    _ => {
                        let items =
                            asks.iter().enumerate().map(|(at, ask)| Item::new(ask.question.clone(), at)).collect();
                        Some(Over::Asks(Menu::new(ctx.words.plan_asks(), items)))
                    }
                };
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
        crumbs.push(words.plan_title().to_string());
        // Who wrote it as it stands, and when.
        let facts = match (&self.page, &self.writing) {
            (Some(page), None) if !page.deleted() => match (&page.metadata, &page.body) {
                (Some(stands), Some(body)) => {
                    let by = match &body.author {
                        Author::User => words.you().to_string(),
                        Author::Elsewhere => words.plan_by_elsewhere().to_string(),
                        Author::Resident { address } => who::address_name(ctx, address),
                    };
                    Line::from(Span::styled(
                        format!("{by}  ·  {}", words.ago(stands.at, ctx.now)),
                        look.text(Role::Muted),
                    ))
                }
                _ => Line::default(),
            },
            _ => Line::default(),
        };
        paint::header(frame.buffer_mut(), parts.header, look, &crumbs, &facts);
        // The page's body, down to the line a note is said on.
        let body = Rect { height: parts.body.height + 1, ..parts.body };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        let asks = self.asks().len();
        if let Some(writing) = &mut self.writing {
            writing.doc.draw(ctx, frame, body);
            keys.push(("Ctrl+S", words.kit_save()));
            keys.push(("Ctrl+E", words.key_own_editor()));
            keys.push(("Esc", words.kit_cancel()));
        } else if let Some(viewer) = &mut self.viewer {
            viewer.draw(ctx, frame, body);
            keys.push(("e", words.key_edit()));
            if asks > 0 {
                keys.push(("a", words.plan_key_answer()));
            }
            keys.extend(viewer.keys(ctx));
            keys.push(("Esc", words.kit_back()));
        } else {
            let said = match (&self.failed, &self.page) {
                (Some(why), _) => Line::from(Span::styled(
                    format!("{}{}{}", words.plan_unreadable(), words.colon(), text::first_line(why)),
                    look.text(Role::Wrong),
                )),
                (None, Some(_)) => Line::from(Span::styled(words.plan_none(), look.text(Role::Faint))),
                (None, None) => Line::from(Span::styled(words.plan_reading(), look.text(Role::Faint))),
            };
            paint::line(frame.buffer_mut(), body.x, body.y, body.width, &said, &Line::default(), false, look);
            if self.page.is_some() {
                keys.push(("e", words.plan_key_write()));
            }
            keys.push(("Esc", words.kit_back()));
        }
        let buffer = frame.buffer_mut();
        if let Some((said, wrong)) = &self.said {
            let role = if *wrong { Role::Wrong } else { Role::Faint };
            let line = Line::from(Span::styled(said.clone(), look.text(role)));
            paint::ground(buffer, parts.note, look);
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &line, &Line::default(), false, look);
        }
        if self.writing.is_none() && super::background::available(ctx, &self.of) {
            keys.insert(0, ("C", words.pick("计划概览", "Summary")));
        }
        paint::footer(buffer, parts.footer, look, &keys);
        match &mut self.over {
            Some(Over::Discard(confirm)) => confirm.draw(ctx, frame, area),
            Some(Over::Asks(menu) | Over::Options(_, menu)) => menu.draw(ctx, frame, area),
            None => {}
        }
    }
}
