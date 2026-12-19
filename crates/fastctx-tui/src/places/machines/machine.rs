//! A machine's own page: how it stands (its system, processor, memory,
//! disks, network cards, the jobs on it), its lines to the hub over a day,
//! a week or a month, and what its holder or the network's administrator
//! does with it, a line each (`manage.rs`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::HubAccount;
use fastctx_types::conversation_retention::RetentionAnswer;
use fastctx_types::data::{CopiesAnswer, CopiesAsk, CopiesOf};
use fastctx_types::logins::MachineLogins;
use fastctx_types::stats::{LineChange, MachineStats};
use fastctx_types::update::{State, UpdateCall};
use fastctx_types::{AgentName, Call, Reply};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::manage::Over;
use super::roster::{Hold, Roster, Seat};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::bar::bar;
use crate::pages::{List, Sheet, field, quiet, wrong};
use crate::paint::{self, Row};
use crate::reach;
use crate::text;
use crate::view::{Ask, Got, Sub, View};

/// The spans of time the lines are read over, in seconds.
const RANGES: [i64; 3] = [86_400, 7 * 86_400, 30 * 86_400];

/// What can be done with the machine, a line each.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Do {
    Rename,
    Group,
    /// The share with one account.
    Share(fastctx_types::AccountName),
    ShareNew,
    StopUsing,
    /// One login of an agent on it, by its place among the logins listed.
    Assist(usize),
    Direct,
    Relay,
    Room,
    Retention,
    /// What the machine keeps of one account's conversations living
    /// elsewhere, by its place in the report.
    Copies(usize),
    Update,
    Remove,
}

/// Who among this computer's accounts may do what with the machine.
#[derive(Clone, Debug, Default)]
pub(super) struct Powers {
    /// The account it is registered under, logged in here.
    pub owner: Option<HubAccount>,
    /// Its owner's, or one it is shared with whole.
    pub holder: Option<HubAccount>,
    /// Its hub's super administrator, logged in here.
    pub admin: Option<HubAccount>,
    /// One of this computer's accounts it is shared with.
    pub shared_to: Option<HubAccount>,
}

pub(super) enum Came {
    Stats(Result<Box<MachineStats>, String>),
    Retention(Result<RetentionAnswer, String>),
    Copies(Result<Vec<CopiesOf>, String>),
    Update(Result<Box<State>, String>),
    Logins(Result<Box<MachineLogins>, String>),
    /// A change was made, and what to say of it; or why not.
    Done(Result<String, String>),
    /// The copies of an account were counted to clear, or cleared.
    Cleared(usize, Result<fastctx_types::data::Cleared, String>),
    /// A while after the machine came online or took a new name: what could
    /// not be read is read again.
    Again,
    /// How this computer's node is doing, and the scenes it kept.
    Health(Result<Box<(fastctx_types::health::Health, Vec<String>)>, String>),
}

/// Whether the machine updates by itself as its holder sees it: what was
/// chosen under its network's policy, before a rollout holds it a while.
pub(super) fn auto_of(state: &State) -> bool {
    state.auto_enabled.unwrap_or(state.auto)
}

/// How long after the machine comes online, or is renamed, what failed to
/// be read is read again: a renamed machine connects anew first.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(2);

pub struct MachinePage {
    pub(super) crumbs: Vec<String>,
    pub(super) seat: Seat,
    pub(super) stats: Option<Result<Box<MachineStats>, String>>,
    pub(super) range: usize,
    pub(super) retention: Option<Result<RetentionAnswer, String>>,
    pub(super) copies: Option<Result<Vec<CopiesOf>, String>>,
    pub(super) update: Option<Result<Box<State>, String>>,
    pub(super) logins: Option<Result<Box<MachineLogins>, String>>,
    /// This computer's own: how its node is doing.
    pub(super) health: Option<Box<(fastctx_types::health::Health, Vec<String>)>>,
    pub(super) list: List,
    pub(super) over: Option<Over>,
    pub(super) said: Option<(String, bool)>,
    /// Gone from the network: the page says so and does nothing more.
    pub(super) gone: bool,
}

impl MachinePage {
    pub(super) fn new(mut crumbs: Vec<String>, seat: Seat) -> Self {
        crumbs.push(seat.written.to_string());
        Self {
            crumbs,
            seat,
            stats: None,
            range: 0,
            retention: None,
            copies: None,
            update: None,
            logins: None,
            health: None,
            list: List::default(),
            over: None,
            said: None,
            gone: false,
        }
    }

