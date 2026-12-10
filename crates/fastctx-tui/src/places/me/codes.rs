//! A network's codes, and adding a device to an account: a computer joins
//! with the hub's address and the account's password, a phone scans a code
//! drawn here, a Linux host runs a line that installs Fastctx and joins, a
//! managed machine takes a code or a line for Windows or a Mac. The codes
//! that still let devices in are listed, each to be revoked.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::accounts::{AccountChange, HubAccounts, LASTING, MemberKind, TokenWay};
use fastctx_types::{AccountName, HubName, MachineName};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::copy::{self, Copied};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Page, Sheet, field, quiet, title, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// The most devices a code may let in.
const MOST: u32 = 9999;

/// Opens the codes of the network at `hub` among those listed.
pub(super) fn page(ctx: &Ctx, hub: usize) -> Act {
    let Some(seen) = super::hubs(ctx).get(hub) else { return Act::Stay };
    let Some(account) = seen.logins.first().cloned() else { return Act::Stay };
    Act::Push(Page::View(Box::new(CodesPage::new(seen.name.clone(), account))))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Computer,
    Phone,
    Line,
    Managed,
}

/// What the keys may be on: a kind of device to add, or a code.
#[derive(Clone, PartialEq)]
enum Spot {
    Add(Kind),
    Code(String),
}

enum Over {
    Form(Kind, Form),
    Revoke(String, String, Confirm),
}

/// A code or a line made, and what to say with it.
enum Came {
    Made(Result<Made, String>),
    Revoked(Result<String, String>),
}

/// What was made, to be shown on a page of its own.
pub(super) struct Made {
    kind: Kind,
    /// A code, or a line to run.
    text: String,
    /// The phone's code is drawn to be scanned.
    scan: bool,
    /// Said over it: where to run it, or what it is.
    head: String,
    /// Said under it: the steps, how long it lasts.
    notes: Vec<String>,
}

struct CodesPage {
    hub: HubName,
    account: AccountName,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

impl CodesPage {
    fn new(hub: HubName, account: AccountName) -> Self {
        Self { hub, account, list: List::default(), over: None, said: None }
    }

