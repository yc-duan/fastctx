//! The Me place: on each network this computer is on, the accounts it is
//! logged in to and their role, a call to become a member, the devices and
//! machines that came into them, the phones and web AIs logged in to them,
//! the machines and logins they give others, the agents that reach their
//! machines, their codes and, for the network's super administrator, the
//! network itself; last, joining a network or making one here. Beside the
//! list, the line the keys are on in full.

mod acts;
mod admin;
mod codes;
mod join;
mod moving;
mod words;
mod words_admin;
mod words_codes;
mod words_join;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::accounts::{HubAccounts, Level, MemberKind};
use fastctx_types::{AccountName, AgentName, MachineName};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use self::acts::Over;
use super::Place;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::{List, Sheet, field, quiet, title, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Got, View};

/// What the keys may be on, in the order drawn.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Spot {
    /// The networks dissolved since this computer left them.
    Dissolved,
    Account {
        hub: usize,
        account: AccountName,
    },
    Promotion {
        hub: usize,
        account: AccountName,
    },
    Arrival {
        hub: usize,
        account: AccountName,
        name: MachineName,
    },
    /// Managed machines that came in by one code.
    Arrivals {
        hub: usize,
        account: AccountName,
        code: String,
    },
    Device {
        hub: usize,
        account: AccountName,
        name: MachineName,
    },
    Share {
        hub: usize,
        machine: MachineName,
        to: AccountName,
    },
    Assist {
        hub: usize,
        machine: MachineName,
        to: AccountName,
        agent: AgentName,
    },
    Acting {
        hub: usize,
        account: AccountName,
        machine: MachineName,
    },
    Codes {
        hub: usize,
    },
    Admin {
        hub: usize,
    },
    Join,
    Token,
    Found,
}

#[derive(Default)]
pub struct MePage {
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

/// The networks this computer is on, as it knows them now.
fn hubs(ctx: &Ctx) -> &[HubAccounts] {
    ctx.world.as_ref().map_or(&[], |world| world.accounts.hubs.as_slice())
}

/// Whether `account` is the super administrator of `hub`.
fn is_super(hub: &HubAccounts, account: &AccountName) -> bool {
    hub.accounts.iter().any(|seen| seen.name == *account && seen.level == Level::Super && !seen.locked)
}

/// The machine `name` of `hub` is registered under `account`.
fn owned_by(hub: &HubAccounts, name: &MachineName, account: &AccountName) -> bool {
    hub.members.iter().any(|member| member.name == *name && member.home.as_ref() == Some(account))
}

impl MePage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every line the keys may be on, with what it says and what is said
    /// beside it; sections are told apart by the spots' networks.
    pub(super) fn spots(ctx: &Ctx) -> Vec<Spot> {
        let mut spots = Vec::new();
        if ctx.world.as_ref().is_some_and(|world| !world.accounts.dissolved.is_empty()) {
            spots.push(Spot::Dissolved);
        }
        for (at, hub) in hubs(ctx).iter().enumerate() {
            for account in &hub.logins {
                spots.push(Spot::Account { hub: at, account: account.clone() });
                if hub.accounts.iter().any(|seen| seen.name == *account && seen.promotion) {
                    spots.push(Spot::Promotion { hub: at, account: account.clone() });
                }
            }
            let mut codes: Vec<(AccountName, String)> = Vec::new();
            for arrival in &hub.arrivals {
                match &arrival.code {
                    Some(code) => {
                        if !codes.contains(&(arrival.account.clone(), code.clone())) {
                            codes.push((arrival.account.clone(), code.clone()));
                        }
                    }
                    None => spots.push(Spot::Arrival {
                        hub: at,
                        account: arrival.account.clone(),
                        name: arrival.name.clone(),
                    }),
                }
            }
            spots.extend(codes.into_iter().map(|(account, code)| Spot::Arrivals { hub: at, account, code }));
            for member in &hub.members {
                if member.kind != MemberKind::Computer
                    && let Some(account) = hub.logins.iter().find(|account| member.logins.contains(account))
                {
                    spots.push(Spot::Device { hub: at, account: account.clone(), name: member.name.clone() });
                }
            }
            for share in &hub.shares {
                if hub.logins.iter().any(|account| owned_by(hub, &share.machine, account)) {
                    spots.push(Spot::Share { hub: at, machine: share.machine.clone(), to: share.account.clone() });
                }
            }
            for assist in &hub.assists {
                if hub.logins.iter().any(|account| owned_by(hub, &assist.machine, account)) {
                    spots.push(Spot::Assist {
                        hub: at,
                        machine: assist.machine.clone(),
                        to: assist.account.clone(),
                        agent: assist.agent.clone(),
                    });
                }
            }
            for acting in &hub.acting {
                if hub.logins.contains(&acting.account) {
                    spots.push(Spot::Acting {
                        hub: at,
                        account: acting.account.clone(),
                        machine: acting.machine.clone(),
                    });
                }
            }
            if !hub.logins.is_empty() {
                spots.push(Spot::Codes { hub: at });
            }
            if hub.logins.iter().any(|account| is_super(hub, account)) {
                spots.push(Spot::Admin { hub: at });
            }
        }
        spots.extend([Spot::Join, Spot::Token, Spot::Found]);
        spots
    }