    pub(super) fn powers(&self, ctx: &Ctx) -> Powers {
        let Some(world) = &ctx.world else { return Powers::default() };
        let name = &self.seat.name;
        let owner = reach::owner(world, name);
        let holder = reach::holder(world, name);
        let admin = reach::logins(world)
            .into_iter()
            .find(|login| login.hub == self.seat.hub_id && reach::is_super(world, login));
        let shared_to = if owner.is_none() {
            reach::logins(world).into_iter().find(|login| {
                reach::hub(world, login).is_some_and(|hub| {
                    hub.shares.iter().any(|share| share.machine == *name && share.account == login.account)
                })
            })
        } else {
            None
        };
        Powers { owner, holder, admin, shared_to }
    }

    /// What is read as the page opens: how the machine stands, and what its
    /// owner manages on it.
    fn read(&self, ctx: &Ctx) -> Vec<Ask> {
        let powers = self.powers(ctx);
        let mut asks = Vec::new();
        let written = self.seat.written.clone();
        if self.seat.online {
            let machine = (!self.seat.here).then(|| written.clone());
            asks.push(Ask::new(move |world| async move {
                Came::Stats(world.stats(machine, None, None).await.map(Box::new).map_err(|error| error.to_string()))
            }));
        }
        if let (Some(owner), true) = (powers.owner.clone(), self.seat.online) {
            asks.push(self.read_retention(owner));
            asks.push(self.read_copies());
        }
        if (powers.holder.is_some() || powers.admin.is_some()) && self.seat.online {
            asks.push(self.read_update());
        }
        if powers.holder.is_some() && self.seat.online {
            let machine = written.clone();
            asks.push(Ask::new(move |world| async move {
                Came::Logins(crate::places::agents::login::machine_logins(&world, machine).await)
            }));
        }
        if self.seat.here {
            asks.push(Ask::new(|world| async move {
                Came::Health(match world.call(Call::DoctorReadings).await {
                    Ok((Reply::DoctorReadings { health, scenes, .. }, _)) => Ok(Box::new((health, scenes))),
                    Ok((other, _)) => Err(format!("{other:?}")),
                    Err(error) => Err(error.to_string()),
                })
            }));
        }
        asks
    }

