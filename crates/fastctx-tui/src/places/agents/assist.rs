//! Whom a login assists: each account it is lent to, the part of its week
//! the account may use, until when, and whether the account manages it with
//! its owner. The holder of its machine gives an assistance, changes it,
//! ends it for good, and sets the lines that hold all of them alike; an
//! account that manages the login sets the shares and nothing else.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::{GrantId, HubAccount};
use fastctx_types::accounts::{AccountChange, AssistSeen};
use fastctx_types::logins::{Login, MachineLogins};
use fastctx_types::usage::Usd;
use fastctx_types::{AccountName, HubName};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::login::machine_logins;
use super::{Came, Key, find};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::reach;
use crate::text;
use crate::view::{Ask, Got, View};
use crate::words::clock;

/// A login's week in millionths of a dollar where its owner set none: the
/// World's default.
const WEEK: u64 = 3_000_000_000;

/// The hour an assistance ends at where only its last day is typed.
const HOUR: i8 = 18;

/// What holds every assistance of a login alike.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Lines {
    /// The share of the login's five-hour window past which it assists no
    /// one.
    five_hour: Option<u8>,
    /// The most turns it runs at once.
    turns: Option<u16>,
}

/// What one assistance allows, as it is asked for.
struct Terms {
    /// The part of the login's week, in percent; none is no limit.
    limit: Option<u8>,
    until: Option<Timestamp>,
    /// None leaves who manages as the hub keeps it.
    manages: Option<bool>,
    direct: Option<bool>,
}

enum Over {
    /// Whom to assist, among the network's accounts.
    Whom(Menu<AccountName>),
    /// What a new assistance allows; the account where it was chosen, else
    /// it is typed in the form.
    Add(Option<AccountName>, Form),
    Edit(AccountName, Form),
    /// Ended for good, the grants it was shown with.
    End(AccountName, Vec<GrantId>, Confirm),
    Lines(Form),
}

/// What was asked of the hub was done, or why not.
struct Done(Result<(), String>);

pub struct AssistPage {
    crumbs: Vec<String>,
    key: Key,
    /// The login's directory as an assistance names it: none for the usual
    /// one.
    home: Option<PathBuf>,
    /// The account the page acts as, and its hub's name.
    by: HubAccount,
    hub: HubName,
    /// That account holds the login's machine: it gives, changes and ends.
    /// One that only manages the login sets the shares.
    owner: bool,
    logins: Option<Box<MachineLogins>>,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

/// The part of the week an assistance allows, of a hundred: its share where
/// the hub keeps one, else its weekly dollars over the login's week.
fn limit_of(assist: &AssistSeen, week: u64) -> Option<u8> {
    if let Some(share) = assist.share.filter(|share| *share > 0) {
        return Some(share);
    }
    let weekly = assist.weekly.filter(|weekly| weekly.0 > 0)?;
    Some(((weekly.0 as f64 / week.max(1) as f64) * 100.0).round().clamp(1.0, 100.0) as u8)
}

/// When an assistance ends, as typed: a day, or a day and a time, by this
/// computer's clock; nothing typed is no end. None for what is neither, or
/// is not ahead.
fn until_of(typed: &str, now: Timestamp) -> Option<Option<Timestamp>> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Some(None);
    }
    let at = DateTime::strptime("%Y-%m-%d %H:%M", typed)
        .or_else(|_| Date::strptime("%Y-%m-%d", typed).map(|day| day.at(HOUR, 0, 0, 0)))
        .ok()?;
    let at = at.to_zoned(TimeZone::system()).ok()?.timestamp();
    (at > now).then_some(Some(at))
}