    fn seen<'a>(&self, ctx: &'a Ctx) -> Option<&'a HubAccounts> {
        super::hubs(ctx).iter().find(|hub| hub.name == self.hub)
    }

    fn spots(&self, ctx: &Ctx) -> Vec<Spot> {
        let mut spots: Vec<Spot> =
            [Kind::Computer, Kind::Phone, Kind::Line, Kind::Managed].into_iter().map(Spot::Add).collect();
        if let Some(seen) = self.seen(ctx) {
            let now = ctx.now;
            let mut tokens: Vec<_> = seen.tokens.iter().filter(|token| token.expires > now).collect();
            // This account's first, then the others the computer may see.
            tokens.sort_by_key(|token| (token.account != self.account, std::cmp::Reverse(token.made_at)));
            spots.extend(tokens.into_iter().map(|token| Spot::Code(token.key.clone())));
        }
        spots
    }

    /// The form that makes what `kind` takes, where one is needed.
    fn form(&self, ctx: &Ctx, kind: Kind, managed_ok: bool) -> Option<Form> {
        let words = &ctx.words;
        let spans: Vec<(String, String)> = words
            .codes_spans()
            .iter()
            .map(|(name, hours)| (name.to_string(), hours.map_or("never".into(), |h| h.to_string())))
            .collect();
        let uses = vec![
            (words.codes_uses_one().to_string(), "one".to_string()),
            (words.codes_uses_any().to_string(), "any".to_string()),
            (words.codes_uses_some().to_string(), "some".to_string()),
        ];
        match kind {
            Kind::Computer => None,
            Kind::Phone => {
                let fields = vec![
                    Field::choice("valid", words.codes_valid(), spans, "1"),
                    Field::said("steps", "", words.codes_steps_phone()),
                ];
                Some(Form::new(words.codes_kind_phone(), words.codes_make_code(), fields))
            }
            Kind::Line => {
                let mut fields = vec![
                    Field::text("name", words.codes_name(), "").hint(words.codes_name_hint()),
                    Field::choice("uses", words.codes_uses(), uses, "one"),
                    Field::text("count", words.codes_uses_count(), ""),
                    Field::choice("valid", words.codes_valid(), spans, "24"),
                ];
                if managed_ok {
                    fields
                        .push(Field::toggle("managed", words.codes_managed(), false).hint(words.codes_managed_what()));
                }
                fields.push(Field::said("steps", "", words.codes_steps_line()));
                Some(Form::new(words.codes_kind_line(), words.codes_make_command(), fields))
            }
            Kind::Managed => {
                let ways = vec![
                    (words.codes_way_code().to_string(), "code".to_string()),
                    ("Windows".to_string(), "windows".to_string()),
                    ("Mac".to_string(), "mac".to_string()),
                ];
                let fields = vec![
                    Field::choice("way", words.codes_way(), ways, "code"),
                    Field::text("name", words.codes_name(), "").hint(words.codes_label_hint()),
                    Field::choice("uses", words.codes_uses(), uses, "one"),
                    Field::text("count", words.codes_uses_count(), ""),
                    Field::choice("valid", words.codes_valid(), spans, "168"),
                    Field::said("what", "", words.codes_managed_what()),
                ];
                Some(Form::new(words.codes_kind_managed(), words.codes_make_managed(), fields))
            }
        }
    }

    /// How many devices the form lets in: none for one, zero for any.
    fn uses(form: &mut Form, ctx: &Ctx) -> Result<Option<u32>, ()> {
        match form.text("uses").as_str() {
            "any" => Ok(Some(0)),
            "some" => match form.text("count").parse::<u32>() {
                Ok(count) if (1..=MOST).contains(&count) => Ok(Some(count)),
                _ => {
                    form.wrong("count", ctx.words.codes_uses_said(MOST));
                    Err(())
                }
            },
            _ => Ok(None),
        }
    }

    fn expires(form: &Form, now: Timestamp) -> Timestamp {
        match form.text("valid").parse::<i64>() {
            Ok(hours) => now.checked_add(jiff::SignedDuration::from_hours(hours)).unwrap_or(LASTING),
            Err(_) => LASTING,
        }
    }

    /// Makes what the form of `kind` asks.
    fn make(&mut self, ctx: &Ctx, kind: Kind) -> Act {
        let words = &ctx.words;
        let Some(Over::Form(_, form)) = &mut self.over else { return Act::Stay };
        let expires = Self::expires(form, ctx.now);
        let until = (expires < LASTING).then(|| crate::words::clock(expires, ctx.now));
        let (hub, account) = (self.hub.clone(), self.account.clone());
        match kind {
            Kind::Computer => Act::Stay,
            Kind::Phone => {
                form.working(ctx);
                let notes = vec![words.codes_until(until.as_deref(), 1), words.codes_steps_phone().to_string()];
                let head = words.codes_qr().to_string();
                Act::Ask(Ask::new(move |world| async move {
                    let change = AccountChange::Token {
                        register: false,
                        name: None,
                        kind: MemberKind::Phone,
                        expires,
                        managed: false,
                        uses: None,
                        label: None,
                        way: Some(TokenWay::Scan),
                    };
                    Came::Made(match world.account(Some(hub), account, change).await {
                        Ok(Some(code)) => Ok(Made { kind, text: code, scan: true, head, notes }),
                        Ok(None) => Err("the hub made no code".into()),
                        Err(error) => Err(error.to_string()),
                    })
                }))
            }
            Kind::Line | Kind::Managed => {
                let Ok(uses) = Self::uses(form, ctx) else { return Act::Stay };
                let typed = form.text("name");
                if text::width(&typed) > 40 {
                    form.wrong("name", words.codes_label_hint());
                    return Act::Stay;
                }
                let way = if kind == Kind::Managed { form.text("way") } else { "line".to_string() };
                let managed = kind == Kind::Managed || form.on("managed");
                // One host takes the name typed; several are labelled by it.
                let (name, label) = match (uses, kind) {
                    (None, Kind::Line) if !typed.is_empty() => match MachineName::try_from(typed.clone()) {
                        Ok(name) => (Some(name), None),
                        Err(error) => {
                            form.wrong("name", error.to_string());
                            return Act::Stay;
                        }
                    },
                    _ => (None, (!typed.is_empty()).then_some(typed)),
                };
                form.working(ctx);
                let shown = uses.unwrap_or(1);
                let (head, steps) = match way.as_str() {
                    "windows" => (words.codes_windows_command(), words.codes_steps_windows()),
                    "mac" => (words.codes_mac_command(), words.codes_steps_mac()),
                    "code" => (words.codes_code(), words.codes_steps_managed()),
                    _ => (words.codes_command(), words.codes_steps_line()),
                };
                let notes = vec![words.codes_until(until.as_deref(), shown), steps.to_string()];
                let head = head.to_string();
                Act::Ask(Ask::new(move |world| async move {
                    let made = if way == "code" {
                        let change = AccountChange::Token {
                            register: true,
                            name: None,
                            kind: MemberKind::Computer,
                            expires,
                            managed: true,
                            uses,
                            label,
                            way: Some(TokenWay::Paste),
                        };
                        match world.account(Some(hub), account, change).await {
                            Ok(Some(code)) => Ok(format!("{code}\n\nfastctx login --token {code}")),
                            Ok(None) => Err("the hub made no code".into()),
                            Err(error) => Err(error.to_string()),
                        }
                    } else {
                        let (windows, mac) = (way == "windows", way == "mac");
                        world
                            .server_command(Some(hub), account, name, expires, managed, uses, label, windows, mac)
                            .await
                            .map_err(|error| error.to_string())
                    };
                    Came::Made(made.map(|text| Made { kind, text, scan: false, head, notes }))
                }))
            }
        }
    }

    /// What a code is, in full, for the sheet beside the list.
    fn about(&self, ctx: &Ctx, key: &str) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let Some(token) = self.seen(ctx).and_then(|seen| seen.tokens.iter().find(|token| token.key == key)) else {
            return Vec::new();
        };
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let mut rows = vec![Row::new(Line::from(title(ctx, words.codes_named(token)))), Row::blank()];
        rows.push(field(ctx, words.codes_way(), plain(words.codes_kind(token).to_string())));
        rows.push(field(ctx, words.codes_uses(), plain(words.codes_came(token))));
        let until = if token.expires >= LASTING {
            words.codes_lasting().to_string()
        } else {
            words.codes_until_short(&crate::words::clock(token.expires, ctx.now))
        };
        rows.push(field(ctx, words.codes_valid(), plain(until)));
        let here = ctx.world.as_ref().map(|world| world.accounts.machine.clone());
        if let Some(made_by) = token.made_by.as_ref().filter(|made_by| Some(*made_by) != here.as_ref()) {
            rows.push(Row::new(quiet(ctx, words.codes_made_on(made_by.as_str()))));
        }
        if token.account != self.account {
            rows.push(Row::new(quiet(ctx, words.codes_whose(token.account.as_str()))));
        }
        rows
    }
}