    /// The network a spot is of, for the section it is drawn in.
    fn hub_of(spot: &Spot) -> Option<usize> {
        match spot {
            Spot::Account { hub, .. }
            | Spot::Promotion { hub, .. }
            | Spot::Arrival { hub, .. }
            | Spot::Arrivals { hub, .. }
            | Spot::Device { hub, .. }
            | Spot::Share { hub, .. }
            | Spot::Assist { hub, .. }
            | Spot::Acting { hub, .. }
            | Spot::Codes { hub }
            | Spot::Admin { hub } => Some(*hub),
            Spot::Dissolved | Spot::Join | Spot::Token | Spot::Found => None,
        }
    }

    /// What a line says, and what is said quieter at its end.
    fn line(ctx: &Ctx, spot: &Spot) -> (Vec<Span<'static>>, String) {
        let look = &ctx.look;
        let words = &ctx.words;
        let hubs = hubs(ctx);
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let when = |at: jiff::Timestamp| crate::words::clock(at, ctx.now);
        match spot {
            Spot::Dissolved => {
                let dissolved = ctx.world.as_ref().map(|world| world.accounts.dissolved.clone()).unwrap_or_default();
                let said: Vec<String> =
                    dissolved.iter().map(|gone| words.me_dissolved(gone.hub.as_str(), &when(gone.at))).collect();
                (vec![Span::styled(said.join("；"), look.text(Role::Caution))], String::new())
            }
            Spot::Account { hub, account } => {
                let hub = &hubs[*hub];
                let level =
                    hub.accounts.iter().find(|seen| seen.name == *account).map(|seen| words.me_level(&seen.level));
                (plain(account.to_string()), level.unwrap_or_default().to_string())
            }
            Spot::Promotion { hub, .. } => {
                let admin = hubs[*hub]
                    .accounts
                    .iter()
                    .find(|seen| seen.level == Level::Super)
                    .map(|seen| seen.name.to_string())
                    .unwrap_or_default();
                (vec![Span::styled(words.me_promotion(&admin), look.text(Role::Accent))], String::new())
            }
            Spot::Arrival { hub, account, name } => {
                let hub = &hubs[*hub];
                let arrival = hub.arrivals.iter().find(|arrival| arrival.account == *account && arrival.name == *name);
                let kind = hub
                    .members
                    .iter()
                    .find(|member| member.name == *name)
                    .map(|member| words.me_kind(&member.kind))
                    .unwrap_or_else(|| words.me_kind(&MemberKind::Computer));
                let at = arrival.map(|arrival| when(arrival.noticed_at)).unwrap_or_default();
                (
                    vec![Span::styled(words.me_arrived(kind, name.as_str(), &at), look.text(Role::Accent))],
                    account.to_string(),
                )
            }
            Spot::Arrivals { hub, account, code } => {
                let hub = &hubs[*hub];
                let came: Vec<_> = hub
                    .arrivals
                    .iter()
                    .filter(|arrival| arrival.account == *account && arrival.code.as_ref() == Some(code))
                    .collect();
                let at = came.iter().map(|arrival| arrival.noticed_at).max().map(when).unwrap_or_default();
                let name = hub
                    .tokens
                    .iter()
                    .find(|token| token.key == *code)
                    .and_then(|token| token.label.clone().or_else(|| token.name.as_ref().map(ToString::to_string)))
                    .unwrap_or_else(|| words.me_some_code().to_string());
                let said = words.me_arrived_by_code(&name, came.len(), &at);
                (vec![Span::styled(said, look.text(Role::Accent))], account.to_string())
            }
            Spot::Device { hub, name, .. } => {
                let member = hubs[*hub].members.iter().find(|member| member.name == *name);
                let kind = member.map(|member| words.me_kind(&member.kind)).unwrap_or_default();
                let state = match member {
                    Some(member) if member.online => words.me_online().to_string(),
                    Some(member) => member
                        .since
                        .map_or_else(|| words.me_never_seen().to_string(), |since| words.me_last_seen(&when(since))),
                    None => String::new(),
                };
                (plain(format!("{name} · {kind}")), state)
            }
            Spot::Share { machine, to, .. } => {
                (plain(words.me_shared_to(to.as_str(), machine.as_str())), String::new())
            }
            Spot::Assist { machine, to, agent, .. } => {
                (plain(words.me_assisting(to.as_str(), machine.as_str(), &words.agent(agent.as_str()))), String::new())
            }
            Spot::Acting { hub, account, machine } => {
                let since = hubs[*hub]
                    .acting
                    .iter()
                    .find(|acting| acting.account == *account && acting.machine == *machine)
                    .map(|acting| when(acting.since))
                    .unwrap_or_default();
                (plain(words.me_reaching_line(machine.as_str(), &since)), String::new())
            }
            Spot::Codes { hub } => {
                let hub = &hubs[*hub];
                let count = hub.tokens.iter().filter(|token| hub.logins.contains(&token.account)).count();
                (plain(words.me_codes().to_string()), words.me_codes_said(count))
            }
            Spot::Admin { hub } => {
                (plain(words.me_admin().to_string()), words.me_admin_said(hubs[*hub].accounts.len()))
            }
            Spot::Join => (plain(words.me_join().to_string()), String::new()),
            Spot::Token => (plain(words.me_join_token().to_string()), String::new()),
            Spot::Found => (plain(words.me_found().to_string()), String::new()),
        }
    }