fn until_typed(until: Option<Timestamp>) -> String {
    until.map(|at| at.to_zoned(TimeZone::system()).strftime("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

impl AssistPage {
    pub fn new(
        mut crumbs: Vec<String>,
        key: Key,
        home: Option<PathBuf>,
        by: HubAccount,
        hub: HubName,
        owner: bool,
        name: &str,
    ) -> Self {
        crumbs.push(name.to_string());
        Self { crumbs, key, home, by, hub, owner, logins: None, list: List::default(), over: None, said: None }
    }

    fn read(&self) -> Ask {
        let machine = self.key.written();
        Ask::new(move |world| async move { Came::Machine(machine_logins(&world, machine).await) })
    }

    fn login(&self) -> Option<&Login> {
        find(self.logins.as_deref()?, &self.key).map(|(login, _)| login)
    }

    fn shares(&self) -> bool {
        self.key.agent.as_str() == "claude"
            || (self.key.agent.as_str() == "codex"
                && self.login().is_some_and(|l| l.ledger.as_ref().is_some_and(|l| l.codex_base.is_some())))
    }

    /// The login's week, in millionths of a dollar.
    fn week(&self) -> u64 {
        self.login()
            .and_then(|login| login.ledger.as_ref().and_then(|l| l.total).map(|t| t.figure).or(login.week))
            .map_or(WEEK, |week| week.0.max(1))
    }

    /// The login's assistances on the network the page acts in.
    fn assisted<'a>(&self, ctx: &'a Ctx) -> Vec<&'a AssistSeen> {
        let Some(world) = &ctx.world else { return Vec::new() };
        reach::assists(world, &self.key.machine, &self.key.agent, self.home.as_deref())
            .into_iter()
            .filter(|(hub, _)| hub.hub == self.by.hub)
            .map(|(_, assist)| assist)
            .collect()
    }

    fn kept<'a>(&self, ctx: &'a Ctx, account: &AccountName) -> Option<&'a AssistSeen> {
        self.assisted(ctx).into_iter().find(|assist| assist.account == *account)
    }

    /// The lines as they stand: the same on every assistance.
    fn lines(&self, ctx: &Ctx) -> Lines {
        self.assisted(ctx)
            .first()
            .map(|assist| Lines { five_hour: assist.five_hour, turns: assist.turns })
            .unwrap_or_default()
    }

    /// Whether the holder says whose machines link with this one directly:
    /// the machine is its own, and takes direct connections.
    fn directs(&self, ctx: &Ctx) -> bool {
        self.owner
            && ctx.world.as_ref().is_some_and(|world| {
                reach::owner(world, &self.key.machine).is_some() && reach::allows_direct(world, &self.key.machine)
            })
    }

    fn me(&self, ctx: &Ctx, account: &AccountName) -> bool {
        let login = HubAccount { hub: self.by.hub.clone(), account: account.clone() };
        ctx.world.as_ref().is_some_and(|world| reach::mine(world, &login))
    }

    /// The assistance of `to` with `terms` and `lines`. What is not changed
    /// of what the hub keeps goes back as it was, never worked out again
    /// from what is shown: an earlier release's dollars, a daily limit.
    fn change(&self, to: AccountName, kept: Option<&AssistSeen>, terms: Terms, lines: Lines) -> AccountChange {
        let week = self.week();
        let same = kept.is_some_and(|kept| limit_of(kept, week) == terms.limit);
        let (weekly, share, daily) = match (kept, terms.limit) {
            (Some(kept), _) if same => (kept.weekly, kept.share, kept.daily),
            (_, limit) if self.key.agent.as_str() == "codex" => {
                (None, limit.or_else(|| kept.and_then(|a| a.share.map(|_| 0))), None)
            }
            // Dollars for a node that knows no shares; a share for one that
            // does.
            (kept, Some(limit)) => {
                (Some(Usd(week / 100 * u64::from(limit))), Some(limit), kept.and_then(|kept| kept.daily))
            }
            (_, None) => (None, None, None),
        };
        AccountChange::Assist {
            machine: self.key.machine.clone(),
            to,
            agent: self.key.agent.clone(),
            home: self.home.clone(),
            assisting: true,
            until: terms.until,
            weekly,
            daily,
            five_hour: lines.five_hour,
            turns: lines.turns,
            share,
            manages: Some(terms.manages.unwrap_or(kept.is_some_and(reach::manages))),
            direct: terms.direct,
            purge: false,
            all_assists: false,
            shown: kept.map(|entry| entry.grants.clone()).unwrap_or_default(),
        }
    }

    /// Makes the changes as the page's account, one after another.
    fn send(&self, changes: Vec<AccountChange>) -> Act {
        let (hub, account) = (self.hub.clone(), self.by.account.clone());
        Act::Ask(Ask::new(move |world| async move {
            for change in changes {
                if let Err(error) = world.account(Some(hub.clone()), account.clone(), change).await {
                    return Done(Err(error.to_string()));
                }
            }
            Done(Ok(()))
        }))
    }

    /// The form a new assistance is set in; `who` is typed where it was not
    /// chosen.
    fn add_form(&self, ctx: &Ctx, who: Option<&AccountName>) -> Form {
        let words = &ctx.words;
        let mut fields = Vec::new();
        match who {
            Some(who) => fields.push(Field::said("who", words.assist_who(), who.to_string())),
            None => fields.push(Field::text("who", words.assist_who(), "").needed()),
        }
        if self.shares() {
            let roles = vec![
                (words.assist_role_share().to_string(), "share".to_string()),
                (words.assist_role_manage().to_string(), "manage".to_string()),
            ];
            fields.push(Field::choice("role", words.assist_role(), roles, "share").hint(words.assist_role_hint()));
            fields.push(Field::text("share", words.assist_share(), "25").hint(if self.key.agent.as_str() == "codex" {
                words.assist_codex_share()
            } else {
                words.assist_share_hint()
            }));
        } else {
            fields.push(Field::said("limit", words.assist_share(), words.assist_codex_unlimited()));
        }
        fields.push(Field::text("until", words.assist_until(), "").hint(words.assist_until_hint()));
        if self.directs(ctx) {
            fields.push(Field::toggle("direct", words.assist_direct(), true).hint(words.assist_direct_hint()));
        }
        fields.push(Field::said("warn", "", words.assist_warn()));
        Form::new(words.assist_add(), words.assist_add_go(), fields)
    }

    fn edit_form(&self, ctx: &Ctx, kept: &AssistSeen) -> Form {
        let words = &ctx.words;
        let manages = reach::manages(kept);
        let mut fields = Vec::new();
        if self.owner && self.shares() {
            let roles = vec![
                (words.assist_role_share().to_string(), "share".to_string()),
                (words.assist_role_manage().to_string(), "manage".to_string()),
            ];
            let role = if manages { "manage" } else { "share" };
            fields.push(Field::choice("role", words.assist_role(), roles, role).hint(words.assist_role_hint()));
        }
        if self.shares() {
            let share = limit_of(kept, self.week()).map(|share| share.to_string()).unwrap_or_default();
            fields.push(Field::text("share", words.assist_share(), &share).hint(
                if self.key.agent.as_str() == "codex" { words.assist_codex_share() } else { words.assist_share_hint() },
            ));
        }
        if self.owner {
            let until = until_typed(kept.until);
            fields.push(Field::text("until", words.assist_until(), &until).hint(words.assist_until_hint()));
            if self.directs(ctx) {
                let direct = kept.direct != Some(false);
                fields.push(Field::toggle("direct", words.assist_direct(), direct).hint(words.assist_direct_hint()));
            }
        }
        Form::new(words.assist_edit(kept.account.as_str()), words.kit_save(), fields)
    }

    /// The share typed in a form: a whole part of a hundred, or nothing
    /// where no limit is allowed. Says what is wrong with it where it is
    /// neither.
    fn share_typed(ctx: &Ctx, form: &mut Form, unlimited: bool) -> Option<Option<u8>> {
        let typed = form.text("share");
        let typed = typed.trim_end_matches('%').trim();
        if typed.is_empty() {
            if unlimited {
                return Some(None);
            }
            form.wrong("share", ctx.words.assist_share_needed());
            return None;
        }
        match typed.parse::<u8>() {
            Ok(share) if (1..=100).contains(&share) => Some(Some(share)),
            _ => {
                form.wrong("share", ctx.words.assist_share_wrong());
                None
            }
        }
    }

    /// The new assistance as its form says it, sent; or what is wrong said.
    fn add(&mut self, ctx: &Ctx) -> Act {
        let words = &ctx.words;
        let directs = self.directs(ctx);
        let shares = self.shares();
        let lines = self.lines(ctx);
        let taken: Vec<AccountName> = self.assisted(ctx).into_iter().map(|assist| assist.account.clone()).collect();
        let Some(Over::Add(who, form)) = &mut self.over else { return Act::Stay };
        let to = match who {
            Some(who) => who.clone(),
            None => match form.text("who").to_lowercase().parse::<AccountName>() {
                Ok(to) if !taken.contains(&to) => to,
                Ok(_) => {
                    form.wrong("who", words.assist_taken());
                    return Act::Stay;
                }
                Err(_) => {
                    form.wrong("who", words.assist_who_wrong());
                    return Act::Stay;
                }
            },
        };
        // One who manages is given no limit as the assistance begins.
        let manages = shares && form.text("role") == "manage";
        let limit = if shares && !manages {
            let Some(limit) = Self::share_typed(ctx, form, false) else { return Act::Stay };
            limit
        } else {
            None
        };
        let Some(until) = until_of(&form.text("until"), ctx.now) else {
            form.wrong("until", words.assist_until_wrong());
            return Act::Stay;
        };
        // Their machines link with this one directly unless it is said not.
        let direct = (directs && !form.on("direct")).then_some(false);
        form.working(ctx);
        let terms = Terms { limit, until, manages: Some(manages), direct };
        let change = self.change(to, None, terms, lines);
        self.send(vec![change])
    }

    fn edit(&mut self, ctx: &Ctx) -> Act {
        let words = &ctx.words;
        let (owner, shares, directs) = (self.owner, self.shares(), self.directs(ctx));
        let week = self.week();
        let lines = self.lines(ctx);
        let Some(Over::Edit(account, _)) = &self.over else { return Act::Stay };
        let account = account.clone();
        let Some(kept) = self.kept(ctx, &account) else {
            self.over = None;
            self.said = Some((words.assist_gone().to_string(), true));
            return Act::Stay;
        };
        let mine = self.me(ctx, &account);
        let Some(Over::Edit(_, form)) = &mut self.over else { return Act::Stay };
        let manages = (owner && shares).then(|| form.text("role") == "manage");
        let managing = manages.unwrap_or(reach::manages(kept));
        let limit = if shares {
            // No limit is its owner's to give to one who manages, and theirs
            // to take back.
            let Some(limit) = Self::share_typed(
                ctx,
                form,
                (managing && (owner || mine)) || (owner && self.key.agent.as_str() == "codex"),
            ) else {
                return Act::Stay;
            };
            limit
        } else {
            limit_of(kept, week)
        };
        let until = if owner {
            let Some(until) = until_of(&form.text("until"), ctx.now) else {
                form.wrong("until", words.assist_until_wrong());
                return Act::Stay;
            };
            until
        } else {
            kept.until
        };
        let direct = directs.then(|| form.on("direct"));
        form.working(ctx);
        let change = self.change(account, Some(kept), Terms { limit, until, manages, direct }, lines);
        self.send(vec![change])
    }

    /// The lines set anew on every assistance, each otherwise as it is.
    fn set_lines(&mut self, ctx: &Ctx) -> Act {
        let week = self.week();
        let Some(Over::Lines(form)) = &mut self.over else { return Act::Stay };
        let lines = Lines { five_hour: form.text("five").parse().ok(), turns: form.text("turns").parse().ok() };
        form.working(ctx);
        let rows = self.assisted(ctx);
        let atomic = ctx.world.as_ref().is_some_and(|world| {
            reach::assists(world, &self.key.machine, &self.key.agent, self.home.as_deref())
                .iter()
                .any(|(hub, _)| hub.hub == self.by.hub && hub.assist_edits)
        });
        if atomic && let Some(first) = rows.first() {
            let terms = Terms { limit: limit_of(first, week), until: first.until, manages: None, direct: None };
            let mut change = self.change(first.account.clone(), Some(first), terms, lines);
            if let AccountChange::Assist { all_assists, shown, .. } = &mut change {
                *all_assists = true;
                *shown = rows.iter().flat_map(|row| row.grants.iter().cloned()).collect();
            }
            return self.send(vec![change]);
        }
        let changes = rows
            .into_iter()
            .map(|kept| {
                let terms = Terms { limit: limit_of(kept, week), until: kept.until, manages: None, direct: None };
                self.change(kept.account.clone(), Some(kept), terms, lines)
            })
            .collect();
        self.send(changes)
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Whom(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(who) => {
                    let form = self.add_form(ctx, Some(&who));
                    self.over = Some(Over::Add(Some(who), form));
                }
            },
            Over::Add(_, form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => return self.add(ctx),
            },
            Over::Edit(_, form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => return self.edit(ctx),
            },
            Over::Lines(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => return self.set_lines(ctx),
            },
            Over::End(account, shown, confirm) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    // Ended for good, as it was shown: what was born under it
                    // is deleted with it, and one given again since is not
                    // taken for it.
                    let change = AccountChange::Assist {
                        machine: self.key.machine.clone(),
                        to: account.clone(),
                        agent: self.key.agent.clone(),
                        home: self.home.clone(),
                        assisting: false,
                        until: None,
                        weekly: None,
                        daily: None,
                        five_hour: None,
                        turns: None,
                        share: None,
                        manages: None,
                        direct: None,
                        purge: true,
                        all_assists: false,
                        shown: shown.clone(),
                    };
                    return self.send(vec![change]);
                }
            },
        }
        Act::Stay
    }

    /// The accounts of the network the login may be made to assist: all but
    /// this computer's own and those it assists already.
    fn others(&self, ctx: &Ctx) -> Vec<AccountName> {
        let Some(world) = &ctx.world else { return Vec::new() };
        let Some(hub) = reach::hub(world, &self.by) else { return Vec::new() };
        let taken: Vec<&AccountName> = self.assisted(ctx).into_iter().map(|assist| &assist.account).collect();
        let mut others: Vec<AccountName> = hub
            .accounts
            .iter()
            .map(|account| account.name.clone())
            .filter(|name| !hub.logins.contains(name) && !taken.contains(&name))
            .collect();
        others.sort();
        others
    }
}

