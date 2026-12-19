//! A network's updates, as one of this computer's accounts may manage them
//! (`fastctx_types::update::ViewCall`): which versions its machines run, how
//! each machine's update stands, and, for those ticked or the one the keys
//! are on, updating them to a version, taking an arrangement back,
//! repairing, and whether they update by themselves. Its super
//! administrator also sets the version below which to remind users,
//! whether managed machines update by themselves, a version rolled out a
//! batch at a time, and versions withdrawn (`updates_acts.rs`). Beside the
//! list, the machine the keys are on.

use std::collections::BTreeSet;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::update::{Kind, MachineUpdate, Permission, Stage, View as Updates, ViewCall, ViewReply, release};
use fastctx_types::{AccountName, Call, HubName, MachineName, Reply};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::roster::natural;
use super::updates_acts::Over;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::bar::bar;
use crate::pages::{List, Sheet, field, quiet, title, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, Sub, View};
use crate::words::Words;

/// How often the view is read again while it is on the screen: updates
/// under way move.
const AGAIN: Duration = Duration::from_secs(5);

pub(super) enum Came {
    View(Result<Box<Updates>, String>),
    /// Something was done: what to say of it, or why it was not.
    Done(Result<String, String>),
    /// Machines were scheduled, repaired, or either taken back, by the act
    /// of `updates_acts.rs` asked; each one's outcome.
    Scheduled(u8, Result<Vec<fastctx_types::update::Scheduled>, String>),
    /// How machines update was set, each one's outcome.
    Ways(Vec<(MachineName, Result<(), String>)>),
}

/// What the keys may be on, in the order drawn.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Spot {
    Machine(MachineName),
    Minimum,
    ManagedAuto,
    Rollout,
    Withdrawn,
}

pub struct UpdatesPage {
    pub(super) hub: HubName,
    pub(super) account: AccountName,
    pub(super) view: Option<Result<Box<Updates>, String>>,
    pub(super) list: List,
    pub(super) ticked: BTreeSet<MachineName>,
    pub(super) over: Option<Over>,
    pub(super) said: Option<(String, bool)>,
}

/// The version a machine runs: its application's where it has one.
pub(super) fn running(machine: &MachineUpdate) -> Option<&str> {
    machine.app.as_ref().map(|app| app.version.as_str()).or(machine.kernel.as_deref())
}

/// Whether `a` is a later release than `b`.
pub(super) fn later(a: &str, b: &str) -> bool {
    release(a) > release(b)
}

/// The release line of `version`: `1.0.1` of `1.0.1-beta.8`.
fn line_of(version: &str) -> Option<String> {
    release(version).map(|version| format!("{}.{}.{}", version.major, version.minor, version.patch))
}

/// `version` without the release line every version listed shares, as
/// `beta.8` for `1.0.1-beta.8`; another line's is written whole.
fn short<'a>(version: &'a str, line: Option<&str>) -> &'a str {
    match (line, version.split_once('-')) {
        (Some(line), Some((head, rest))) if head == line => rest,
        _ => version,
    }
}

/// Why the hub stopped a rollout by itself.
fn stopped(words: &Words, stop: &fastctx_types::update::Stop) -> String {
    let trouble = fastctx_types::trouble::Trouble {
        id: 0,
        at: stop.at,
        machine: Some(stop.machine.clone()),
        kind: stop.kind,
        count: None,
        seconds: None,
        near: None,
        version: None,
        resolved: None,
    };
    words.updates_stopped_by(stop.machine.as_str(), &words.troubles_what(&trouble))
}

/// A published date as a day.
pub(super) fn day(published: &str) -> String {
    published.get(..10).unwrap_or(published).to_string()
}