impl View for CodesPage {
    fn typing(&self) -> bool {
        matches!(self.over, Some(Over::Form(..)))
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(Over::Form(_, form)) = &mut self.over {
            form.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Made(Ok(made)) => {
                self.over = None;
                Act::Push(Page::View(Box::new(MadePage { made, said: None, list: List::default() })))
            }
            Came::Revoked(Ok(said)) => {
                self.over = None;
                self.said = Some((said, false));
                Act::Stay
            }
            Came::Made(Err(why)) | Came::Revoked(Err(why)) => {
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(Over::Form(_, form)) => form.failed(why),
                    Some(Over::Revoke(_, _, confirm)) => confirm.failed(why),
                    None => self.said = Some((why, true)),
                }
                let _ = ctx;
                Act::Stay
            }
        }
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Form(kind, form)) => {
                let kind = *kind;
                return match form.key(ctx, &key) {
                    Formed::Nothing => Act::Stay,
                    Formed::Left => {
                        self.over = None;
                        Act::Stay
                    }
                    Formed::Send => self.make(ctx, kind),
                };
            }
            Some(Over::Revoke(token, name, confirm)) => {
                return match confirm.key(&key) {
                    Answer::Nothing => Act::Stay,
                    Answer::Left => {
                        self.over = None;
                        Act::Stay
                    }
                    Answer::Go => {
                        confirm.working();
                        let (hub, account, token) = (self.hub.clone(), self.account.clone(), token.clone());
                        let said = words.codes_revoked(name);
                        Act::Ask(Ask::new(move |world| async move {
                            let change = AccountChange::RevokeToken { token };
                            Came::Revoked(
                                world
                                    .account(Some(hub), account, change)
                                    .await
                                    .map(|_| said)
                                    .map_err(|error| error.to_string()),
                            )
                        }))
                    }
                };
            }
            None => {}
        }
        let spots = self.spots(ctx);
        if self.list.key(&key, spots.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter => match spots.get(self.list.selected).cloned() {
                Some(Spot::Add(Kind::Computer)) => {
                    let Some(seen) = self.seen(ctx) else { return Act::Stay };
                    let addresses: Vec<String> = seen.addresses.iter().map(ToString::to_string).collect();
                    let address = if addresses.is_empty() { "—".to_string() } else { addresses.join(", ") };
                    let made = Made {
                        kind: Kind::Computer,
                        text: format!("{}  {address}\n{}  {}", words.codes_hub(), words.codes_account(), self.account),
                        scan: false,
                        head: words.codes_kind_computer().to_string(),
                        notes: vec![words.codes_steps_computer().to_string()],
                    };
                    Act::Push(Page::View(Box::new(MadePage { made, said: None, list: List::default() })))
                }
                Some(Spot::Add(kind)) => {
                    let managed_ok = self.seen(ctx).is_some_and(|seen| seen.managed);
                    if kind == Kind::Managed && !managed_ok {
                        self.said = Some((words.codes_managed_old().into(), true));
                        return Act::Stay;
                    }
                    if let Some(form) = self.form(ctx, kind, managed_ok) {
                        self.over = Some(Over::Form(kind, form));
                    }
                    Act::Stay
                }
                Some(Spot::Code(key)) => {
                    let Some(token) = self.seen(ctx).and_then(|seen| seen.tokens.iter().find(|token| token.key == key))
                    else {
                        return Act::Stay;
                    };
                    let name = words.codes_named(token);
                    let confirm =
                        Confirm::new(words.codes_revoke_title(&name), words.codes_revoke_what(), words.codes_revoke())
                            .grave();
                    self.over = Some(Over::Revoke(key, name, confirm));
                    Act::Stay
                }
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let spots = self.spots(ctx);
        self.list.clamp(spots.len());
        let seen = self.seen(ctx);
        let mut rows = Vec::new();
        paint::open_section(&mut rows, paint::section(words.codes_add(), look));
        let mut codes_opened = false;
        for (item, spot) in spots.iter().enumerate() {
            match spot {
                Spot::Add(kind) => {
                    let (name, about) = match kind {
                        Kind::Computer => (words.codes_kind_computer(), words.codes_steps_computer().to_string()),
                        Kind::Phone => (words.codes_kind_phone(), words.codes_qr().to_string()),
                        Kind::Line => (words.codes_kind_line(), words.codes_command().to_string()),
                        Kind::Managed => {
                            let about = if seen.is_some_and(|seen| seen.managed) {
                                words.codes_managed_what().to_string()
                            } else {
                                words.codes_managed_old().to_string()
                            };
                            (words.codes_kind_managed(), about)
                        }
                    };
                    let width = crate::pages::width_beside(area);
                    let room = width.saturating_sub(text::width(name) + 6);
                    let line = Line::from(vec![
                        Span::styled(
                            format!("{name}{}", " ".repeat(14usize.saturating_sub(text::width(name)))),
                            look.text(Role::Text),
                        ),
                        Span::styled(text::fit(&about, room), look.text(Role::Faint)),
                    ]);
                    rows.push(Row::new(line).item(item));
                }
                Spot::Code(key) => {
                    if !codes_opened {
                        paint::open_section(&mut rows, paint::section(words.codes_list(), look));
                        codes_opened = true;
                    }
                    let Some(token) = seen.and_then(|seen| seen.tokens.iter().find(|token| token.key == *key)) else {
                        continue;
                    };
                    let line = Line::from(vec![
                        Span::styled(words.codes_named(token), look.text(Role::Text)),
                        Span::styled(format!("  {}", words.codes_kind(token)), look.text(Role::Faint)),
                    ]);
                    rows.push(
                        Row::new(line)
                            .right(Line::from(Span::styled(words.codes_came(token), look.text(Role::Muted))))
                            .item(item),
                    );
                }
            }
        }
        if !codes_opened {
            paint::open_section(&mut rows, paint::section(words.codes_list(), look));
            rows.push(Row::new(quiet(ctx, words.codes_none())));
        }
        let beside = match (spots.get(self.list.selected), crate::pages::sheet_width(area)) {
            (Some(Spot::Code(key)), Some(_)) => self.about(ctx, key),
            _ => Vec::new(),
        };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        match spots.get(self.list.selected) {
            Some(Spot::Code(_)) => keys.push(("Enter", words.codes_revoke())),
            Some(Spot::Add(_)) => keys.push(("Enter", words.codes_add())),
            None => {}
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = Line::from(Span::styled(format!("{} · {}", self.hub, self.account), look.text(Role::Faint)));
        let crumbs = vec![words.me().to_string(), words.codes_list().to_string()];
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        match &mut self.over {
            Some(Over::Form(_, form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Revoke(_, _, confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}

/// What was made, shown whole: the phone's code drawn to be scanned, or a
/// line or code to copy.
struct MadePage {
    made: Made,
    said: Option<(String, bool)>,
    list: List,
}

impl View for MadePage {
    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if key.code == KeyCode::Char('y') && !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            // The line to run is copied; for a code, the code alone.
            let text = self.made.text.lines().next().unwrap_or_default().to_string();
            let text = if self.made.kind == Kind::Computer { self.made.text.clone() } else { text };
            self.said = Some(match copy::copy(&text) {
                Copied::Here => (words.codes_copied().into(), false),
                Copied::Terminal => (words.codes_copied_terminal().into(), false),
                Copied::Not(why) => (why, true),
            });
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace => Act::Back,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = paint::frame(area).body.width as usize;
        let mut rows = vec![Row::new(Line::from(title(ctx, self.made.head.clone()))), Row::blank()];
        if self.made.scan {
            match (crate::kit::qr::width(&self.made.text), crate::kit::qr::lines(&self.made.text)) {
                (Some(cells), Some(lines)) if cells <= width => {
                    rows.extend(lines.into_iter().map(Row::new));
                    rows.push(Row::blank());
                }
                _ => {
                    rows.push(Row::new(quiet(ctx, words.codes_narrow())));
                    rows.push(Row::blank());
                    rows.extend(
                        text::wrap_plain(&self.made.text, look.text(Role::Text), width).into_iter().map(Row::new),
                    );
                    rows.push(Row::blank());
                }
            }
        } else {
            for line in self.made.text.lines() {
                rows.extend(text::wrap_plain(line, look.text(Role::Link), width).into_iter().map(Row::new));
            }
            rows.push(Row::blank());
        }
        for note in &self.made.notes {
            rows.extend(text::wrap_plain(note, look.text(Role::Muted), width.min(76)).into_iter().map(Row::new));
        }
        let keys = vec![("y", words.codes_copy()), ("Enter", words.kit_back())];
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let crumbs = vec![words.me().to_string(), words.codes_list().to_string(), self.made.head.clone()];
        let page = Sheet { place: None, crumbs, right: Line::default(), rows, keys, note };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
    }
}
