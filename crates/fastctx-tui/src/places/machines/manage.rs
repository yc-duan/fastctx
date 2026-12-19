//! What is done with a machine from its page: renaming it, putting it in a
//! group, sharing it and taking a share back, giving back one shared with
//! the account, the assistances of its agents' logins, direct connections
//! and the relay on its network, the memory kept for agents, how long idle
//! conversations stay, the copies it keeps, its updates, and taking it off
//! the network. Each opens a form, a menu or a question over the page.

use std::net::{IpAddr, SocketAddr};

use crossterm::event::KeyEvent;
use fastctx_types::access::HubAccount;
use fastctx_types::accounts::{AccountChange, group_name};
use fastctx_types::conversation_retention::{DAYS, RetentionAsk};
use fastctx_types::data::{CopiesAnswer, CopiesAsk, CopyHeld};
use fastctx_types::stats::MEMORY_ROOMS;
use fastctx_types::uninstall::Then;
use fastctx_types::update::UpdateCall;
use fastctx_types::{AccountName, Call, MachineName, Reply};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::machine::{Came, Do, MachinePage, Powers, auto_of};
use super::roster::Roster;
use super::words_manage::RemoveRefusal;
use crate::app::{Act, Ctx};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::Page;
use crate::places::agents::Key;
use crate::places::agents::assist::AssistPage;
use crate::text;
use crate::view::Ask;

/// The port direct connections and relays take where none is set.
const PORT: u16 = 7444;

/// Where a group is chosen.
#[derive(Clone, Debug)]
pub(super) enum Pick {
    In(String),
    New,
    Out,
}

/// Addresses chosen for one of two things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Direct,
    Relay,
}

/// What a question asked before is about.
pub(super) enum Sure {
    TakeBack(AccountName),
    StopUsing,
    Stop(Way),
    Retention(Option<u32>, Option<u32>),
    Clear(usize, Vec<CopyHeld>),
    Remove(Option<Then>),
}

pub(super) enum Over {
    Rename(Form),
    Group(Menu<Pick>),
    GroupNew(Form),
    Share(AccountName, Menu<u8>),
    ShareJobs(AccountName, Form),
    ShareNew(Form),
    Turn(Way, Menu<u8>),
    Addresses(Way, Form),
    Room(Menu<u64>),
    Retention(Menu<bool>),
    RetentionDays(bool, Menu<Option<u32>>),
    Copies(usize, Menu<u8>),
    Update(Menu<u8>),
    Remove(Menu<Option<Then>>),
    Sure(Sure, Confirm),
}

impl Over {
    pub(super) fn paste(&mut self, pasted: &str) {
        match self {
            Over::Rename(form)
            | Over::GroupNew(form)
            | Over::ShareJobs(_, form)
            | Over::ShareNew(form)
            | Over::Addresses(_, form) => form.paste(pasted),
            Over::Sure(_, confirm) => confirm.paste(pasted),
            _ => {}
        }
    }

    pub(super) fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect, _crumbs: &[String]) {
        match self {
            Over::Rename(form)
            | Over::GroupNew(form)
            | Over::ShareJobs(_, form)
            | Over::ShareNew(form)
            | Over::Addresses(_, form) => form.draw_panel(ctx, frame, area, None),
            Over::Group(menu) => menu.draw(ctx, frame, area),
            Over::Share(_, menu) | Over::Turn(_, menu) | Over::Copies(_, menu) | Over::Update(menu) => {
                menu.draw(ctx, frame, area)
            }
            Over::Room(menu) => menu.draw(ctx, frame, area),
            Over::Retention(menu) => menu.draw(ctx, frame, area),
            Over::RetentionDays(_, menu) => menu.draw(ctx, frame, area),
            Over::Remove(menu) => menu.draw(ctx, frame, area),
            Over::Sure(_, confirm) => confirm.draw(ctx, frame, area),
        }
    }
}