/// How a machine's update stands, and the colour it is said in; versions
/// of `line` written short.
pub(super) fn standing(words: &Words, machine: &MachineUpdate, line: Option<&str>) -> (String, Role) {
    if machine.kind == Kind::Phone {
        return (words.updates_phone().into(), Role::Faint);
    }
    let going = |said: String| (said, Role::Accent);
    let short = |version: &str| short(version, line).to_string();
    match &machine.stage {
        Stage::Fetching { version, via, received, total } => {
            let percent = total.filter(|total| *total > 0).map(|total| (received * 100 / total).min(100));
            return going(format!("{}  {}", short(version), words.updates_fetching(percent, via.as_ref())));
        }
        Stage::Ready { version } => return going(words.updates_ready(&short(version))),
        Stage::WaitingIdle { version } => {
            return going(format!("{}  {}", short(version), words.updates_waiting_idle()));
        }
        Stage::WaitingApp { version } => return going(format!("{}  {}", short(version), words.updates_waiting_app())),
        Stage::WaitingSignIn { version } => {
            return going(format!("{}  {}", short(version), words.updates_waiting_sign_in()));
        }
        Stage::Installing { version } => return going(words.updates_installing(&short(version))),
        Stage::Renewing { version, .. } => return going(words.updates_renewing(&short(version))),
        Stage::Administrator { version } => {
            return going(format!("{}  {}", short(version), words.updates_administrator()));
        }
        Stage::Repairing { layer, .. } => return going(words.updates_repairing(layer)),
        Stage::Failed { version, problem } => {
            return (words.updates_failed(&short(version), words.updates_failure(&problem.reason)), Role::Wrong);
        }
        Stage::Idle | Stage::Unknown => {}
    }
    if let Some(due) = &machine.repair_due {
        return match &due.problem {
            Some(problem) => (words.updates_repair_due_blocked(words.updates_failure(&problem.reason)), Role::Wrong),
            None => (words.updates_repair_due(due.by.as_str()), Role::Caution),
        };
    }
    if let Some(repair) = &machine.repair
        && repair.finished.is_some()
        && !repair.success
    {
        return (words.updates_repair_failed().into(), Role::Wrong);
    }
    if let Some(due) = &machine.due {
        return match &due.problem {
            Some(problem) => {
                (words.updates_due_blocked(&short(&due.version), words.updates_failure(&problem.reason)), Role::Wrong)
            }
            None => (words.updates_due(&short(&due.version), due.by.as_str()), Role::Caution),
        };
    }
    if running(machine).is_none() {
        return (words.updates_unknown().into(), Role::Faint);
    }
    match &machine.offer {
        Some(offer) => (words.updates_behind(&short(&offer.version)), Role::Text),
        None => (words.updates_newest().into(), Role::Faint),
    }
}

impl UpdatesPage {
    pub fn new(hub: HubName, account: AccountName) -> Self {
        Self { hub, account, view: None, list: List::default(), ticked: BTreeSet::new(), over: None, said: None }
    }

    pub(super) fn read(&self) -> Ask {
        let (hub, account) = (self.hub.clone(), self.account.clone());
        Ask::new(move |world| async move {
            let call = Call::NetworkUpdates { hub, account, request: ViewCall::View };
            Came::View(match world.call(call).await {
                Ok((Reply::NetworkUpdates(ViewReply::View { view }), _)) => Ok(view),
                Ok((other, _)) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            })
        })
    }

    /// The machines in the order drawn: the account's own first, then by
    /// owner, group and name.
    pub(super) fn machines(&self) -> Vec<&MachineUpdate> {
        let Some(Ok(view)) = &self.view else { return Vec::new() };
        let mut machines: Vec<&MachineUpdate> = view.machines.iter().collect();
        machines.sort_by(|a, b| {
            (a.owner != self.account)
                .cmp(&(b.owner != self.account))
                .then_with(|| a.owner.cmp(&b.owner))
                .then_with(|| a.group.cmp(&b.group))
                .then_with(|| natural(a.machine.as_str(), b.machine.as_str()))
        });
        machines
    }

    /// What the keys may be on, in the order drawn.
    pub(super) fn spots(&self) -> Vec<Spot> {
        let mut spots: Vec<Spot> =
            self.machines().iter().map(|machine| Spot::Machine(machine.machine.clone())).collect();
        if let Some(Ok(view)) = &self.view
            && view.policy.is_some()
        {
            spots.extend([Spot::Minimum, Spot::ManagedAuto]);
            if view.rollouts {
                spots.extend([Spot::Rollout, Spot::Withdrawn]);
            }
        }
        spots
    }

    /// The machines an act is for: those ticked, else the one the keys are
    /// on.
    pub(super) fn chosen(&self) -> Vec<&MachineUpdate> {
        let machines = self.machines();
        if !self.ticked.is_empty() {
            return machines.into_iter().filter(|machine| self.ticked.contains(&machine.machine)).collect();
        }
        match self.spots().get(self.list.selected) {
            Some(Spot::Machine(name)) => machines.into_iter().filter(|machine| machine.machine == *name).collect(),
            _ => Vec::new(),
        }
    }

