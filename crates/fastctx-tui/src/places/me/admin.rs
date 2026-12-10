//! A network as its super administrator keeps it: its people (adding one,
//! resetting a password, locking, making a visitor or asking to become a
//! member, handing over being the administrator, removing one) and its
//! settings (open sign-up, the background sync limit, sealing assets at
//! start and opening them, moving its hub, dissolving it). The accounts
//! this computer is logged in to are not managed here: they are Me.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::accounts::{AccountChange, AccountSeen, HubAccounts, Level};
use fastctx_types::{AccountName, HubName};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::moving::MovingPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Page, Sheet, field, quiet, title, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// The background sync limit a person may set, in megabytes a second.
const PACE: (f64, f64) = (0.1, 10_000.0);

/// Opens the network at `hub` among those listed, as its administrator.
pub(super) fn page(ctx: &Ctx, hub: usize) -> Act {
    let Some(seen) = super::hubs(ctx).get(hub) else { return Act::Stay };
    let Some(admin) = seen.logins.iter().find(|account| super::is_super(seen, account)).cloned() else {
        return Act::Stay;
    };
    Act::Push(Page::View(Box::new(AdminPage {
        hub: seen.name.clone(),
        admin,
        list: List::default(),
        over: None,
        said: None,
    })))
}

#[derive(Clone, PartialEq)]
enum Spot {
    Add,
    Person(AccountName),
    SignUp,
    Pace,
    Seal,
    OpenAssets,
    Move,
    Dissolve,
}

/// The acts on a person, by the order they are offered.
const RESET: u8 = 0;
const LOCK: u8 = 1;
const ROLE: u8 = 2;
const TRANSFER: u8 = 3;
const REMOVE: u8 = 4;

enum Over {
    Menu(AccountName, Menu<u8>),
    Add(Form),
    Reset(AccountName, Form),
    Pace(Form),
    Sure(Box<AccountChange>, String, Confirm),
}

struct Came(Result<String, String>);