/// The addresses a machine may be reached at, as its hub saw it and its
/// network cards tell: link-local ones are of no use to another.
fn candidates(world: &fastctx_types::world::WorldNow, page: &MachinePage, way: Way) -> Vec<IpAddr> {
    let hub = world.accounts.hubs.iter().find(|hub| hub.hub == page.seat.hub_id);
    let member = hub.and_then(|hub| hub.members.iter().find(|member| member.name == page.seat.name));
    let Some(reach) = member.and_then(|member| member.reach.as_ref()) else { return Vec::new() };
    let mut found: Vec<IpAddr> = Vec::new();
    if way == Way::Direct
        && let Some(seen) = reach.seen
    {
        found.push(seen);
    }
    for ip in &reach.interfaces {
        let local = match ip {
            IpAddr::V6(v6) => v6.segments()[0] & 0xffc0 == 0xfe80 || v6.is_loopback(),
            IpAddr::V4(v4) => v4.is_loopback() || v4.is_link_local(),
        };
        if !local && !found.contains(ip) {
            found.push(*ip);
        }
    }
    found
}

impl MachinePage {
    /// A change made as `by`, and what is said once it is made.
    fn change(&self, by: &HubAccount, change: AccountChange, said: String) -> Act {
        let (hub, account) = (self.seat.hub.clone(), by.account.clone());
        Act::Ask(Ask::new(move |world| async move {
            Came::Done(world.account(Some(hub), account, change).await.map(|_| said).map_err(|error| error.to_string()))
        }))
    }