    /// Which versions run, newest first, and on how many machines.
    fn spread(&self, ctx: &Ctx, view: &Updates, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut counts: Vec<(String, usize)> = Vec::new();
        for machine in &view.machines {
            let Some(version) = running(machine) else { continue };
            match counts.iter_mut().find(|(known, _)| known == version) {
                Some((_, count)) => *count += 1,
                None => counts.push((version.to_string(), 1)),
            }
        }
        counts.sort_by(|a, b| release(&b.0).cmp(&release(&a.0)).then_with(|| b.0.cmp(&a.0)));
        let total = view.machines.len().max(1);
        let policy = view.policy.as_ref();
        let cells = width.saturating_sub(40).clamp(6, 20);
        let mut rows = Vec::new();
        for (version, count) in counts {
            let mut spans = vec![Span::styled(format!("{version:<22}"), look.text(Role::Text))];
            spans.extend(bar(ctx, count as f64 / total as f64, cells));
            spans.push(Span::styled(format!("  {}", words.updates_on(count)), look.text(Role::Muted)));
            let mut marks = Vec::new();
            if policy.and_then(|policy| policy.minimum.as_deref()) == Some(version.as_str()) {
                marks.push(words.updates_minimum_mark().to_string());
            }
            if let Some(rollout) =
                policy.and_then(|policy| policy.rollout.as_ref()).filter(|rollout| rollout.version == version)
            {
                marks.push(words.updates_rollout_mark(rollout.share));
            }
            if policy.is_some_and(|policy| policy.withdrawn.contains(&version)) {
                marks.push(words.updates_withdrawn().to_string());
            }
            if !marks.is_empty() {
                spans.push(Span::styled(format!("  {}", marks.join(" · ")), look.text(Role::Caution)));
            }
            rows.push(Row::new(Line::from(spans)));
        }
        rows
    }

    /// The network's own choices, a line each, for its super administrator.
    fn policy_rows(&self, ctx: &Ctx, view: &Updates, first: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let Some(policy) = &view.policy else { return Vec::new() };
        let mut rows = Vec::new();
        let line = |name: &str, said: String, role: Role| {
            Line::from(vec![
                Span::styled(
                    format!("{name}{}", " ".repeat(22usize.saturating_sub(text::width(name)).max(2))),
                    look.text(Role::Text),
                ),
                Span::styled(said, look.text(role)),
            ])
        };
        if let Some(floor) = &view.minimum_client {
            rows.push(Row::new(line(words.connection_minimum(), floor.clone(), Role::Muted)));
        }
        let minimum = policy.minimum.clone().unwrap_or_else(|| words.updates_no_minimum().into());
        rows.push(Row::new(line(words.updates_minimum(), minimum, Role::Muted)).item(first));
        let managed = if policy.managed_auto { words.kit_on() } else { words.kit_off() };
        rows.push(Row::new(line(words.updates_managed_auto(), managed.into(), Role::Muted)).item(first + 1));
        if view.rollouts {
            let (said, role) = match &policy.rollout {
                Some(rollout) => (
                    words.updates_rollout_said(
                        &rollout.version,
                        rollout.share,
                        rollout.first.len(),
                        rollout.paused,
                        rollout.stopped.is_some(),
                    ),
                    if rollout.stopped.is_some() { Role::Wrong } else { Role::Muted },
                ),
                None => (words.updates_no_rollout().into(), Role::Muted),
            };
            rows.push(Row::new(line(words.updates_rollout(), said, role)).item(first + 2));
            if let Some(stop) = policy.rollout.as_ref().and_then(|rollout| rollout.stopped.as_ref()) {
                let said = stopped(words, stop);
                rows.push(Row::new(Line::from(Span::styled(said, look.text(Role::Wrong)))));
            }
            let withdrawn: Vec<&str> = policy.withdrawn.iter().map(String::as_str).collect();
            let said =
                if withdrawn.is_empty() { words.updates_none().to_string() } else { withdrawn.join(words.listed()) };
            rows.push(Row::new(line(words.updates_withdraw_menu(), said, Role::Muted)).item(first + 3));
        }
        rows
    }

