//! What the conversation's host asks the user before it goes on, answered
//! from its page: the request is said over the place to type, and Tab
//! opens it as a panel with what it asks and the decisions it offers; a
//! form is filled in a panel of its own. One that comes while nothing is
//! being typed opens by itself. What the user decided is said in the
//! conversation; one answered elsewhere closes.

use crossterm::event::KeyEvent;
use fastctx_types::session::control::Control;
use ratatui::text::{Line, Span};
use serde_json::Value;

use super::TalkPage;
use super::menu::Over;
use crate::app::{Act, Ctx};
use crate::asks::form::Given;
use crate::asks::{self, Ask, FieldKind, Host};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{Page, quiet, wrong};
use crate::text;
use crate::view;

/// A request waiting for the user.
pub(super) struct Asked {
    /// Its reply address, handed back as it came.
    id: Value,
    turn: Option<String>,
    request: String,
    params: Value,
}

/// What is chosen in a request's panel.
#[derive(Clone)]
pub(super) enum Chosen {
    /// The decision at this place among those it offers.
    Decide(usize),
    ReadPlan,
    Fill,
    /// The link, opened by this computer's browser.
    Open,
    /// The link was opened by the user elsewhere.
    Opened,
    CopyLink,
    Refuse,
    Dismiss,
    Close,
}

/// What came of an answer sent.
pub(super) struct Answered {
    key: String,
    said: String,
    result: Result<(), String>,
}

/// A reply address as text: what a request is known by here.
fn key_of(id: &Value) -> String {
    id.to_string()
}

impl TalkPage {
    fn ask_at(&self, ctx: &Ctx, key: &str) -> Option<(&Asked, Ask)> {
        let asked = self.asks.iter().find(|asked| key_of(&asked.id) == key)?;
        Some((asked, asks::read(&asked.request, &asked.params, &ctx.words)))
    }

    /// What a request asks, in a line.
    fn ask_title(&self, ctx: &Ctx, asked: &Asked, ask: &Ask) -> String {
        let words = &ctx.words;
        let machine = self.address.machine.as_str();
        match ask {
            Ask::Command { network: Some((host, protocol)), .. } => words.ask_network(host, protocol),
            Ask::Command { stdin: true, .. } => words.ask_stdin(machine),
            Ask::Command { .. } => words.ask_command(machine),
            Ask::Files { paths, .. } => words.ask_files(self.ask_paths(asked, ask, paths).len()),
            Ask::Tool { tool, .. } => words.ask_tool(tool),
            Ask::Plan { .. } => words.ask_plan().to_string(),
            Ask::Form { server, .. } => words.ask_form(server),
            Ask::Link { server, .. } => words.ask_link(server),
            Ask::Cannot { what, .. } => what.clone(),
            Ask::Hidden => String::new(),
        }
    }

    /// The files a request to change files names: those it lists, else
    /// those of the change it points to in the conversation.
    fn ask_paths(&self, asked: &Asked, ask: &Ask, listed: &[String]) -> Vec<String> {
        match ask {
            Ask::Files { item: Some(item), .. } if listed.is_empty() => {
                self.transcript.edited(asked.turn.as_deref().unwrap_or_default(), item)
            }
            _ => listed.to_vec(),
        }
    }