struct AdminPage {
    hub: HubName,
    admin: AccountName,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

impl AdminPage {
    fn seen<'a>(&self, ctx: &'a Ctx) -> Option<&'a HubAccounts> {
        super::hubs(ctx).iter().find(|hub| hub.name == self.hub)
    }

    /// The people managed here: every account but those this computer is
    /// logged in to.
    fn people(seen: &HubAccounts) -> Vec<&AccountSeen> {
        seen.accounts.iter().filter(|account| !seen.logins.contains(&account.name)).collect()
    }

    fn spots(&self, ctx: &Ctx) -> Vec<Spot> {
        let Some(seen) = self.seen(ctx) else { return Vec::new() };
        let mut spots = vec![Spot::Add];
        spots.extend(Self::people(seen).into_iter().map(|account| Spot::Person(account.name.clone())));
        spots.push(Spot::SignUp);
        if seen.paces {
            spots.push(Spot::Pace);
        }
        if seen.asset_seals {
            spots.push(Spot::Seal);
        }
        if seen.assets_sealed.is_some() {
            spots.push(Spot::OpenAssets);
        }
        spots.push(Spot::Move);
        if seen.dissolves {
            spots.push(Spot::Dissolve);
        }
        spots
    }

    /// Makes `change` as the administrator; `said` once it is made.
    fn change(&self, change: AccountChange, said: String) -> Act {
        let (hub, admin) = (self.hub.clone(), self.admin.clone());
        Act::Ask(Ask::new(move |world| async move {
            Came(world.account(Some(hub), admin, change).await.map(|_| said).map_err(|error| error.to_string()))
        }))
    }

    /// A new password typed twice, checked as the hub will.
    fn password(form: &mut Form, ctx: &Ctx, account: &str) -> Option<String> {
        let words = &ctx.words;
        let password = form.raw("password");
        if let Some(problem) = fastctx_types::password::problem(account, &password) {
            form.wrong("password", words.me_password_problem(&problem));
            return None;
        }
        if password != form.raw("again") {
            form.wrong("again", words.me_passwords_differ());
            return None;
        }
        Some(password)
    }

    fn begin(&mut self, ctx: &Ctx, spot: Spot) -> Act {
        let words = &ctx.words;
        let Some(seen) = self.seen(ctx) else { return Act::Stay };
        match spot {
            Spot::Add => {
                let mut fields =
                    vec![Field::text("name", words.admin_name(), "").hint(words.join_account_hint()).needed()];
                if seen.roles {
                    let roles = vec![
                        (words.admin_role_member().to_string(), "member".to_string()),
                        (words.admin_role_visitor().to_string(), "visitor".to_string()),
                    ];
                    fields.push(Field::choice("role", words.admin_role(), roles, "member"));
                }
                fields.push(Field::secret("password", words.admin_initial_password()).needed());
                fields.push(Field::secret("again", words.admin_password_again()).needed());
                self.over = Some(Over::Add(Form::new(words.admin_add_title(), words.admin_add_go(), fields)));
            }
            Spot::Person(name) => {
                let Some(person) = seen.accounts.iter().find(|account| account.name == name) else { return Act::Stay };
                let mut items = vec![
                    Item::new(words.admin_reset(), RESET),
                    Item::new(if person.locked { words.admin_unlock() } else { words.admin_lock() }, LOCK),
                ];
                if seen.roles {
                    let role = match (&person.level, person.promotion) {
                        (Level::Visitor, true) => words.admin_cancel_member(),
                        (Level::Visitor, false) => words.admin_make_member(),
                        _ => words.admin_make_visitor(),
                    };
                    items.push(Item::new(role, ROLE));
                }
                if !person.locked && person.level != Level::Visitor {
                    items.push(Item::new(words.admin_make_admin(), TRANSFER));
                }
                items.push(Item::new(words.admin_remove(), REMOVE).grave());
                self.over = Some(Over::Menu(name.clone(), Menu::new(name.to_string(), items)));
            }
            Spot::SignUp => {
                if seen.self_registration {
                    return self.change(
                        AccountChange::Settings { self_registration: false },
                        words.admin_sign_up_said(false).into(),
                    );
                }
                let confirm =
                    Confirm::new(words.admin_sign_up_title(), words.admin_sign_up_what(), words.admin_sign_up_go());
                let change = AccountChange::Settings { self_registration: true };
                self.over = Some(Over::Sure(Box::new(change), words.admin_sign_up_said(true).into(), confirm));
            }
            Spot::Pace => {
                let rate =
                    seen.background_rate.map_or("4".to_string(), |rate| format!("{}", rate as f64 / 1_000_000.0));
                let fields = vec![
                    Field::toggle("on", words.admin_pace_on(), seen.background_rate.is_some()),
                    Field::text("rate", words.admin_pace_rate(), &rate).hint(words.admin_pace_range()),
                    Field::said("what", "", words.admin_pace_what()),
                ];
                self.over = Some(Over::Pace(Form::new(words.admin_pace(), words.kit_save(), fields)));
            }
            Spot::Seal => {
                let on = !seen.asset_seal_at_start;
                let confirm =
                    Confirm::new(words.admin_seal_title(on), words.admin_seal_what(on), words.admin_seal_go(on));
                self.over = Some(Over::Sure(
                    Box::new(AccountChange::AssetSeal { at_start: on }),
                    words.machine_changed().into(),
                    confirm,
                ));
            }
            Spot::OpenAssets => {
                let why = seen.assets_sealed.clone().unwrap_or_default();
                let confirm = Confirm::new(
                    words.admin_open_assets_title(),
                    words.admin_open_assets_what(&why),
                    words.admin_open_assets_go(),
                );
                self.over =
                    Some(Over::Sure(Box::new(AccountChange::OpenAssets), words.machine_changed().into(), confirm));
            }
            Spot::Move => {
                return Act::Push(Page::View(Box::new(MovingPage::new(self.hub.clone(), self.admin.clone()))));
            }
            Spot::Dissolve => {
                let away = seen.members.iter().filter(|member| !member.online).count();
                let confirm = Confirm::new(
                    words.admin_dissolve_title(seen.name.as_str()),
                    words.admin_dissolve_what(seen.name.as_str(), away),
                    words.admin_dissolve_go(),
                )
                .grave()
                .typing(seen.name.to_string());
                let change = AccountChange::Dissolve { name: seen.name.clone() };
                self.over = Some(Over::Sure(Box::new(change), String::new(), confirm));
            }
        }
        Act::Stay
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let seen = self.seen(ctx).cloned();
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Menu(name, menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(act) => {
                    let name = name.clone();
                    self.over = None;
                    let Some(seen) = seen else { return Act::Stay };
                    let Some(person) = seen.accounts.iter().find(|account| account.name == name).cloned() else {
                        return Act::Stay;
                    };
                    match act {
                        RESET => {
                            let fields = vec![
                                Field::secret("password", words.admin_initial_password()).needed(),
                                Field::secret("again", words.admin_password_again()).needed(),
                                Field::said("what", "", words.admin_reset_what()),
                            ];
                            let form =
                                Form::new(words.admin_reset_title(name.as_str()), words.admin_reset_go(), fields);
                            self.over = Some(Over::Reset(name, form));
                            Act::Stay
                        }
                        LOCK => {
                            let locked = !person.locked;
                            let said = words.admin_locked_said(name.as_str(), locked);
                            self.change(AccountChange::SetAccount { name, locked }, said)
                        }
                        ROLE => match (&person.level, person.promotion) {
                            (Level::Visitor, true) => {
                                let said = words.admin_member_cancelled(name.as_str());
                                self.change(AccountChange::SetRole { name, visitor: true }, said)
                            }
                            (Level::Visitor, false) => {
                                let said = words.admin_member_asked(name.as_str());
                                self.change(AccountChange::SetRole { name, visitor: false }, said)
                            }
                            _ => {
                                let confirm = Confirm::new(
                                    words.admin_visitor_title(name.as_str()),
                                    words.admin_visitor_what(),
                                    words.admin_make_visitor(),
                                )
                                .grave();
                                self.over = Some(Over::Sure(
                                    Box::new(AccountChange::SetRole { name, visitor: true }),
                                    String::new(),
                                    confirm,
                                ));
                                Act::Stay
                            }
                        },
                        TRANSFER => {
                            let confirm = Confirm::new(
                                words.admin_make_admin_title(name.as_str()),
                                words.admin_make_admin_what(name.as_str()),
                                words.admin_make_admin_go(),
                            )
                            .grave();
                            self.over = Some(Over::Sure(
                                Box::new(AccountChange::Transfer { to: name }),
                                String::new(),
                                confirm,
                            ));
                            Act::Stay
                        }
                        _ => {
                            let machines: Vec<String> = seen
                                .members
                                .iter()
                                .filter(|member| member.home.as_ref() == Some(&name))
                                .map(|member| member.name.to_string())
                                .collect();
                            let projects: Vec<String> = seen
                                .projects
                                .iter()
                                .filter(|project| project.owner == name)
                                .map(|project| project.name.to_string())
                                .collect();
                            let confirm = Confirm::new(
                                words.admin_remove_title(name.as_str()),
                                words.admin_remove_what(&machines, &projects),
                                words.admin_remove_go(),
                            )
                            .grave();
                            let change = AccountChange::DeleteAccount { name, opened: Some(person.opened) };
                            self.over = Some(Over::Sure(Box::new(change), String::new(), confirm));
                            Act::Stay
                        }
                    }
                }
            },
            Over::Add(form) => match form.key(ctx, key) {
                Formed::Nothing => Act::Stay,
                Formed::Left => {
                    self.over = None;
                    Act::Stay
                }
                Formed::Send => {
                    let Ok(name) = AccountName::try_from(form.text("name")) else {
                        form.wrong("name", words.join_account_hint());
                        return Act::Stay;
                    };
                    let Some(password) = Self::password(form, ctx, name.as_str()) else { return Act::Stay };
                    let visitor = form.text("role") == "visitor";
                    form.working(ctx);
                    let address = seen
                        .as_ref()
                        .and_then(|seen| seen.addresses.first())
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    let said = words.admin_added(name.as_str(), &address);
                    self.change(AccountChange::OpenAccount { name, password, visitor }, said)
                }
            },
            Over::Reset(name, form) => match form.key(ctx, key) {
                Formed::Nothing => Act::Stay,
                Formed::Left => {
                    self.over = None;
                    Act::Stay
                }
                Formed::Send => {
                    let name = name.clone();
                    let Some(password) = Self::password(form, ctx, name.as_str()) else { return Act::Stay };
                    form.working(ctx);
                    self.change(AccountChange::SetPassword { target: name, password }, words.machine_changed().into())
                }
            },
            Over::Pace(form) => match form.key(ctx, key) {
                Formed::Nothing => Act::Stay,
                Formed::Left => {
                    self.over = None;
                    Act::Stay
                }
                Formed::Send => {
                    let rate = if form.on("on") {
                        match form.text("rate").parse::<f64>() {
                            Ok(rate) if (PACE.0..=PACE.1).contains(&rate) => Some((rate * 1_000_000.0).round() as u64),
                            _ => {
                                form.wrong("rate", words.admin_pace_range());
                                return Act::Stay;
                            }
                        }
                    } else {
                        None
                    };
                    form.working(ctx);
                    self.change(AccountChange::BackgroundRate { rate }, words.machine_changed().into())
                }
            },
            Over::Sure(change, said, confirm) => match confirm.key(key) {
                Answer::Nothing => Act::Stay,
                Answer::Left => {
                    self.over = None;
                    Act::Stay
                }
                Answer::Go => {
                    confirm.working();
                    let (change, said) = ((**change).clone(), said.clone());
                    self.change(change, said)
                }
            },
        }
    }

    /// A person in full, for the sheet beside the list.
    fn about(&self, ctx: &Ctx, seen: &HubAccounts, name: &AccountName, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let Some(person) = seen.accounts.iter().find(|account| account.name == *name) else { return Vec::new() };
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let mut rows = vec![Row::new(Line::from(title(ctx, name.to_string()))), Row::blank()];
        rows.push(field(ctx, words.admin_role(), plain(words.me_level(&person.level).to_string())));
        let opened = person.opened.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d").to_string();
        rows.push(field(ctx, words.me_opened(), plain(opened)));
        if person.locked {
            rows.push(field(ctx, "", vec![Span::styled(words.admin_locked(), look.text(Role::Caution))]));
        }
        if person.promotion {
            rows.push(field(ctx, "", vec![Span::styled(words.admin_waiting(), look.text(Role::Accent))]));
        }
        let machines: Vec<String> = seen
            .members
            .iter()
            .filter(|member| member.home.as_ref() == Some(name))
            .map(|member| member.name.to_string())
            .collect();
        let said =
            if machines.is_empty() { words.admin_no_machines().to_string() } else { machines.join(words.listed()) };
        for (at, line) in
            text::wrap_plain(&said, look.text(Role::Text), width.saturating_sub(11)).into_iter().enumerate()
        {
            rows.push(field(ctx, if at == 0 { words.machines() } else { "" }, line.spans));
        }
        rows
    }
}