impl View for AssistPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Add(_, form) | Over::Edit(_, form) | Over::Lines(form)) => form.paste(&pasted),
            Some(Over::Whom(menu)) => menu.paste(&pasted),
            Some(Over::End(_, _, confirm)) => confirm.paste(&pasted),
            None => {}
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let got = match got.downcast::<Came>() {
            Ok(came) => {
                if let Came::Machine(Ok(logins)) = *came {
                    self.logins = Some(logins);
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let Ok(done) = got.downcast::<Done>() else { return Act::Stay };
        match done.0 {
            Ok(()) => {
                self.over = None;
                self.said = Some((words.usage_reset_done().to_string(), false));
                return Act::Ask(self.read());
            }
            Err(why) => {
                // A hub of before keeps no one managing a login with its
                // owner.
                let why = if why.contains("upgrade it for that") {
                    words.assist_hub_old().to_string()
                } else {
                    crate::problem::said(&ctx.words, &why)
                };
                match &mut self.over {
                    Some(Over::Add(_, form) | Over::Edit(_, form) | Over::Lines(form)) => form.failed(why),
                    Some(Over::End(_, _, confirm)) => confirm.failed(why),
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
        let words = &ctx.words;
        let assisted = self.assisted(ctx);
        if self.list.key(&key, assisted.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        let under = assisted.get(self.list.selected).copied();
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Char('a') if self.owner => {
                let others = self.others(ctx);
                self.over = Some(if others.is_empty() {
                    // The network's accounts are not told: the name is typed.
                    Over::Add(None, self.add_form(ctx, None))
                } else {
                    let items = others.into_iter().map(|name| Item::new(name.to_string(), name)).collect();
                    Over::Whom(Menu::new(words.assist_whom(), items).finding())
                });
            }
            KeyCode::Char('l') if self.owner && !assisted.is_empty() => {
                let lines = self.lines(ctx);
                let five = [None, Some(60), Some(70), Some(80), Some(90)]
                    .into_iter()
                    .map(|stop: Option<u8>| match stop {
                        Some(stop) => (format!("{stop}%"), stop.to_string()),
                        None => (words.assist_none().to_string(), String::new()),
                    })
                    .collect();
                let turns = [None, Some(1), Some(2), Some(3), Some(4)]
                    .into_iter()
                    .map(|most: Option<u16>| match most {
                        Some(most) => (most.to_string(), most.to_string()),
                        None => (words.assist_turns_auto().to_string(), String::new()),
                    })
                    .collect();
                let chosen = |value: Option<String>| value.unwrap_or_default();
                let fields = vec![
                    Field::choice(
                        "five",
                        words.assist_five(),
                        five,
                        &chosen(lines.five_hour.map(|stop| stop.to_string())),
                    )
                    .hint(words.assist_five_hint()),
                    Field::choice(
                        "turns",
                        words.assist_turns(),
                        turns,
                        &chosen(lines.turns.map(|most| most.to_string())),
                    ),
                ];
                self.over = Some(Over::Lines(Form::new(words.assist_lines(), words.kit_save(), fields)));
            }
            KeyCode::Enter => {
                if let Some(kept) = under {
                    // A co-manager may edit only existing weekly shares.
                    if !self.owner && !self.shares() {
                        self.said = Some((words.assist_codex_unlimited().to_string(), false));
                        return Act::Stay;
                    }
                    self.over = Some(Over::Edit(kept.account.clone(), self.edit_form(ctx, kept)));
                }
            }
            KeyCode::Char('x') if self.owner => {
                if let Some(kept) = under {
                    // Bound to the assistance as it is shown now.
                    if kept.grants.is_empty() {
                        self.said = Some((words.assist_no_grants().to_string(), true));
                        return Act::Stay;
                    }
                    let who = kept.account.as_str();
                    let confirm =
                        Confirm::new(words.assist_end_title(who), words.assist_end_what(who), words.assist_end_go())
                            .grave()
                            .typing(who);
                    self.over = Some(Over::End(kept.account.clone(), kept.grants.clone(), confirm));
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
        let week = self.week();
        let assisted = self.assisted(ctx);
        let login = self.login();
        let mut rows = Vec::new();
        if assisted.is_empty() {
            rows.push(Row::new(quiet(ctx, words.assist_nobody())));
        }
        let widest = assisted.iter().map(|assist| text::width(assist.account.as_str())).max().unwrap_or(0) + 3;
        for (item, assist) in assisted.iter().enumerate() {
            let limit = limit_of(assist, week);
            let share = match (reach::manages(assist), limit) {
                (true, Some(limit)) => format!("{}  {limit}%", words.assist_role_manage()),
                (true, None) => words.assist_role_manage().to_string(),
                (false, Some(limit)) => format!("{limit}%"),
                (false, None) => words.assist_none().to_string(),
            };
            let name = assist.account.as_str();
            let mut left = vec![
                Span::styled(format!("{name}{}", " ".repeat(widest - text::width(name))), look.text(Role::Text)),
                Span::styled(share, muted),
            ];
            // What they used of the week, of their share where they have one.
            let used = login.and_then(|login| login.ledger.as_ref()).and_then(|ledger| {
                ledger
                    .shares
                    .iter()
                    .find(|share| share.account.hub == self.by.hub && share.account.account == assist.account)
            });
            if let Some(used) = used {
                let part = f64::from(used.week) / 10.0;
                let of = limit.map_or(part, |limit| part / f64::from(limit) * 100.0);
                left.push(Span::styled(format!("   {}", words.assist_used(of.round() as u32)), faint));
            }
            let mut right = Vec::new();
            let paused = login.is_some_and(|login| {
                login.pauses.iter().any(|pause| {
                    pause.paused
                        && matches!(&pause.subject, fastctx_types::risk::Subject::Account { hub, account, .. }
                            if *hub == self.by.hub && *account == assist.account)
                })
            });
            if paused {
                right.push(Span::styled(format!("{}   ", words.risk_paused_mark()), look.text(Role::Caution)));
            }
            if assist.direct == Some(false) {
                right.push(Span::styled(format!("{}   ", words.assist_not_direct()), faint));
            }
            right.push(Span::styled(
                match assist.until {
                    Some(until) => words.assist_until_at(&clock(until, ctx.now)),
                    None => words.assist_no_end().to_string(),
                },
                faint,
            ));
            rows.push(Row::new(Line::from(left)).right(Line::from(right)).item(item));
        }
        // What holds them all alike.
        if !assisted.is_empty() || self.shares() {
            paint::open_section(&mut rows, paint::section(words.assist_lines(), look));
        }
        if !assisted.is_empty() {
            let lines = self.lines(ctx);
            let five = lines.five_hour.map_or(words.assist_none().to_string(), |stop| format!("{stop}%"));
            let turns = lines.turns.map_or(words.assist_turns_auto().to_string(), |most| most.to_string());
            rows.push(Row::new(Line::from(vec![
                Span::styled(format!("{}   ", words.assist_five()), muted),
                Span::styled(five, look.text(Role::Text)),
                Span::styled(format!("      {}   ", words.assist_turns()), muted),
                Span::styled(turns, look.text(Role::Text)),
            ])));
        }
        if self.shares() {
            let note =
                if self.key.agent.as_str() == "codex" { words.assist_codex_rates() } else { words.assist_fable_line() };
            rows.extend(text::wrap_plain(note, faint, width).into_iter().map(Row::new));
        }
        self.list.clamp(assisted.len());
        let mut keys = Vec::new();
        if !assisted.is_empty() && (self.owner || self.shares()) {
            keys.push(("Enter", words.kit_change()));
        }
        if self.owner {
            keys.push(("a", words.assist_add()));
            if !assisted.is_empty() {
                keys.push(("x", words.assist_key_end()));
                keys.push(("l", words.assist_lines()));
            }
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right: Line::default(), rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Whom(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Add(_, form) | Over::Edit(_, form) | Over::Lines(form)) => {
                form.draw_panel(ctx, frame, area, None);
            }
            Some(Over::End(_, _, confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