    /// How this computer's node is doing, only where there is something to
    /// say: held up or stuck, a bound near its limit, the scenes it kept.
    /// The rules it broke are its developers' reading, not shown here.
    fn health_rows(&self, ctx: &Ctx) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let Some(read) = &self.health else { return Vec::new() };
        let (health, scenes) = &**read;
        let mut rows = Vec::new();
        if health.stuck > 0 {
            rows.push(field(
                ctx,
                words.machine_health_state(),
                vec![Span::styled(words.machine_health_stuck(health.stuck), look.text(Role::Wrong))],
            ));
        } else if health.busy {
            let said = words.machine_health_busy(health.held_up_ms);
            rows.push(field(ctx, words.machine_health_state(), vec![Span::styled(said, look.text(Role::Caution))]));
        }
        if let Some(near) = &health.near {
            let said = format!("{} {}%", words.troubles_bound(&near.bound), near.used);
            rows.push(field(ctx, words.machine_health_near(), vec![Span::styled(said, look.text(Role::Caution))]));
        }
        if let Some(last) = scenes.last() {
            let folder =
                std::path::Path::new(last).parent().map(|folder| folder.display().to_string()).unwrap_or_default();
            let said = format!("{}  {folder}", words.machine_health_scenes_count(scenes.len()));
            rows.push(field(ctx, words.machine_health_scenes(), vec![Span::styled(said, look.text(Role::Muted))]));
        }
        rows
    }

    /// How far the machine is toward its system's limits, as last read.
    fn limit_rows(&self, ctx: &Ctx, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let Some(Ok(stats)) = &self.stats else { return Vec::new() };
        let Some(last) = stats.limits.last() else { return Vec::new() };
        let cells = width.saturating_sub(11 + 24).clamp(8, 30);
        last.uses
            .iter()
            .filter_map(|limit| {
                let name = words.machine_limit(limit.kind)?;
                let share = if limit.limit > 0 { limit.used as f64 / limit.limit as f64 } else { 0.0 };
                let mut spans = bar(ctx, share, cells);
                spans.push(Span::styled(format!("  {} / {}", limit.used, limit.limit), look.text(Role::Text)));
                Some(field(ctx, name, spans))
            })
            .collect()
    }

    /// Whether something the page shows failed to be read, or was never read
    /// while the machine was away.
    fn missed(&self) -> bool {
        let failed = |read: Option<bool>| read == Some(true);
        self.seat.online
            && (self.stats.as_ref().is_none_or(Result::is_err)
                || failed(self.retention.as_ref().map(Result::is_err))
                || failed(self.copies.as_ref().map(Result::is_err))
                || failed(self.update.as_ref().map(Result::is_err))
                || failed(self.logins.as_ref().map(Result::is_err)))
    }

    pub(super) fn read_retention(&self, owner: HubAccount) -> Ask {
        let written = self.seat.written.clone();
        Ask::new(move |world| async move {
            let ask = fastctx_types::conversation_retention::RetentionAsk::Read;
            let call = Call::ConversationRetention { machine: written, ask, account: Some(owner) };
            Came::Retention(match world.call(call).await {
                Ok((Reply::ConversationRetention(answer), _)) => Ok(answer),
                Ok((other, _)) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            })
        })
    }

    pub(super) fn read_copies(&self) -> Ask {
        let written = self.seat.written.clone();
        Ask::new(move |world| async move {
            let call = Call::MachineCopies { machine: written, ask: CopiesAsk::Report };
            Came::Copies(match world.call(call).await {
                Ok((Reply::MachineCopies(CopiesAnswer::Report { accounts }), _)) => Ok(accounts),
                Ok((other, _)) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            })
        })
    }

    pub(super) fn read_update(&self) -> Ask {
        let written = self.seat.written.clone();
        Ask::new(move |world| async move {
            let call = Call::MachineUpdates { machine: written, update: UpdateCall::State };
            Came::Update(match world.call(call).await {
                Ok((Reply::Update(state), _)) => Ok(state),
                Ok((other, _)) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            })
        })
    }

    /// The logins of agents on the machine an assistance may name, with
    /// their agent.
    pub(super) fn agent_logins(&self) -> Vec<(AgentName, fastctx_types::logins::Login)> {
        let Some(Ok(logins)) = &self.logins else { return Vec::new() };
        let mut found = Vec::new();
        for (agent, listed) in [("claude", &logins.claude), ("codex", &logins.codex)] {
            let Ok(agent) = AgentName::try_from(agent.to_string()) else { continue };
            for login in &listed.listed {
                found.push((agent.clone(), login.clone()));
            }
        }
        found
    }

    /// What can be done, in the order drawn, with what is said of each now.
    fn deeds(&self, ctx: &Ctx, powers: &Powers) -> Vec<(Do, String, String)> {
        let words = &ctx.words;
        let world = ctx.world.as_ref();
        let hub = world.and_then(|world| world.accounts.hubs.iter().find(|hub| hub.hub == self.seat.hub_id));
        let member = hub.and_then(|hub| hub.members.iter().find(|member| member.name == self.seat.name));
        let mut deeds = Vec::new();
        let renames = hub.is_some_and(|hub| hub.renames);
        if self.seat.here || ((powers.holder.is_some() || powers.admin.is_some()) && renames) {
            deeds.push((Do::Rename, words.machine_name().into(), self.seat.written.to_string()));
        }
        if (powers.holder.is_some() || powers.admin.is_some()) && hub.is_some_and(|hub| hub.groups) {
            let group = self.seat.group.clone().unwrap_or_else(|| words.machine_no_group().into());
            deeds.push((Do::Group, words.machines_group().into(), group));
        }
        let gives = powers.owner.is_some() || powers.holder.is_some();
        if let Some(hub) = hub {
            for share in hub.shares.iter().filter(|share| share.machine == self.seat.name) {
                // One's own share is given back, not managed.
                if powers.shared_to.as_ref().is_some_and(|me| me.account == share.account) {
                    continue;
                }
                let mut said = share.jobs.map(|jobs| words.machines_jobs_most(jobs)).unwrap_or_default();
                if share.pending.is_some() {
                    said = format!("{said} {}", words.machine_share_pending()).trim().to_string();
                }
                deeds.push((Do::Share(share.account.clone()), words.machine_share_to(share.account.as_str()), said));
            }
        }
        if gives && !self.seat.hub_machine {
            deeds.push((Do::ShareNew, words.machine_share_new().into(), String::new()));
        }
        if powers.shared_to.is_some() {
            deeds.push((Do::StopUsing, words.machine_stop_using().into(), String::new()));
        }
        if powers.holder.is_some() {
            match &self.logins {
                Some(Err(why)) => deeds.push((
                    Do::Assist(usize::MAX),
                    words.machines_assisted().into(),
                    words.machine_logins_unread(&text::first_line(why)),
                )),
                _ => {
                    for (at, (agent, login)) in self.agent_logins().into_iter().enumerate() {
                        let home = (!login.default).then(|| login.dir.clone());
                        let count = world
                            .map_or(0, |world| reach::assists(world, &self.seat.name, &agent, home.as_deref()).len());
                        let name = format!("{} · {}", words.machines_assisted(), words.agent(agent.as_str()));
                        let said = format!("{} · {}", words.machine_assist_login(count), login.dir.display());
                        deeds.push((Do::Assist(at), name, said));
                    }
                }
            }
        }
        if let (Some(_), Some(member)) = (&powers.admin, member)
            && member.kind.is_computer()
            && (member.reach.is_some() || !member.direct.is_empty())
        {
            let said = if member.direct.is_empty() {
                words.machine_off().to_string()
            } else {
                member.direct.iter().map(ToString::to_string).collect::<Vec<_>>().join(words.listed())
            };
            deeds.push((Do::Direct, words.machine_direct().into(), said));
        }
        if let (Some(_), Some(member), Some(hub)) = (&powers.holder, member, hub)
            && hub.lan_relays
            && member.kind.is_computer()
            && member.direct.is_empty()
            && (!member.relay.is_empty() || member.reach.as_ref().is_some_and(|reach| !reach.interfaces.is_empty()))
        {
            let said = if member.relay.is_empty() {
                words.machine_off().to_string()
            } else {
                member.relay.iter().map(ToString::to_string).collect::<Vec<_>>().join(words.listed())
            };
            deeds.push((Do::Relay, words.machine_relay().into(), said));
        }
        if let Some(Ok(stats)) = &self.stats
            && let Some(room) = stats.memory.room
            && (self.seat.here || powers.holder.is_some())
        {
            let said = if room == 0 { words.machine_room_none().to_string() } else { text::size(room) };
            deeds.push((Do::Room, words.machine_room().into(), said));
        }
        if powers.owner.is_some() && self.seat.online {
            let said = match &self.retention {
                None => words.machines_reading().to_string(),
                Some(Err(why)) => words.machines_unread(&text::first_line(why)),
                Some(Ok(answer)) => words.machine_retention_said(answer.rule.own_days, answer.rule.assisted_days),
            };
            deeds.push((Do::Retention, words.machine_retention().into(), said));
            match &self.copies {
                None => {
                    deeds.push((Do::Copies(usize::MAX), words.machine_copies().into(), words.machines_reading().into()))
                }
                Some(Err(why)) => deeds.push((
                    Do::Copies(usize::MAX),
                    words.machine_copies().into(),
                    words.machines_unread(&text::first_line(why)),
                )),
                Some(Ok(accounts)) => {
                    for (at, of) in accounts.iter().enumerate() {
                        let mut said = match &of.selection {
                            Some(selection) => words.history_range(selection.history),
                            None => {
                                if of.on { words.machine_copies_all() } else { words.machine_copies_used() }.to_string()
                            }
                        };
                        if of.paused_scopes > 0 {
                            said = format!(
                                "{said} · {}",
                                words.machine_copies_paused(of.paused_scopes, &text::size(of.paused_bytes))
                            );
                        }
                        deeds.push((Do::Copies(at), format!("{} · {}", words.machine_copies(), of.account), said));
                    }
                }
            }
        }
        if (powers.holder.is_some() || powers.admin.is_some()) && self.seat.online {
            let said = match &self.update {
                None => words.machines_reading().to_string(),
                Some(Err(_)) => words.machine_update_unread().to_string(),
                Some(Ok(state)) => {
                    let running = state.running.clone().unwrap_or_default();
                    let offer =
                        state.offer.as_ref().or(state.available.as_ref()).map(|manifest| manifest.version.clone());
                    words.machine_update_said(&running, offer.as_deref(), auto_of(state))
                }
            };
            deeds.push((Do::Update, words.machine_update().into(), said));
        }
        if (powers.holder.is_some() || powers.admin.is_some()) && !self.seat.here {
            deeds.push((Do::Remove, words.machine_remove().into(), String::new()));
        }
        deeds
    }

    /// How the machine stands, as rows.
    fn overview(&self, ctx: &Ctx, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let mut rows = Vec::new();
        if !self.seat.online {
            rows.push(Row::new(quiet(ctx, words.machine_offline_said())));
            return rows;
        }
        let stats = match &self.stats {
            None => {
                rows.push(Row::new(quiet(ctx, words.machines_reading())));
                return rows;
            }
            Some(Err(why)) => {
                rows.push(Row::new(wrong(ctx, words.machines_unread(&text::first_line(why)))));
                return rows;
            }
            Some(Ok(stats)) => stats,
        };
        let cells = width.saturating_sub(11 + 22).clamp(8, 30);
        let mut system = stats.system.clone();
        if let Some(kernel) = &stats.kernel {
            system = format!("{system} {kernel}");
        }
        rows.push(field(ctx, words.machine_system(), plain(format!("{system} · {} · {}", stats.host, stats.arch))));
        if let Some(boot) = stats.boot {
            rows.push(field(ctx, words.machine_up(), plain(words.since(boot, stats.at))));
        }
        let node = &stats.node;
        let said = words.machine_node_said(&node.version, &words.since(node.started, stats.at), node.service);
        rows.push(field(ctx, words.machine_node(), plain(said)));
        rows.push(Row::blank());
        rows.push(field(ctx, words.machines_cpu(), plain(words.machine_threads(&stats.cpu.model, stats.cpu.threads))));
        if let Some(busy) = stats.cpu.busy {
            let mut spans = bar(ctx, f64::from(busy), cells);
            spans.push(Span::styled(format!("  {:.0}%", busy * 100.0), look.text(Role::Text)));
            rows.push(field(ctx, "", spans));
        }
        if let Some([one, five, fifteen]) = stats.cpu.load {
            rows.push(field(ctx, words.machine_load(), plain(format!("{one:.2}  {five:.2}  {fifteen:.2}"))));
        }
        let memory = &stats.memory;
        if memory.total > 0 {
            let mut spans = bar(ctx, memory.used as f64 / memory.total as f64, cells);
            spans.push(Span::styled(
                format!("  {} / {}", text::size(memory.used), text::size(memory.total)),
                look.text(Role::Text),
            ));
            rows.push(field(ctx, words.machines_memory(), spans));
        }
        if memory.swap_total > 0 {
            let mut spans = bar(ctx, memory.swap_used as f64 / memory.swap_total as f64, cells);
            spans.push(Span::styled(
                format!("  {} / {}", text::size(memory.swap_used), text::size(memory.swap_total)),
                look.text(Role::Text),
            ));
            rows.push(field(ctx, words.machine_swap(), spans));
        }
        if memory.waiting > 0 {
            rows.push(field(
                ctx,
                "",
                vec![Span::styled(words.machine_waiting_room(memory.waiting), look.text(Role::Caution))],
            ));
        }
        for gpu in &stats.gpus {
            let mut spans = vec![Span::styled(gpu.name.clone(), look.text(Role::Text))];
            if let Some(busy) = gpu.busy {
                spans.push(Span::styled(format!("  {:.0}%", busy * 100.0), look.text(Role::Muted)));
            }
            if gpu.memory_total > 0 {
                let said = format!("  {} / {}", text::size(gpu.memory_used), text::size(gpu.memory_total));
                spans.push(Span::styled(said, look.text(Role::Muted)));
            }
            rows.push(field(ctx, words.machine_gpu(), spans));
        }
        rows.push(Row::blank());
        for disk in stats.disks.iter().filter(|disk| disk.total > 0) {
            let used = 1.0 - disk.free as f64 / disk.total as f64;
            let mut spans = bar(ctx, used, cells);
            let said = words.machine_disk_left(&text::size(disk.free), &text::size(disk.total));
            spans.push(Span::styled(
                format!("  {said}"),
                look.text(if used >= 0.9 { Role::Caution } else { Role::Text }),
            ));
            if let Some(label) = disk.label.as_ref().filter(|label| !label.is_empty()) {
                spans.push(Span::styled(format!("  {label}"), look.text(Role::Faint)));
            }
            rows.push(field(ctx, &disk.at, spans));
        }
        for card in stats.cards.iter().filter(|card| card.hardware && card.up) {
            let mut said = card.name.clone();
            if let Some(speed) = card.speed {
                said = format!("{said} · {} Mb/s", speed / 1_000_000);
            }
            let addresses = card.addresses.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
            if !addresses.is_empty() {
                said = format!("{said} · {addresses}");
            }
            for (at, line) in
                text::wrap_plain(&said, look.text(Role::Text), width.saturating_sub(11)).into_iter().enumerate()
            {
                if at == 0 {
                    rows.push(field(ctx, words.machine_card(), line.spans));
                } else {
                    let mut spans = vec![Span::raw(" ".repeat(11))];
                    spans.extend(line.spans);
                    rows.push(Row::new(Line::from(spans)));
                }
            }
        }
        let jobs: Vec<String> = stats
            .jobs
            .iter()
            .map(|jobs| {
                let account = jobs.account.as_ref().map(|account| account.account.to_string()).unwrap_or_default();
                words.machine_jobs_said(&account, jobs.running, jobs.most)
            })
            .collect();
        if !jobs.is_empty() {
            rows.push(field(ctx, words.machine_jobs(), plain(jobs.join(words.listed()))));
        }
        rows
    }

    /// The machine's lines to its hubs over the span chosen.
    fn lines(&self, ctx: &Ctx) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut rows = Vec::new();
        let Some(Ok(stats)) = &self.stats else { return rows };
        if stats.lines.is_empty() {
            rows.push(Row::new(quiet(ctx, words.machine_no_lines())));
            return rows;
        }
        let from = stats.at.as_second() - RANGES[self.range];
        for line in &stats.lines {
            let since = words.since(line.since, stats.at);
            let said = words.machine_line_said(line.up, &since, line.through.as_deref());
            let role = if line.up { Role::Text } else { Role::Caution };
            rows.push(field(ctx, line.hub.as_str(), vec![Span::styled(said, look.text(role))]));
            let mut trips: Vec<u32> =
                line.trips.iter().filter(|trip| trip.at.as_second() >= from).map(|trip| trip.ms).collect();
            if !trips.is_empty() {
                trips.sort_unstable();
                let median = trips[trips.len() / 2];
                let highest = *trips.last().unwrap_or(&0);
                rows.push(field(
                    ctx,
                    "",
                    vec![Span::styled(words.machine_trips(median, highest), look.text(Role::Muted))],
                ));
            }
            let drops = line
                .changes
                .iter()
                .filter(|change| matches!(change, LineChange::Down { .. }) && change.at().as_second() >= from)
                .count();
            if drops > 0 {
                rows.push(field(ctx, "", vec![Span::styled(words.machine_drops(drops), look.text(Role::Caution))]));
            }
        }
        rows
    }
}