impl View for AdminPage {
    fn typing(&self) -> bool {
        matches!(self.over, Some(Over::Add(_) | Over::Reset(..) | Over::Pace(_)))
            || matches!(&self.over, Some(Over::Sure(change, ..)) if matches!(**change, AccountChange::Dissolve { .. }))
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Add(form) | Over::Reset(_, form) | Over::Pace(form)) => form.paste(&pasted),
            Some(Over::Sure(_, _, confirm)) => confirm.paste(&pasted),
            _ => {}
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match came.0 {
            Ok(said) => {
                self.over = None;
                self.said = (!said.is_empty()).then_some((said, false));
            }
            Err(why) => {
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(Over::Add(form) | Over::Reset(_, form) | Over::Pace(form)) => form.failed(why),
                    Some(Over::Sure(_, _, confirm)) => confirm.failed(why),
                    _ => self.said = Some((why, true)),
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.key_over(ctx, &key);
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
                Some(spot) => self.begin(ctx, spot),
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
        let Some(seen) = self.seen(ctx).cloned() else { return };
        let mut rows = Vec::new();
        let mut settings_opened = false;
        paint::open_section(&mut rows, paint::section(words.admin_people(), look));
        let setting = |name: &str, said: String| {
            Line::from(vec![
                Span::styled(
                    format!("{name}{}", " ".repeat(16usize.saturating_sub(text::width(name)).max(2))),
                    look.text(Role::Text),
                ),
                Span::styled(said, look.text(Role::Muted)),
            ])
        };
        for (item, spot) in spots.iter().enumerate() {
            let line = match spot {
                Spot::Add => Line::from(Span::styled(words.admin_add(), look.text(Role::Accent))),
                Spot::Person(name) => {
                    let Some(person) = seen.accounts.iter().find(|account| account.name == *name) else { continue };
                    let mut tags = Vec::new();
                    if person.level != Level::Member {
                        tags.push(words.me_level(&person.level).to_string());
                    }
                    if person.promotion {
                        tags.push(words.admin_waiting().to_string());
                    }
                    if person.locked {
                        tags.push(words.admin_locked().to_string());
                    }
                    let count = seen.members.iter().filter(|member| member.home.as_ref() == Some(name)).count();
                    let role = if person.locked { Role::Faint } else { Role::Text };
                    let right = Line::from(Span::styled(words.admin_machines(count), look.text(Role::Faint)));
                    let mut spans = vec![Span::styled(name.to_string(), look.text(role))];
                    if !tags.is_empty() {
                        spans.push(Span::styled(format!("  {}", tags.join(" · ")), look.text(Role::Muted)));
                    }
                    rows.push(Row::new(Line::from(spans)).right(right).item(item));
                    continue;
                }
                _ => {
                    if !settings_opened {
                        paint::open_section(&mut rows, paint::section(words.admin_settings(), look));
                        settings_opened = true;
                    }
                    match spot {
                        Spot::SignUp => setting(words.admin_sign_up(), words.admin_on(seen.self_registration).into()),
                        Spot::Pace => setting(words.admin_pace(), words.admin_pace_said(seen.background_rate)),
                        Spot::Seal => setting(words.admin_seal(), words.admin_on(seen.asset_seal_at_start).into()),
                        Spot::OpenAssets => {
                            setting(words.admin_open_assets(), seen.assets_sealed.clone().unwrap_or_default())
                        }
                        Spot::Move => setting(
                            words.admin_move(),
                            seen.hub_machine.as_ref().map(ToString::to_string).unwrap_or_default(),
                        ),
                        _ => Line::from(Span::styled(words.admin_dissolve(), look.text(Role::Wrong))),
                    }
                }
            };
            rows.push(Row::new(line).item(item));
        }
        let beside = match (spots.get(self.list.selected), crate::pages::sheet_width(area)) {
            (Some(Spot::Person(name)), Some(width)) => self.about(ctx, &seen, name, width),
            (Some(Spot::Pace), Some(width)) => text::wrap_plain(words.admin_pace_what(), look.text(Role::Muted), width)
                .into_iter()
                .map(Row::new)
                .collect(),
            (Some(Spot::Seal), Some(width)) => {
                text::wrap_plain(words.admin_seal_what(!seen.asset_seal_at_start), look.text(Role::Muted), width)
                    .into_iter()
                    .map(Row::new)
                    .collect()
            }
            _ => Vec::new(),
        };
        let keys: Vec<(&str, &str)> = vec![("Enter", words.me_key_change()), ("Esc", words.kit_back())];
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = Line::from(Span::styled(format!("{} · {}", self.hub, self.admin), look.text(Role::Faint)));
        let crumbs = vec![words.me().to_string(), words.me_admin().to_string()];
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        match &mut self.over {
            Some(Over::Menu(_, menu)) => menu.draw(ctx, frame, area),
            Some(Over::Add(form) | Over::Reset(_, form) | Over::Pace(form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Sure(_, _, confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