    /// Begins `deed`: a form, a menu or a question over the page, or another
    /// page.
    pub(super) fn begin(&mut self, ctx: &Ctx, deed: Do, powers: &Powers) -> Act {
        let words = &ctx.words;
        let Some(world) = &ctx.world else { return Act::Stay };
        let machine = self.seat.written.to_string();
        match deed {
            Do::Rename => {
                let field = Field::text("name", words.machine_name(), self.seat.name.as_str())
                    .hint(words.machine_rename_hint())
                    .needed();
                let title = words.machine_rename_title(&machine);
                self.over = Some(Over::Rename(Form::new(title, words.kit_save(), vec![field])));
            }
            Do::Group => {
                let roster = Roster::of(world, words.machines_mine(), words.machines_assisting());
                let mut groups: Vec<String> = roster
                    .seats
                    .iter()
                    .filter(|seat| seat.hub_id == self.seat.hub_id && seat.owner == self.seat.owner)
                    .filter_map(|seat| seat.group.clone())
                    .collect();
                groups.sort();
                groups.dedup();
                let mut items: Vec<Item<Pick>> = groups
                    .into_iter()
                    .map(|group| {
                        let here = self.seat.group.as_deref() == Some(group.as_str());
                        let item = Item::new(group.clone(), Pick::In(group));
                        if here { item.about(words.kit_on()) } else { item }
                    })
                    .collect();
                items.push(Item::new(words.machine_group_new(), Pick::New));
                if self.seat.group.is_some() {
                    items.push(Item::new(words.machine_group_out(), Pick::Out));
                }
                self.over = Some(Over::Group(Menu::new(words.machine_group_title(&machine), items)));
            }
            Do::Share(account) => {
                let items = vec![
                    Item::new(words.machine_share_jobs(), 0),
                    Item::new(words.machine_share_take_back(account.as_str()), 1).grave(),
                ];
                self.over =
                    Some(Over::Share(account.clone(), Menu::new(words.machine_share_to(account.as_str()), items)));
            }
            Do::ShareNew => {
                let hub = world.accounts.hubs.iter().find(|hub| hub.hub == self.seat.hub_id);
                let taken: Vec<&AccountName> = hub
                    .map(|hub| {
                        hub.shares
                            .iter()
                            .filter(|share| share.machine == self.seat.name)
                            .map(|share| &share.account)
                            .collect()
                    })
                    .unwrap_or_default();
                let options: Vec<(String, String)> = hub
                    .map(|hub| {
                        hub.accounts
                            .iter()
                            .filter(|account| !account.locked && Some(&account.name) != self.seat.owner.as_ref())
                            .filter(|account| !taken.contains(&&account.name))
                            .map(|account| (account.name.to_string(), account.name.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                if options.is_empty() {
                    self.said = Some((words.machine_share_nobody().into(), true));
                    return Act::Stay;
                }
                let first = options[0].1.clone();
                let fields = vec![
                    Field::choice("to", words.machine_share_account(), options, &first),
                    Field::text("jobs", words.machine_share_jobs(), "").hint(words.machine_share_jobs_hint()),
                    Field::said("warn", "", words.machine_share_warn()),
                ];
                let title = words.machine_share_title(&machine);
                self.over = Some(Over::ShareNew(Form::new(title, words.machine_share_go(), fields)));
            }
            Do::StopUsing => {
                let owner = self.seat.owner.as_ref().map(ToString::to_string).unwrap_or_default();
                let confirm = Confirm::new(
                    words.machine_stop_using_title(&machine),
                    words.machine_stop_using_what(&owner),
                    words.machine_stop_using(),
                )
                .grave();
                self.over = Some(Over::Sure(Sure::StopUsing, confirm));
            }
            Do::Assist(at) => {
                let Some((agent, login)) = self.agent_logins().into_iter().nth(at) else { return Act::Stay };
                let Some(by) = powers.holder.clone() else { return Act::Stay };
                let home = (!login.default).then(|| login.dir.clone());
                let key = Key { machine: self.seat.name.clone(), agent: agent.clone(), dir: login.dir.clone() };
                let name = format!("{} · {}", words.machines_assisted(), words.agent(agent.as_str()));
                let page = AssistPage::new(self.crumbs.clone(), key, home, by, self.seat.hub.clone(), true, &name);
                return Act::Push(Page::View(Box::new(page)));
            }
            Do::Direct | Do::Relay => {
                let way = if deed == Do::Direct { Way::Direct } else { Way::Relay };
                let hub = world.accounts.hubs.iter().find(|hub| hub.hub == self.seat.hub_id);
                let member = hub.and_then(|hub| hub.members.iter().find(|member| member.name == self.seat.name));
                let on = member.is_some_and(|member| {
                    if way == Way::Direct { !member.direct.is_empty() } else { !member.relay.is_empty() }
                });
                if on {
                    let title = if way == Way::Direct { words.machine_direct() } else { words.machine_relay() };
                    let items =
                        vec![Item::new(words.machine_addresses(), 0), Item::new(words.machine_stop(), 1).grave()];
                    self.over = Some(Over::Turn(way, Menu::new(title, items)));
                } else {
                    return self.addresses(ctx, way);
                }
            }
            Do::Room => {
                let current = match &self.stats {
                    Some(Ok(stats)) => stats.memory.room,
                    _ => None,
                };
                let items = MEMORY_ROOMS
                    .iter()
                    .map(|bytes| {
                        let name = if *bytes == 0 { words.machine_room_none().to_string() } else { text::size(*bytes) };
                        let item = Item::new(name, *bytes);
                        if current == Some(*bytes) { item.about(words.kit_on()) } else { item }
                    })
                    .collect();
                self.over = Some(Over::Room(Menu::new(words.machine_room(), items)));
            }
            Do::Retention => {
                let Some(Ok(answer)) = &self.retention else { return Act::Stay };
                if !answer.owner {
                    self.said = Some((words.machine_retention_viewer().into(), true));
                    return Act::Stay;
                }
                let days = |days: Option<u32>| match days {
                    Some(days) => words.machine_retention_days(days),
                    None => words.machine_retention_keep().to_string(),
                };
                let items = vec![
                    Item::new(words.machine_retention_own(), true).about(days(answer.rule.own_days)),
                    Item::new(words.machine_retention_assisted(), false).about(days(answer.rule.assisted_days)),
                ];
                self.over = Some(Over::Retention(Menu::new(words.machine_retention(), items)));
            }
            Do::Copies(at) => {
                let Some(Ok(accounts)) = &self.copies else { return Act::Stay };
                let Some(of) = accounts.get(at) else { return Act::Stay };
                let switch = if of.on { words.machine_copies_to_used() } else { words.machine_copies_to_all() };
                let mut items = if of.selection.is_some() {
                    vec![Item::new(words.here_data(), 3)]
                } else {
                    vec![Item::new(switch, 0), Item::new(words.machine_copies_auto(), 1)]
                };
                if of.paused_bytes > 0 {
                    items.push(Item::new(words.machine_copies_clear(), 2).grave());
                }
                let title = format!("{} · {}", words.machine_copies(), of.account);
                self.over = Some(Over::Copies(at, Menu::new(title, items)));
            }
            Do::Update => {
                let Some(Ok(state)) = &self.update else { return Act::Stay };
                let mut items = Vec::new();
                if let Some(offer) = state.offer.as_ref().or(state.available.as_ref()) {
                    items.push(Item::new(words.machine_update_to(&offer.version), 0));
                }
                let auto = auto_of(state);
                for (on, value) in [(true, 1), (false, 2)] {
                    let item = Item::new(words.machine_update_mode(on), value);
                    items.push(if on == auto { item.about(words.kit_on()) } else { item });
                }
                self.over = Some(Over::Update(Menu::new(words.machine_update(), items)));
            }
            Do::Remove => {
                let hub = world.accounts.hubs.iter().find(|hub| hub.hub == self.seat.hub_id);
                let app = matches!(&self.update, Some(Ok(state)) if state.app.is_some());
                let refusal = if self.seat.hub_machine {
                    Some(RemoveRefusal::Hub)
                } else if !hub.is_some_and(|hub| hub.uninstalls) {
                    Some(RemoveRefusal::Older)
                } else if self.seat.managed {
                    Some(RemoveRefusal::Managed)
                } else if app {
                    Some(RemoveRefusal::App)
                } else if powers.holder.is_none() {
                    Some(RemoveRefusal::Member)
                } else {
                    None
                };
                let off = refusal.map(|why| words.machine_remove_why_not(why).to_string());
                let mut uninstall = Item::new(words.machine_remove_uninstall(), Some(Then::Uninstall)).off(off.clone());
                if !self.seat.online && refusal.is_none() {
                    uninstall = uninstall.about(words.machine_remove_offline());
                }
                let items = vec![
                    uninstall,
                    Item::new(words.machine_remove_everything(), Some(Then::Everything)).off(off).grave(),
                    Item::new(words.machine_remove_only(), None),
                ];
                self.over = Some(Over::Remove(Menu::new(words.machine_remove_title(&machine), items)));
            }
        }
        Act::Stay
    }

    /// The form that chooses where direct connections or the relay are.
    fn addresses(&mut self, ctx: &Ctx, way: Way) -> Act {
        let words = &ctx.words;
        let Some(world) = &ctx.world else { return Act::Stay };
        let hub = world.accounts.hubs.iter().find(|hub| hub.hub == self.seat.hub_id);
        let member = hub.and_then(|hub| hub.members.iter().find(|member| member.name == self.seat.name));
        let now: Vec<SocketAddr> = member
            .map(|member| if way == Way::Direct { member.direct.clone() } else { member.relay.clone() })
            .unwrap_or_default();
        let port = now.first().map_or(PORT, SocketAddr::port);
        let mut options: Vec<(String, String, bool)> = candidates(world, self, way)
            .into_iter()
            .map(|ip| (ip.to_string(), ip.to_string(), now.iter().any(|at| at.ip() == ip)))
            .collect();
        for at in &now {
            if !options.iter().any(|(_, value, _)| *value == at.ip().to_string()) {
                options.push((at.ip().to_string(), at.ip().to_string(), true));
            }
        }
        let machine = self.seat.written.to_string();
        let (title, go, hint) = match way {
            Way::Direct => (words.machine_direct_title(&machine), words.machine_allow(), words.machine_direct_hint()),
            Way::Relay => (words.machine_relay_title(&machine), words.machine_relay_go(), ""),
        };
        let mut fields = vec![
            Field::ticks("at", words.machine_addresses(), options),
            Field::text("port", words.machine_port(), &port.to_string()).needed(),
        ];
        if !hint.is_empty() {
            fields.push(Field::said("hint", "", hint));
        }
        self.over = Some(Over::Addresses(way, Form::new(title, go, fields)));
        Act::Stay
    }

    /// The days a menu chose for one of the two rules, written, after being
    /// asked where it turns deleting on or shortens it.
    fn retention_days(&mut self, ctx: &Ctx, own: bool, days: Option<u32>) -> Act {
        let words = &ctx.words;
        let Some(Ok(answer)) = &self.retention else { return Act::Stay };
        let (mut own_days, mut assisted_days) = (answer.rule.own_days, answer.rule.assisted_days);
        let before = if own { own_days } else { assisted_days };
        if own {
            own_days = days;
        } else {
            assisted_days = days;
        }
        // Turning it on or shortening it is asked first; the rest is written.
        let sooner = match (before, days) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(before), Some(days)) => days < before,
        };
        if let (true, Some(days)) = (sooner, days) {
            let what = words.machine_retention_what(&self.seat.written.to_string(), days, answer.conversations.len());
            let confirm = Confirm::new(words.machine_retention_title(), what, words.kit_confirm()).grave();
            self.over = Some(Over::Sure(Sure::Retention(own_days, assisted_days), confirm));
            return Act::Stay;
        }
        self.over = None;
        self.write_retention(ctx, own_days, assisted_days)
    }

    fn write_retention(&mut self, ctx: &Ctx, own_days: Option<u32>, assisted_days: Option<u32>) -> Act {
        let Some(owner) = self.powers(ctx).owner else { return Act::Stay };
        let written = self.seat.written.clone();
        let said = ctx.words.machine_changed().to_string();
        Act::Ask(Ask::new(move |world| async move {
            let ask = RetentionAsk::Owner { own_days, assisted_days };
            let call = Call::ConversationRetention { machine: written, ask, account: Some(owner) };
            Came::Done(match world.call(call).await {
                Ok((Reply::ConversationRetention(_), _)) => Ok(said),
                Ok((other, _)) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            })
        }))
    }

    /// Asks the machine of the copies it keeps of one account.
    fn copies_ask(&self, at: usize, ask: CopiesAsk) -> Act {
        let written = self.seat.written.clone();
        Act::Ask(Ask::new(move |world| async move {
            let call = Call::MachineCopies { machine: written, ask };
            match world.call(call).await {
                Ok((Reply::MachineCopies(CopiesAnswer::Report { accounts }), _)) => Came::Copies(Ok(accounts)),
                Ok((Reply::MachineCopies(CopiesAnswer::Cleared(cleared)), _)) => Came::Cleared(at, Ok(cleared)),
                Ok((other, _)) => Came::Cleared(at, Err(format!("{other:?}"))),
                Err(error) => Came::Cleared(at, Err(error.to_string())),
            }
        }))
    }

    fn update_ask(&self, update: UpdateCall, said: String) -> Act {
        let written = self.seat.written.clone();
        Act::Ask(Ask::new(move |world| async move {
            let call = Call::MachineUpdates { machine: written, update };
            Came::Done(match world.call(call).await {
                Ok((Reply::Update(_), _)) | Ok((Reply::Done, _)) => Ok(said),
                Ok((other, _)) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            })
        }))
    }

    pub(super) fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let powers = self.powers(ctx);
        let machine: MachineName = self.seat.name.clone();
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Rename(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let typed = form.text("name");
                    let to = match MachineName::try_from(typed.clone()) {
                        Ok(to) => to,
                        Err(error) => {
                            form.wrong("name", error.to_string());
                            return Act::Stay;
                        }
                    };
                    form.working(ctx);
                    let said = words.machine_renamed(&typed);
                    if self.seat.here {
                        return Act::Ask(Ask::new(move |world| async move {
                            Came::Done(world.rename_here(to).await.map(|()| said).map_err(|error| error.to_string()))
                        }));
                    }
                    let Some(by) = powers.holder.clone().or(powers.admin.clone()) else { return Act::Stay };
                    return self.change(&by, AccountChange::Rename { machine, to }, said);
                }
            },
            Over::Group(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(Pick::New) => {
                    let field =
                        Field::text("group", words.machine_group_name(), "").hint(words.machine_group_rule()).needed();
                    let title = words.machine_group_title(&self.seat.written.to_string());
                    self.over = Some(Over::GroupNew(Form::new(title, words.kit_confirm(), vec![field])));
                }
                Chose::Took(pick) => {
                    let group = match pick {
                        Pick::In(group) => Some(group),
                        _ => None,
                    };
                    self.over = None;
                    let Some(by) = powers.holder.clone().or(powers.admin.clone()) else { return Act::Stay };
                    let said = words.machine_group_said(group.as_deref());
                    return self.change(&by, AccountChange::Group { machine, group }, said);
                }
            },
            Over::GroupNew(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let group = match group_name(&form.raw("group")) {
                        Ok(Some(group)) => group,
                        Ok(None) | Err(_) => {
                            form.wrong("group", words.machine_group_rule());
                            return Act::Stay;
                        }
                    };
                    form.working(ctx);
                    let Some(by) = powers.holder.clone().or(powers.admin.clone()) else { return Act::Stay };
                    let said = words.machine_group_said(Some(&group));
                    return self.change(&by, AccountChange::Group { machine, group: Some(group) }, said);
                }
            },
            Over::Share(account, menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(0) => {
                    let account = account.clone();
                    let jobs = ctx
                        .world
                        .as_ref()
                        .and_then(|world| world.accounts.hubs.iter().find(|hub| hub.hub == self.seat.hub_id))
                        .and_then(|hub| {
                            hub.shares.iter().find(|share| share.machine == machine && share.account == account)
                        })
                        .and_then(|share| share.jobs)
                        .map(|jobs| jobs.to_string())
                        .unwrap_or_default();
                    let field =
                        Field::text("jobs", words.machine_share_jobs(), &jobs).hint(words.machine_share_jobs_hint());
                    let title = words.machine_share_to(account.as_str());
                    self.over = Some(Over::ShareJobs(account, Form::new(title, words.kit_save(), vec![field])));
                }
                Chose::Took(_) => {
                    let account = account.clone();
                    let what = words.machine_share_take_back(account.as_str());
                    let confirm = Confirm::new(what.clone(), String::new(), what).grave();
                    self.over = Some(Over::Sure(Sure::TakeBack(account), confirm));
                }
            },
            Over::ShareJobs(account, form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let Ok(jobs) = jobs_of(&form.text("jobs")) else {
                        form.wrong("jobs", words.machine_share_jobs_rule());
                        return Act::Stay;
                    };
                    let to = account.clone();
                    form.working(ctx);
                    let Some(by) = powers.owner.clone().or(powers.holder.clone()) else { return Act::Stay };
                    let said = words.machine_changed().to_string();
                    return self.change(&by, AccountChange::Share { machine, to, shared: true, jobs }, said);
                }
            },
            Over::ShareNew(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let Ok(to) = AccountName::try_from(form.text("to")) else { return Act::Stay };
                    let Ok(jobs) = jobs_of(&form.text("jobs")) else {
                        form.wrong("jobs", words.machine_share_jobs_rule());
                        return Act::Stay;
                    };
                    form.working(ctx);
                    let Some(by) = powers.owner.clone().or(powers.holder.clone()) else { return Act::Stay };
                    let said = words.machine_shared_said(to.as_str(), true);
                    return self.change(&by, AccountChange::Share { machine, to, shared: true, jobs }, said);
                }
            },
            Over::Turn(way, menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(0) => {
                    let way = *way;
                    return self.addresses(ctx, way);
                }
                Chose::Took(_) => {
                    let way = *way;
                    let name = self.seat.written.to_string();
                    let (title, what) = match way {
                        Way::Direct => {
                            (words.machine_direct_stop_title(&name), words.machine_direct_stop_what().to_string())
                        }
                        Way::Relay => (words.machine_relay_stop_title(&name), String::new()),
                    };
                    let confirm = Confirm::new(title, what, words.machine_stop()).grave();
                    self.over = Some(Over::Sure(Sure::Stop(way), confirm));
                }
            },
            Over::Addresses(way, form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let port = match form.text("port").parse::<u16>() {
                        Ok(port) if port > 0 => port,
                        _ => {
                            form.wrong("port", words.machine_port_rule());
                            return Act::Stay;
                        }
                    };
                    let at: Vec<SocketAddr> = form
                        .ticked("at")
                        .iter()
                        .filter_map(|ip| ip.parse::<IpAddr>().ok())
                        .map(|ip| SocketAddr::new(ip, port))
                        .collect();
                    if at.is_empty() {
                        form.wrong("at", words.machine_pick_address());
                        return Act::Stay;
                    }
                    form.working(ctx);
                    let said = words.machine_changed().to_string();
                    return match way {
                        Way::Direct => {
                            let Some(by) = powers.admin.clone() else { return Act::Stay };
                            self.change(&by, AccountChange::Direct { machine, at }, said)
                        }
                        Way::Relay => {
                            let Some(by) = powers.holder.clone() else { return Act::Stay };
                            self.change(&by, AccountChange::Relay { machine, at }, said)
                        }
                    };
                }
            },
            Over::Room(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(bytes) => {
                    self.over = None;
                    let target = (!self.seat.here).then(|| self.seat.written.clone());
                    let said = if bytes == 0 {
                        words.machine_room_none().to_string()
                    } else {
                        words.machine_room_said(&text::size(bytes))
                    };
                    return Act::Ask(Ask::new(move |world| async move {
                        Came::Done(
                            world
                                .memory_room(target, Some(bytes))
                                .await
                                .map(|_| said)
                                .map_err(|error| error.to_string()),
                        )
                    }));
                }
            },
            Over::Retention(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(own) => {
                    let mut items = vec![Item::new(words.machine_retention_keep(), None)];
                    items.extend(DAYS.iter().map(|days| Item::new(words.machine_retention_days(*days), Some(*days))));
                    let title = if own { words.machine_retention_own() } else { words.machine_retention_assisted() };
                    self.over = Some(Over::RetentionDays(own, Menu::new(title, items)));
                }
            },
            Over::RetentionDays(own, menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(days) => {
                    let own = *own;
                    return self.retention_days(ctx, own, days);
                }
            },
            Over::Copies(at, menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(choice) => {
                    let at = *at;
                    let Some(Ok(accounts)) = &self.copies else { return Act::Stay };
                    let Some(of) = accounts.get(at).cloned() else { return Act::Stay };
                    self.over = None;
                    let ask = match choice {
                        3 => return crate::places::settings::storage::for_device(ctx, &of),
                        0 => CopiesAsk::Set { hub: of.hub, account: of.account, on: !of.on, auto: false },
                        1 => CopiesAsk::Set { hub: of.hub, account: of.account, on: of.on, auto: true },
                        _ => CopiesAsk::Clear { hub: of.hub, account: of.account, apply: false, only: None },
                    };
                    return self.copies_ask(at, ask);
                }
            },
            Over::Update(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(choice) => {
                    let Some(Ok(state)) = &self.update else { return Act::Stay };
                    let offer =
                        state.offer.as_ref().or(state.available.as_ref()).map(|manifest| manifest.version.clone());
                    self.over = None;
                    return match choice {
                        0 => self
                            .update_ask(UpdateCall::Kernel { version: offer }, words.machine_update_started().into()),
                        chosen => self.update_ask(
                            UpdateCall::Preferences { auto: Some(chosen == 1), relays: None },
                            words.machine_changed().into(),
                        ),
                    };
                }
            },
            Over::Remove(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(then) => {
                    let name = self.seat.written.to_string();
                    let go = match then {
                        Some(Then::Uninstall) => words.machine_remove_uninstall(),
                        Some(Then::Everything) => words.machine_remove_everything(),
                        None => words.machine_remove_only(),
                    };
                    let what =
                        if self.seat.online { String::new() } else { words.machine_remove_offline().to_string() };
                    let confirm = Confirm::new(words.machine_remove_title(&name), what, go).grave();
                    self.over = Some(Over::Sure(Sure::Remove(then), confirm));
                }
            },
            Over::Sure(sure, confirm) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let said_changed = words.machine_changed().to_string();
                    match sure {
                        Sure::TakeBack(account) => {
                            let to = account.clone();
                            let Some(by) = powers.owner.clone().or(powers.holder.clone()) else { return Act::Stay };
                            let said = words.machine_shared_said(to.as_str(), false);
                            return self.change(
                                &by,
                                AccountChange::Share { machine, to, shared: false, jobs: None },
                                said,
                            );
                        }
                        Sure::StopUsing => {
                            let Some(by) = powers.shared_to.clone() else { return Act::Stay };
                            let to = by.account.clone();
                            return self.change(
                                &by,
                                AccountChange::Share { machine, to, shared: false, jobs: None },
                                said_changed,
                            );
                        }
                        Sure::Stop(Way::Direct) => {
                            let Some(by) = powers.admin.clone() else { return Act::Stay };
                            return self.change(&by, AccountChange::Direct { machine, at: Vec::new() }, said_changed);
                        }
                        Sure::Stop(Way::Relay) => {
                            let Some(by) = powers.holder.clone() else { return Act::Stay };
                            return self.change(&by, AccountChange::Relay { machine, at: Vec::new() }, said_changed);
                        }
                        Sure::Retention(own_days, assisted_days) => {
                            let (own_days, assisted_days) = (*own_days, *assisted_days);
                            return self.write_retention(ctx, own_days, assisted_days);
                        }
                        Sure::Clear(at, keys) => {
                            let (at, keys) = (*at, keys.clone());
                            let Some(Ok(accounts)) = &self.copies else { return Act::Stay };
                            let Some(of) = accounts.get(at).cloned() else { return Act::Stay };
                            let ask =
                                CopiesAsk::Clear { hub: of.hub, account: of.account, apply: true, only: Some(keys) };
                            return self.copies_ask(at, ask);
                        }
                        Sure::Remove(then) => {
                            let then = *then;
                            let Some(by) = powers.holder.clone().or(powers.admin.clone()) else { return Act::Stay };
                            let reason = words.machine_removed_reason().to_string();
                            let said = words.machine_removed(&self.seat.written.to_string());
                            return self.change(&by, AccountChange::Remove { name: machine, reason, then }, said);
                        }
                    }
                }
            },
        }
        Act::Stay
    }

    /// What came of something done.
    pub(super) fn came(&mut self, ctx: &Ctx, came: Came) -> Act {
        let words = &ctx.words;
        match came {
            Came::Done(Ok(said)) => {
                self.over = None;
                self.said = Some((said, false));
                return Act::All(self.reread(ctx));
            }
            Came::Done(Err(why)) => {
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(
                        Over::Rename(form)
                        | Over::GroupNew(form)
                        | Over::ShareJobs(_, form)
                        | Over::ShareNew(form)
                        | Over::Addresses(_, form),
                    ) => form.failed(why),
                    Some(Over::Sure(_, confirm)) => confirm.failed(why),
                    _ => self.said = Some((why, true)),
                }
            }
            Came::Cleared(at, Ok(cleared)) => {
                if cleared.applied {
                    self.over = None;
                    let mut said = words.machine_copies_cleared(cleared.scopes, &text::size(cleared.bytes));
                    if let Some(failed) = &cleared.failed {
                        said = words.machine_copies_stopped(failed);
                    }
                    self.said = Some((said, cleared.failed.is_some()));
                    return Act::Ask(self.read_copies());
                }
                if cleared.scopes == 0 {
                    self.said = Some((words.machine_copies_none().into(), false));
                    return Act::Stay;
                }
                let account = match &self.copies {
                    Some(Ok(accounts)) => accounts.get(at).map(|of| of.account.clone()).unwrap_or_default(),
                    _ => String::new(),
                };
                let what = words.machine_copies_clear_what(
                    &self.seat.written.to_string(),
                    &account,
                    cleared.scopes,
                    &text::size(cleared.bytes),
                );
                let confirm =
                    Confirm::new(words.machine_copies_clear(), what, words.machine_copies_clear_go(cleared.scopes))
                        .grave();
                self.over = Some(Over::Sure(Sure::Clear(at, cleared.keys), confirm));
            }
            Came::Cleared(_, Err(why)) => {
                let why = words.machine_copies_stopped(&crate::problem::said(&ctx.words, &why));
                match &mut self.over {
                    Some(Over::Sure(_, confirm)) => confirm.failed(why),
                    _ => self.said = Some((why, true)),
                }
            }
            _ => {}
        }
        Act::Stay
    }

    /// Reads again what a change may have moved.
    fn reread(&self, ctx: &Ctx) -> Vec<Act> {
        let powers = self.powers(ctx);
        let mut acts = Vec::new();
        if self.seat.online {
            let machine = (!self.seat.here).then(|| self.seat.written.clone());
            acts.push(Act::Ask(Ask::new(move |world| async move {
                Came::Stats(world.stats(machine, None, None).await.map(Box::new).map_err(|error| error.to_string()))
            })));
        }
        if let (Some(owner), true) = (powers.owner, self.seat.online) {
            acts.push(Act::Ask(self.read_retention(owner)));
            acts.push(Act::Ask(self.read_copies()));
        }
        if (powers.holder.is_some() || powers.admin.is_some()) && self.seat.online {
            acts.push(Act::Ask(self.read_update()));
        }
        acts
    }
}

/// The jobs typed for a share: none for no limit, else a whole number of at
/// least one.
fn jobs_of(typed: &str) -> Result<Option<u16>, ()> {
    if typed.is_empty() {
        return Ok(None);
    }
    match typed.parse::<u16>() {
        Ok(jobs) if jobs >= 1 => Ok(Some(jobs)),
        _ => Err(()),
    }
}