impl View for MachinePage {
    fn start(&mut self, ctx: &Ctx) -> Vec<Ask> {
        self.read(ctx)
    }

    fn shown(&mut self, ctx: &Ctx) -> Vec<Ask> {
        self.read(ctx)
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top || self.gone {
            return Vec::new();
        }
        let name = format!("machine-again:{}:{}", self.seat.written, self.seat.online);
        vec![Sub::new(name, move |_world, tell| async move {
            tokio::time::sleep(AGAIN).await;
            tell.tell(Came::Again);
        })]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(over) = &mut self.over {
            over.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Stats(stats) => self.stats = Some(stats),
            Came::Retention(retention) => self.retention = Some(retention),
            Came::Copies(copies) => self.copies = Some(copies),
            Came::Update(update) => self.update = Some(update),
            Came::Logins(logins) => self.logins = Some(logins),
            // A node too old to say has nothing to say here.
            Came::Health(health) => self.health = health.ok(),
            Came::Again if self.missed() => return Act::All(self.read(ctx).into_iter().map(Act::Ask).collect()),
            Came::Again => {}
            came => return self.came(ctx, came),
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        let powers = self.powers(ctx);
        let deeds = self.deeds(ctx, &powers);
        if self.list.key(&key, deeds.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Char('[') => {
                self.range = self.range.saturating_sub(1);
                Act::Stay
            }
            KeyCode::Char(']') => {
                self.range = (self.range + 1).min(RANGES.len() - 1);
                Act::Stay
            }
            KeyCode::Enter => match deeds.get(self.list.selected) {
                Some((deed, _, _)) => self.begin(ctx, deed.clone(), &powers),
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        // The machine as the World tells it now, known by its key through a
        // rename; gone, as it was.
        if let Some(world) = &ctx.world {
            let roster = Roster::of(world, words.machines_mine(), words.machines_assisting());
            let same = |seat: &Seat| {
                seat.hub_id == self.seat.hub_id
                    && match (&seat.key, &self.seat.key) {
                        (Some(key), Some(was)) => key == was,
                        _ => seat.name == self.seat.name,
                    }
            };
            match roster.seats.into_iter().find(same) {
                Some(seat) => {
                    if let Some(last) = self.crumbs.last_mut() {
                        *last = seat.written.to_string();
                    }
                    self.seat = seat;
                }
                None => self.gone = true,
            }
        }
        let width = paint::frame(area).body.width as usize;
        let powers = self.powers(ctx);
        let mut rows = Vec::new();
        // Taken off the network, it has nothing more to tell: the note says
        // so.
        if !self.gone {
            paint::open_section(&mut rows, paint::section(words.machine_overview(), look));
            rows.extend(self.overview(ctx, width));
        }
        if !self.gone {
            let health = self.health_rows(ctx);
            if !health.is_empty() {
                paint::open_section(&mut rows, paint::section("Fastctx", look));
                rows.extend(health);
            }
            let limits = self.limit_rows(ctx, width);
            if !limits.is_empty() {
                let span = Line::from(Span::styled(words.machine_limits_span(), look.text(Role::Faint)));
                paint::open_section(&mut rows, paint::section(words.machine_limits(), look).right(span));
                rows.extend(limits);
            }
        }
        if !self.gone && matches!(&self.stats, Some(Ok(_))) {
            let range = words.machine_ranges()[self.range];
            let head = paint::section(words.machine_lines(), look)
                .right(Line::from(Span::styled(range, look.text(Role::Faint))));
            paint::open_section(&mut rows, head);
            rows.extend(self.lines(ctx));
        }
        let deeds = if self.gone { Vec::new() } else { self.deeds(ctx, &powers) };
        if !deeds.is_empty() {
            paint::open_section(&mut rows, paint::section(words.machine_manage(), look));
            let name_width = deeds.iter().map(|(_, name, _)| text::width(name)).max().unwrap_or(0).min(28) + 3;
            for (item, (deed, name, said)) in deeds.iter().enumerate() {
                let pad = " ".repeat(name_width.saturating_sub(text::width(name)).max(2));
                let grave = matches!(deed, Do::Remove);
                let name_role = if grave { Role::Wrong } else { Role::Text };
                let left = Line::from(vec![
                    Span::styled(format!("{name}{pad}"), look.text(name_role)),
                    Span::styled(said.clone(), look.text(Role::Muted)),
                ]);
                rows.push(Row::new(left).item(item));
            }
        }
        self.list.clamp(deeds.len());
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if !deeds.is_empty() {
            keys.push(("Enter", words.kit_change()));
        }
        if !self.gone && matches!(&self.stats, Some(Ok(_))) {
            keys.push(("[ ]", words.machine_key_range()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = if self.gone {
            Some(quiet(ctx, words.machine_removed(&self.seat.written.to_string())))
        } else {
            self.said.as_ref().map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) })
        };
        let state = match (self.seat.online, self.seat.here) {
            (_, true) => words.machines_here().to_string(),
            (true, false) => {
                words.machines_connected(false, self.seat.since.map(|since| words.since(since, ctx.now)).as_deref())
            }
            (false, false) => self.seat.since.map_or_else(
                || words.machines_away_plain().to_string(),
                |since| words.machines_away(&words.since(since, ctx.now)),
            ),
        };
        let mut right = if self.gone { Vec::new() } else { vec![Span::styled(state, look.text(Role::Muted))] };
        if !self.gone
            && self.seat.hold != Hold::Mine
            && let Some(owner) = &self.seat.owner
        {
            right.push(Span::styled(format!("  ·  {owner}"), look.text(Role::Faint)));
        }
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right: Line::from(right), rows, keys, note };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
        if let Some(over) = &mut self.over {
            over.draw(ctx, frame, area, &self.crumbs);
        }
    }
}