    /// What a request says under its title: the command, the files, the
    /// reason, the start of a plan.
    fn ask_said(&self, ctx: &Ctx, asked: &Asked, ask: &Ask) -> Vec<Line<'static>> {
        let look = &ctx.look;
        let words = &ctx.words;
        let plain = |said: &str| Line::from(Span::styled(said.to_string(), look.text(Role::Text)));
        let quiet = |said: &str| Line::from(Span::styled(said.to_string(), look.text(Role::Muted)));
        let mut lines = Vec::new();
        match ask {
            Ask::Command { command, cwd, reason, .. } => {
                lines.extend(command.iter().flat_map(|command| command.lines()).map(plain));
                lines.extend(cwd.iter().map(|cwd| quiet(cwd)));
                lines.extend(reason.iter().flat_map(|reason| reason.lines()).map(quiet));
            }
            Ask::Files { reason, grant_root, paths, .. } => {
                lines.extend(self.ask_paths(asked, ask, paths).iter().map(|path| plain(path)));
                lines.extend(reason.iter().flat_map(|reason| reason.lines()).map(quiet));
                lines.extend(grant_root.iter().map(|root| quiet(&words.ask_grant_root(root))));
            }
            Ask::Tool { input, .. } => {
                if input != "{}" {
                    lines.extend(input.lines().map(quiet));
                }
            }
            Ask::Plan { plan, path, .. } => {
                lines.extend(path.iter().map(|path| quiet(path)));
                lines.extend(plan.lines().map(plain));
            }
            Ask::Form { message, fields, .. } => {
                lines.extend(message.lines().map(plain));
                if fields.is_none() {
                    lines.push(quiet(words.ask_form_unreadable()));
                }
            }
            Ask::Link { message, url, .. } => {
                lines.extend(message.lines().map(plain));
                lines.push(quiet(url));
            }
            Ask::Cannot { detail, .. } => lines.extend(detail.iter().flat_map(|detail| detail.lines()).map(quiet)),
            Ask::Hidden => {}
        }
        lines
    }

    /// Tells the conversation which step waits for an answer: the one a
    /// request names, else the last still going while any is asked.
    pub(super) fn tell_waiting(&mut self) {
        let named = self.asks.iter().find_map(|asked| asked.params.get("itemId").and_then(Value::as_str));
        let waiting = match (named, self.asks.is_empty()) {
            (_, true) => crate::transcript::Waiting::No,
            (Some(item), false) => crate::transcript::Waiting::Item(item.to_string()),
            (None, false) => crate::transcript::Waiting::Last,
        };
        self.transcript.set_waiting(waiting);
    }

    /// The host asks something, or what it asked changed.
    pub(super) fn asked(&mut self, ctx: &Ctx, id: &Value, turn: Option<&str>, request: &str, params: &Value) {
        if matches!(asks::read(request, params, &ctx.words), Ask::Hidden) {
            return;
        }
        let key = key_of(id);
        let asked = Asked {
            id: id.clone(),
            turn: turn.map(str::to_string),
            request: request.to_string(),
            params: params.clone(),
        };
        match self.asks.iter_mut().find(|held| key_of(&held.id) == key) {
            Some(held) => *held = asked,
            None => self.asks.push(asked),
        }
        self.tell_waiting();
        // It opens by itself where nothing is being typed or read.
        if self.over.is_none() && self.editor.is_empty() && self.cursor.is_none() && self.picked.is_none() {
            self.open_ask(ctx, &key);
        }
    }

    /// A request was answered, here or elsewhere, or is no longer asked.
    pub(super) fn resolved(&mut self, ctx: &Ctx, id: &Value) {
        let key = key_of(id);
        let before = self.asks.len();
        self.asks.retain(|asked| key_of(&asked.id) != key);
        self.tell_waiting();
        let open = match &self.over {
            Some(Over::Ask(shown, _) | Over::AskForm(shown, ..) | Over::AskNote(shown, ..)) => *shown == key,
            _ => false,
        };
        if open {
            self.over = None;
            if self.asks.len() < before {
                self.note = Some(quiet(ctx, ctx.words.ask_gone()));
            }
        }
    }

    /// The request said over the place to type, where one waits.
    pub(super) fn ask_line(&self, ctx: &Ctx) -> Option<Line<'static>> {
        let look = &ctx.look;
        let words = &ctx.words;
        let asked = self.asks.first()?;
        let ask = asks::read(&asked.request, &asked.params, words);
        let mut spans = vec![
            Span::styled("• ", look.text(Role::Accent)),
            Span::styled(format!("{}{}", words.ask_waiting(), words.colon()), look.text(Role::Muted)),
            Span::styled(self.ask_title(ctx, asked, &ask), look.text(Role::Text)),
            Span::styled(format!("   Tab {}", words.ask_key_answer()), look.text(Role::Faint)),
        ];
        if self.asks.len() > 1 {
            spans.push(Span::styled(format!("   {}", words.ask_more(self.asks.len() - 1)), look.text(Role::Faint)));
        }
        Some(Line::from(spans))
    }

    /// Opens the first request that waits.
    pub(super) fn open_first_ask(&mut self, ctx: &Ctx) {
        if let Some(key) = self.asks.first().map(|asked| key_of(&asked.id)) {
            self.open_ask(ctx, &key);
        }
    }

    fn open_ask(&mut self, ctx: &Ctx, key: &str) {
        let words = &ctx.words;
        let Some((asked, ask)) = self.ask_at(ctx, key) else { return };
        let mut items: Vec<Item<Chosen>> = ask
            .decisions()
            .iter()
            .enumerate()
            .map(|(index, decision)| {
                let item = Item::new(decision.label.clone(), Chosen::Decide(index));
                match char::from_digit(index as u32 + 1, 10) {
                    Some(digit) if index < 9 => item.key(digit),
                    _ => item,
                }
            })
            .collect();
        match &ask {
            Ask::Plan { .. } => items.push(Item::new(words.ask_plan_read(), Chosen::ReadPlan).key('v')),
            Ask::Form { fields, .. } => {
                if fields.is_some() {
                    items.push(Item::new(words.ask_fill(), Chosen::Fill).key('1'));
                }
                items.push(Item::new(words.ask_refuse(), Chosen::Refuse).key('r'));
                items.push(Item::new(words.ask_dismiss(), Chosen::Dismiss).key('i'));
            }
            Ask::Link { .. } => {
                // A browser opened here is of no use to a user who reaches
                // this computer from another.
                if !crate::kit::outside::remote() {
                    items.push(Item::new(words.ask_open_link(), Chosen::Open).key('1'));
                }
                items.push(Item::new(words.ask_opened_elsewhere(), Chosen::Opened).key('2'));
                items.push(Item::new(words.ask_copy_link(), Chosen::CopyLink).key('c'));
                items.push(Item::new(words.ask_refuse(), Chosen::Refuse).key('r'));
                items.push(Item::new(words.ask_dismiss(), Chosen::Dismiss).key('i'));
            }
            Ask::Cannot { .. } => items.push(Item::new(words.kit_close(), Chosen::Close)),
            _ => {}
        }
        let menu = Menu::new(self.ask_title(ctx, asked, &ask), items).saying(self.ask_said(ctx, asked, &ask));
        self.over = Some(Over::Ask(key.to_string(), menu));
    }

    /// Sends `answer` for the request `key`; `said` is what is said of it
    /// once the host took it.
    fn answer(&mut self, ctx: &Ctx, key: &str, answer: Value, said: String) -> Act {
        let Some((asked, _)) = self.ask_at(ctx, key) else { return Act::Stay };
        let id = asked.id.clone();
        let (resident, machine) = self.target();
        let key = key.to_string();
        self.note = Some(quiet(ctx, ctx.words.ask_sending()));
        // A request a script made up is answered to the script.
        #[cfg(feature = "preview")]
        if crate::script::answers(&id, &answer) {
            return Act::Ask(view::Ask::new(move |_| async move { Answered { key, said, result: Ok(()) } }));
        }
        Act::Ask(view::Ask::new(move |world| async move {
            let result = world
                .control(resident, Some(machine), Control::Answer { request: id, answer })
                .await
                .map(|_| ())
                .map_err(|error| error.to_string());
            Answered { key, said, result }
        }))
    }

    pub(super) fn answered(&mut self, ctx: &Ctx, answered: Answered) -> Act {
        let words = &ctx.words;
        match answered.result {
            Ok(()) => {
                let title = self.ask_at(ctx, &answered.key).map(|(asked, ask)| self.ask_title(ctx, asked, &ask));
                self.asks.retain(|asked| key_of(&asked.id) != answered.key);
                self.tell_waiting();
                self.note = None;
                // What was decided stays in the conversation, a quiet line.
                let said = match title {
                    Some(title) => format!("{}  ·  {title}", answered.said),
                    None => answered.said,
                };
                self.transcript.note(said, Role::Faint);
            }
            Err(why) => self.note = Some(wrong(ctx, words.ask_failed(&text::first_line(&why)))),
        }
        Act::Stay
    }

    /// A form's fields as the panel that asks for them.
    fn ask_form(&self, ctx: &Ctx, title: String, fields: &[asks::Field]) -> Form {
        let words = &ctx.words;
        let asked = fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let id = format!("f{index}");
                let made = match &field.kind {
                    FieldKind::Text { value, .. } | FieldKind::Number { value, .. } => {
                        Field::text(id, field.title.clone(), value)
                    }
                    FieldKind::Boolean { value } => Field::toggle(id, field.title.clone(), *value),
                    FieldKind::One { options, value } => {
                        let mut choices: Vec<(String, String)> =
                            options.iter().map(|option| (option.label.clone(), option.value.clone())).collect();
                        // One not needed can be left unchosen.
                        if !field.required {
                            choices.insert(0, ("—".to_string(), String::new()));
                        }
                        Field::choice(id, field.title.clone(), choices, value.as_deref().unwrap_or_default())
                    }
                    FieldKind::Many { options, value } => {
                        let ticks = options
                            .iter()
                            .map(|option| (option.label.clone(), option.value.clone(), value.contains(&option.value)))
                            .collect();
                        Field::ticks(id, field.title.clone(), ticks)
                    }
                };
                let made = if field.description.is_empty() { made } else { made.hint(field.description.clone()) };
                if field.required { made.needed() } else { made }
            })
            .collect();
        Form::new(title, words.ask_fill(), asked)
    }

    /// A key while a request's panel is open.
    pub(super) fn ask_key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Ask(shown, menu)) => {
                let shown = shown.clone();
                let chosen = match menu.key(key) {
                    Chose::Nothing => return Act::Stay,
                    Chose::Left => {
                        self.over = None;
                        return Act::Stay;
                    }
                    Chose::Took(chosen) => chosen,
                };
                let Some((asked, ask)) = self.ask_at(ctx, &shown) else {
                    self.over = None;
                    return Act::Stay;
                };
                let host = match &ask {
                    Ask::Form { host, .. } | Ask::Link { host, .. } => *host,
                    _ => Host::Claude,
                };
                match chosen {
                    Chosen::Decide(index) if ask.takes_note(index) => {
                        let fields =
                            vec![Field::lines("note", words.ask_plan_note(), "").hint(words.ask_plan_note_hint())];
                        let form = Form::new(self.ask_title(ctx, asked, &ask), words.ask_plan_keep(), fields);
                        self.over = Some(Over::AskNote(shown, index, form));
                    }
                    Chosen::Decide(index) => {
                        let Some((answer, said)) = ask.decided(index, "") else { return Act::Stay };
                        self.over = None;
                        return self.answer(ctx, &shown, answer, said);
                    }
                    Chosen::ReadPlan => {
                        if let Ask::Plan { plan, .. } = &ask {
                            let mut crumbs = self.beside(ctx).crumbs;
                            crumbs.push(words.ask_plan().to_string());
                            let page = crate::places::reading::ReadPage::new(crumbs, "plan.md", plan);
                            return Act::Push(Page::View(Box::new(page)));
                        }
                    }
                    Chosen::Fill => {
                        if let Ask::Form { fields: Some(fields), .. } = &ask {
                            let form = self.ask_form(ctx, self.ask_title(ctx, asked, &ask), fields);
                            self.over = Some(Over::AskForm(shown, form, fields.clone()));
                        }
                    }
                    Chosen::Open | Chosen::Opened => {
                        if let (Chosen::Open, Ask::Link { url, .. }) = (&chosen, &ask)
                            && let Err(why) = crate::kit::outside::open_link(url)
                        {
                            // Not opened, it is not said to be: the link is
                            // still there to copy.
                            self.note = Some(wrong(ctx, why));
                            return Act::Stay;
                        }
                        let (answer, said) = asks::opened(host, words);
                        self.over = None;
                        return self.answer(ctx, &shown, answer, said);
                    }
                    Chosen::CopyLink => {
                        if let Ask::Link { url, .. } = &ask {
                            let url = url.clone();
                            self.copied(ctx, &url);
                        }
                    }
                    Chosen::Refuse | Chosen::Dismiss => {
                        let (answer, said) = asks::refused(host, matches!(chosen, Chosen::Dismiss), words);
                        self.over = None;
                        return self.answer(ctx, &shown, answer, said);
                    }
                    // One that cannot be answered here is put aside: its
                    // host goes on waiting, as the page's head says.
                    Chosen::Close => {
                        self.asks.retain(|asked| key_of(&asked.id) != shown);
                        self.tell_waiting();
                        self.over = None;
                    }
                }
            }
            Some(Over::AskNote(shown, index, form)) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => {
                    let shown = shown.clone();
                    self.open_ask(ctx, &shown);
                }
                Formed::Send => {
                    let (shown, index, note) = (shown.clone(), *index, form.raw("note"));
                    let answer = self.ask_at(ctx, &shown).and_then(|(_, ask)| ask.decided(index, &note));
                    self.over = None;
                    if let Some((answer, said)) = answer {
                        return self.answer(ctx, &shown, answer, said);
                    }
                }
            },
            Some(Over::AskForm(shown, form, fields)) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => {
                    let shown = shown.clone();
                    self.open_ask(ctx, &shown);
                }
                Formed::Send => {
                    let given = |index: usize| {
                        let id = format!("f{index}");
                        match &fields[index].kind {
                            FieldKind::Text { .. } | FieldKind::Number { .. } => Given::Typed(form.raw(&id)),
                            FieldKind::Boolean { .. } => Given::On(form.on(&id)),
                            FieldKind::One { .. } => Given::Chosen(
                                Some(form.raw(&id)).filter(|chosen| !chosen.is_empty()).into_iter().collect(),
                            ),
                            FieldKind::Many { .. } => Given::Chosen(form.ticked(&id)),
                        }
                    };
                    match asks::form::content(fields, given, words) {
                        Err(why) => form.failed(why),
                        Ok(content) => {
                            let shown = shown.clone();
                            let host = match self.ask_at(ctx, &shown) {
                                Some((_, Ask::Form { host, .. })) => host,
                                _ => Host::Claude,
                            };
                            let (answer, said) = asks::submitted(host, content, words);
                            self.over = None;
                            return self.answer(ctx, &shown, answer, said);
                        }
                    }
                }
            },
            _ => {}
        }
        Act::Stay
    }
}