    /// One of the network's own choices, in full.
    fn about_policy(&self, ctx: &Ctx, spot: &Spot, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let Some(Ok(view)) = &self.view else { return Vec::new() };
        let Some(policy) = &view.policy else { return Vec::new() };
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let quiet_rows = |said: &str| -> Vec<Row> {
            text::wrap_plain(said, look.text(Role::Muted), width).into_iter().map(Row::new).collect()
        };
        let mut rows = Vec::new();
        match spot {
            Spot::Minimum => {
                rows.push(Row::new(Line::from(title(ctx, words.updates_minimum()))));
                rows.push(Row::blank());
                let minimum = policy.minimum.clone().unwrap_or_else(|| words.updates_no_minimum().into());
                rows.push(Row::new(Line::from(plain(minimum))));
            }
            Spot::ManagedAuto => {
                rows.push(Row::new(Line::from(title(ctx, words.updates_managed_auto()))));
                rows.push(Row::blank());
                let said = if policy.managed_auto { words.kit_on() } else { words.kit_off() };
                rows.push(Row::new(Line::from(plain(said.into()))));
            }
            Spot::Rollout => {
                rows.push(Row::new(Line::from(title(ctx, words.updates_rollout()))));
                rows.push(Row::blank());
                match &policy.rollout {
                    None => rows.push(Row::new(Line::from(plain(words.updates_no_rollout().into())))),
                    Some(rollout) => {
                        rows.push(field(ctx, words.updates_rollout_version(), plain(rollout.version.clone())));
                        let first: Vec<String> = view.rollout_first.iter().map(ToString::to_string).collect();
                        if !first.is_empty() {
                            for (at, line) in text::wrap_plain(
                                &first.join(words.listed()),
                                look.text(Role::Text),
                                width.saturating_sub(11),
                            )
                            .into_iter()
                            .enumerate()
                            {
                                rows.push(field(
                                    ctx,
                                    if at == 0 { words.updates_rollout_first() } else { "" },
                                    line.spans,
                                ));
                            }
                        }
                        rows.push(field(ctx, words.updates_rollout_share(), plain(format!("{}%", rollout.share))));
                        if rollout.paused && rollout.stopped.is_none() {
                            rows.push(Row::new(Line::from(Span::styled(
                                words.updates_rollout_paused(),
                                look.text(Role::Caution),
                            ))));
                        }
                        if let Some(stop) = &rollout.stopped {
                            rows.push(Row::blank());
                            let said = stopped(words, stop);
                            rows.extend(
                                text::wrap_plain(&said, look.text(Role::Wrong), width).into_iter().map(Row::new),
                            );
                        }
                    }
                }
            }
            Spot::Withdrawn => {
                rows.push(Row::new(Line::from(title(ctx, words.updates_withdraw_menu()))));
                rows.push(Row::blank());
                if policy.withdrawn.is_empty() {
                    rows.push(Row::new(Line::from(plain(words.updates_none().into()))));
                } else {
                    for version in &policy.withdrawn {
                        rows.push(Row::new(Line::from(plain(version.clone()))));
                    }
                }
                rows.push(Row::blank());
                rows.extend(quiet_rows(words.updates_withdraw_what()));
            }
            Spot::Machine(_) => {}
        }
        rows
    }