    /// The line the keys are on, in full, for the sheet beside the list.
    fn about(ctx: &Ctx, spot: &Spot, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let hubs = hubs(ctx);
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let quiet_rows = |said: &str| -> Vec<Row> {
            text::wrap_plain(said, look.text(Role::Muted), width).into_iter().map(Row::new).collect()
        };
        let mut rows = Vec::new();
        match spot {
            Spot::Account { hub, account } => {
                let hub = &hubs[*hub];
                rows.push(
                    Row::new(Line::from(title(ctx, account.to_string())))
                        .right(Line::from(Span::styled(words.me_linked(&hub.link), look.text(Role::Faint)))),
                );
                rows.push(Row::blank());
                if let Some(seen) = hub.accounts.iter().find(|seen| seen.name == *account) {
                    rows.push(field(
                        ctx,
                        words.me_account(),
                        plain(format!("{} · {}", hub.name, words.me_level(&seen.level))),
                    ));
                    let opened = seen.opened.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d").to_string();
                    rows.push(field(ctx, words.me_opened(), plain(opened)));
                }
                let addresses: Vec<String> = hub.addresses.iter().map(ToString::to_string).collect();
                if !addresses.is_empty() {
                    rows.push(field(ctx, words.me_addresses(), plain(addresses.join(words.listed()))));
                }
                if hub.home.as_ref() == Some(account) {
                    rows.push(Row::blank());
                    rows.extend(quiet_rows(words.me_registered()));
                }
                let level = hub.accounts.iter().find(|seen| seen.name == *account).map(|seen| seen.level);
                let admin =
                    hub.accounts.iter().find(|seen| seen.level == Level::Super).map(|seen| seen.name.to_string());
                match (level, admin) {
                    (Some(Level::Member), Some(admin)) => rows.extend(quiet_rows(&words.me_super_note(&admin))),
                    (Some(Level::Visitor), _) => rows.extend(quiet_rows(words.me_visitor_note())),
                    _ => {}
                }
            }
            Spot::Promotion { .. } => rows.extend(quiet_rows(words.me_promotion_what())),
            Spot::Arrival { name, .. } => {
                rows.push(Row::new(Line::from(title(ctx, words.me_arrivals()))));
                rows.push(Row::blank());
                rows.extend(quiet_rows(&words.me_not_me_what(name.as_str())));
            }
            Spot::Device { .. } => {
                rows.push(Row::new(Line::from(title(ctx, words.me_devices()))));
                rows.push(Row::blank());
                let (said, about) = Self::line(ctx, spot);
                let said: String = said.iter().map(|span| span.content.to_string()).collect();
                rows.extend(quiet_rows(&format!("{said}  {about}")));
            }
            Spot::Share { .. } => {
                rows.push(Row::new(Line::from(title(ctx, words.me_given()))));
                rows.push(Row::blank());
                let (said, _) = Self::line(ctx, spot);
                let said: String = said.iter().map(|span| span.content.to_string()).collect();
                rows.extend(quiet_rows(&said));
            }
            Spot::Acting { .. } => {
                rows.push(Row::new(Line::from(title(ctx, words.me_reaching()))));
                rows.push(Row::blank());
                rows.extend(quiet_rows(words.me_reaching_what()));
            }
            Spot::Assist { .. } => {
                rows.push(Row::new(Line::from(title(ctx, words.me_given()))));
                rows.push(Row::blank());
                rows.extend(quiet_rows(words.me_assist_on_machine()));
            }
            _ => {
                let (said, about) = Self::line(ctx, spot);
                let said: String = said.iter().map(|span| span.content.to_string()).collect();
                rows.extend(text::wrap_plain(&said, look.text(Role::Text), width).into_iter().map(Row::new));
                if !about.is_empty() {
                    rows.extend(quiet_rows(&about));
                }
            }
        }
        rows
    }
}