    /// The machine the keys are on, in full.
    fn about(&self, ctx: &Ctx, machine: &MachineUpdate) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let plain = |said: String| vec![Span::styled(said, look.text(Role::Text))];
        let mut rows = Vec::new();
        let online = if machine.online {
            words.machines_connected(false, None)
        } else {
            words.machines_away_plain().to_string()
        };
        rows.push(
            Row::new(Line::from(title(ctx, machine.machine.to_string())))
                .right(Line::from(Span::styled(online, look.text(Role::Faint)))),
        );
        rows.push(Row::blank());
        rows.push(field(ctx, words.updates_owner(), plain(machine.owner.to_string())));
        if let Some(group) = &machine.group {
            rows.push(field(ctx, words.machines_group(), plain(group.clone())));
        }
        let mut runs = running(machine).map(ToString::to_string).unwrap_or_else(|| words.updates_unknown().into());
        if let (Some(app), Some(kernel)) = (&machine.app, &machine.kernel)
            && app.version != *kernel
        {
            runs = format!("{runs} · {kernel}");
        }
        rows.push(field(ctx, words.updates_runs(), plain(runs)));
        let (said, role) = standing(words, machine, None);
        for (at, line) in text::wrap_plain(&said, look.text(role), 40).into_iter().enumerate() {
            let name = if at == 0 { words.updates_state() } else { "" };
            rows.push(field(ctx, name, line.spans));
        }
        let way = match machine.auto {
            Some(auto) => words.machine_update_mode(auto).to_string(),
            None => words.updates_unknown().to_string(),
        };
        rows.push(field(ctx, words.updates_way(), plain(way)));
        if machine.relays == Some(true) {
            rows.push(field(ctx, "", plain(words.updates_relays().into())));
        }
        if machine.kind != Kind::Phone {
            rows.push(field(ctx, words.updates_github(), plain(words.updates_github_said(machine.github).into())));
        }
        rows.push(Row::blank());
        let acts: [(&str, Option<&Permission>); 5] = [
            (words.updates_update_to(), Some(&machine.actions.schedule)),
            (words.updates_ways(), Some(&machine.actions.settings)),
            (words.updates_cancel(), Some(&machine.actions.cancel)),
            (words.updates_repair(), machine.actions.repair.as_ref()),
            (words.updates_cancel_repair(), machine.actions.repair.as_ref()),
        ];
        for (at, (name, permission)) in acts.iter().enumerate() {
            let Some(permission) = permission else { continue };
            // Taking back is said only where there is something to take back.
            if (at == 2 && machine.due.is_none()) || (at == 4 && machine.repair_due.is_none()) {
                continue;
            }
            let said = match (&permission.allowed, &permission.reason) {
                (true, _) => Span::styled(words.updates_yes(), look.text(Role::Alive)),
                (false, Some(reason)) => Span::styled(words.updates_reason(reason), look.text(Role::Faint)),
                (false, None) => Span::styled(
                    words.updates_reason(&fastctx_types::update::ActionReason::Other),
                    look.text(Role::Faint),
                ),
            };
            rows.push(field(
                ctx,
                if at == 0 { words.updates_can() } else { "" },
                vec![Span::styled(format!("{name}  "), look.text(Role::Muted)), said],
            ));
        }
        rows
    }
}