impl View for MePage {
    fn typing(&self) -> bool {
        self.over.as_ref().is_some_and(Over::typing)
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(over) = &mut self.over {
            over.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        match got.downcast::<acts::Came>() {
            Ok(came) => self.came(ctx, *came),
            Err(_) => Act::Stay,
        }
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        let spots = Self::spots(ctx);
        if self.list.key(&key, spots.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Enter => match spots.get(self.list.selected).cloned() {
                Some(spot) => self.begin(ctx, spot),
                None => Act::Stay,
            },
            KeyCode::Char('q') => Act::Quit,
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let spots = Self::spots(ctx);
        self.list.clamp(spots.len());
        let width = crate::pages::width_beside(area);
        let hubs = hubs(ctx);
        let mut rows = Vec::new();
        if hubs.is_empty() {
            rows.push(Row::new(quiet(ctx, words.me_none())));
        }
        let mut section: Option<Option<usize>> = None;
        for (item, spot) in spots.iter().enumerate() {
            let hub = Self::hub_of(spot);
            let opens = match spot {
                Spot::Join => Some(words.me_join_title().to_string()),
                Spot::Dissolved | Spot::Token | Spot::Found => None,
                _ => (section != Some(hub)).then(|| hub.map(|hub| hubs[hub].name.to_string()).unwrap_or_default()),
            };
            if let Some(name) = opens {
                let head = paint::section(&name, look);
                let head = match hub {
                    Some(hub) => {
                        head.right(Line::from(Span::styled(words.me_linked(&hubs[hub].link), look.text(Role::Faint))))
                    }
                    None => head,
                };
                paint::open_section(&mut rows, head);
            }
            section = Some(hub);
            let (said, about) = Self::line(ctx, spot);
            let room = width.saturating_sub(text::width(&about) + 4);
            let mut cut: Vec<Span<'static>> = Vec::new();
            let mut used = 0;
            for span in said {
                let left = room.saturating_sub(used);
                let fitted = text::fit(&span.content, left);
                used += text::width(&fitted);
                cut.push(Span::styled(fitted, span.style));
                if used >= room {
                    break;
                }
            }
            rows.push(
                Row::new(Line::from(cut)).right(Line::from(Span::styled(about, look.text(Role::Faint)))).item(item),
            );
        }
        let beside = match (spots.get(self.list.selected), crate::pages::sheet_width(area)) {
            (Some(spot), Some(width)) => Self::about(ctx, spot, width),
            _ => Vec::new(),
        };
        let enter = if spots.get(self.list.selected) == Some(&Spot::Dissolved) {
            words.me_seen()
        } else {
            words.me_key_change()
        };
        let keys: Vec<(&str, &str)> = vec![("Enter", enter), ("Tab", words.key_places()), ("q", words.key_quit())];
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = ctx
            .world
            .as_ref()
            .map(|world| Line::from(Span::styled(world.accounts.machine.to_string(), look.text(Role::Faint))))
            .unwrap_or_default();
        let page = Sheet { place: Some(Place::Me), crumbs: Vec::new(), right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        if let Some(over) = &mut self.over {
            over.draw(ctx, frame, area);
        }
    }
}