impl View for UpdatesPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top {
            return Vec::new();
        }
        let (hub, account) = (self.hub.clone(), self.account.clone());
        vec![Sub::new(format!("updates:{hub}:{account}"), move |world, tell| async move {
            loop {
                tokio::time::sleep(AGAIN).await;
                let call = Call::NetworkUpdates { hub: hub.clone(), account: account.clone(), request: ViewCall::View };
                let came = Came::View(match world.call(call).await {
                    Ok((Reply::NetworkUpdates(ViewReply::View { view }), _)) => Ok(view),
                    Ok((other, _)) => Err(format!("{other:?}")),
                    Err(error) => Err(error.to_string()),
                });
                if !tell.tell(came) {
                    return;
                }
            }
        })]
    }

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
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::View(view) => {
                // A failed reading leaves what was read standing.
                if view.is_ok() || !matches!(self.view, Some(Ok(_))) {
                    self.view = Some(view);
                }
                let names: BTreeSet<MachineName> =
                    self.machines().iter().map(|machine| machine.machine.clone()).collect();
                self.ticked.retain(|name| names.contains(name));
                Act::Stay
            }
            came => self.done(ctx, came),
        }
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        let spots = self.spots();
        if self.list.key(&key, spots.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc if !self.ticked.is_empty() => {
                self.ticked.clear();
                Act::Stay
            }
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Char(' ') => {
                if let Some(Spot::Machine(name)) = spots.get(self.list.selected) {
                    if !self.ticked.remove(name) {
                        self.ticked.insert(name.clone());
                    }
                    self.list.selected = (self.list.selected + 1).min(spots.len().saturating_sub(1));
                }
                Act::Stay
            }
            KeyCode::Char('a') => {
                let all: BTreeSet<MachineName> =
                    self.machines().iter().map(|machine| machine.machine.clone()).collect();
                self.ticked = if self.ticked == all { BTreeSet::new() } else { all };
                Act::Stay
            }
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
        let width = crate::pages::width_beside(area);
        let mut rows = Vec::new();
        let spots = self.spots();
        self.list.clamp(spots.len());
        match &self.view {
            None => rows.push(Row::new(quiet(ctx, words.machines_reading()))),
            Some(Err(why)) if why.contains("unknown variant") || why.contains("network_updates") => {
                rows.push(Row::new(quiet(ctx, words.updates_hub_old())))
            }
            Some(Err(why)) => rows.push(Row::new(wrong(ctx, words.updates_unread(&text::first_line(why))))),
            Some(Ok(view)) => {
                let view = view.clone();
                paint::open_section(&mut rows, paint::section(words.updates_versions(), look));
                rows.extend(self.spread(ctx, &view, width));
                let head = paint::section(words.updates_machines(), look);
                let head = if self.ticked.is_empty() {
                    head
                } else {
                    head.right(Line::from(Span::styled(
                        words.updates_chosen(self.ticked.len()),
                        look.text(Role::Accent),
                    )))
                };
                paint::open_section(&mut rows, head);
                let machines = self.machines();
                let ticking = !self.ticked.is_empty();
                // The release line all versions share, so each is written short.
                let lines: BTreeSet<Option<String>> =
                    machines.iter().filter_map(|machine| running(machine)).map(line_of).collect();
                let line = if lines.len() == 1 { lines.into_iter().next().flatten() } else { None };
                let versions: Vec<&str> = machines
                    .iter()
                    .map(|machine| running(machine).map_or("", |version| short(version, line.as_deref())))
                    .collect();
                let version_width = versions.iter().map(|version| text::width(version)).max().unwrap_or(0) + 2;
                let name_width = machines
                    .iter()
                    .map(|machine| text::width(machine.machine.as_str()))
                    .max()
                    .unwrap_or(0)
                    .clamp(8, 22)
                    + 2;
                for (item, machine) in machines.iter().enumerate() {
                    let ticked = self.ticked.contains(&machine.machine);
                    let mark = if ticking { if ticked { "• " } else { "◦ " } } else { "" };
                    let name_role = if machine.online { Role::Text } else { Role::Faint };
                    let (said, role) = standing(words, machine, line.as_deref());
                    let version = versions[item];
                    let room = width.saturating_sub(name_width + version_width + text::width(mark) + 6);
                    let mut spans = vec![
                        Span::styled(mark.to_string(), look.text(if ticked { Role::Accent } else { Role::Faint })),
                        Span::styled(
                            format!(
                                "{}{}",
                                machine.machine,
                                " ".repeat(name_width.saturating_sub(text::width(machine.machine.as_str())))
                            ),
                            look.text(name_role),
                        ),
                        Span::styled(
                            format!("{version}{}", " ".repeat(version_width.saturating_sub(text::width(version)))),
                            look.text(Role::Muted),
                        ),
                    ];
                    spans.push(Span::styled(text::fit(&said, room.max(8)), look.text(role)));
                    let right = if machine.auto == Some(true) { words.updates_auto() } else { "" };
                    rows.push(
                        Row::new(Line::from(spans))
                            .right(Line::from(Span::styled(right, look.text(Role::Faint))))
                            .item(item),
                    );
                }
                if view.policy.is_some() {
                    paint::open_section(&mut rows, paint::section(words.updates_policy(), look));
                    rows.extend(self.policy_rows(ctx, &view, machines.len()));
                }
            }
        }
        let beside = match (spots.get(self.list.selected), crate::pages::sheet_width(area)) {
            (Some(Spot::Machine(name)), Some(_)) => self
                .machines()
                .into_iter()
                .find(|machine| machine.machine == *name)
                .map(|machine| self.about(ctx, machine))
                .unwrap_or_default(),
            (Some(spot), Some(width)) => self.about_policy(ctx, spot, width),
            _ => Vec::new(),
        };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if !spots.is_empty() {
            keys.push(("Enter", words.updates_key_acts()));
        }
        if matches!(spots.get(self.list.selected), Some(Spot::Machine(_))) {
            keys.push(("Space", words.updates_key_tick()));
            keys.push(("a", words.updates_key_all()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = Line::from(Span::styled(format!("{} · {}", self.hub, self.account), look.text(Role::Faint)));
        let crumbs = vec![words.machines().to_string(), words.updates_title().to_string()];
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        crate::pages::sheet_beside(ctx, frame, area, &page, &mut self.list, &beside);
        if let Some(over) = &mut self.over {
            over.draw(ctx, frame, area);
        }
    }
}
