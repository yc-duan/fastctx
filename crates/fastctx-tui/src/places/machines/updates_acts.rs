//! What is done from a network's updates (`updates.rs`): to the machines
//! ticked, or the one the keys are on, updating to a version, taking an
//! arrangement back, repairing, taking a repair back, and how they update;
//! for the network's super administrator, the version it requires at
//! least, whether managed machines update by themselves, a staged rollout,
//! and withdrawing a version or taking that back.

use crossterm::event::KeyEvent;
use fastctx_types::access::Written;
use fastctx_types::update::{MachineUpdate, Scheduled, UpdateCall, ViewCall, ViewReply};
use fastctx_types::{Call, MachineName, Reply};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::updates::{Came, Spot, UpdatesPage, later, running};
use crate::app::{Act, Ctx};
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::view::Ask;

/// The acts on machines, by the order they are offered.
const UPDATE_TO: u8 = 0;
const CANCEL: u8 = 1;
const REPAIR: u8 = 2;
const CANCEL_REPAIR: u8 = 3;
const WAYS: u8 = 4;

/// The acts on a rollout.
const CHANGE: u8 = 0;
const PAUSE: u8 = 1;
const END: u8 = 2;

pub(super) enum Over {
    Acts(Menu<u8>),
    Versions(Menu<String>),
    Ways(Menu<bool>),
    Minimum(Menu<Option<String>>),
    Managed(Menu<bool>),
    Rollout(Menu<u8>),
    RolloutForm(Form),
    /// A version withdrawn now, or not.
    Withdrawn(Menu<(String, bool)>),
    Sure(String, Confirm),
}

impl Over {
    pub(super) fn typing(&self) -> bool {
        matches!(self, Over::RolloutForm(_))
    }

    pub(super) fn paste(&mut self, pasted: &str) {
        if let Over::RolloutForm(form) = self {
            form.paste(pasted);
        }
    }

    pub(super) fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        match self {
            Over::Acts(menu) | Over::Rollout(menu) => menu.draw(ctx, frame, area),
            Over::Versions(menu) => menu.draw(ctx, frame, area),
            Over::Ways(menu) | Over::Managed(menu) => menu.draw(ctx, frame, area),
            Over::Minimum(menu) => menu.draw(ctx, frame, area),
            Over::Withdrawn(menu) => menu.draw(ctx, frame, area),
            Over::RolloutForm(form) => form.draw_panel(ctx, frame, area, None),
            Over::Sure(_, confirm) => confirm.draw(ctx, frame, area),
        }
    }
}

/// The machines of `chosen` an act is allowed on.
fn allowed<'a>(chosen: &[&'a MachineUpdate], act: u8) -> Vec<&'a MachineUpdate> {
    chosen
        .iter()
        .copied()
        .filter(|machine| match act {
            UPDATE_TO => machine.actions.schedule.allowed,
            CANCEL => machine.actions.cancel.allowed && machine.due.is_some(),
            REPAIR => machine.actions.repair.as_ref().is_some_and(|repair| repair.allowed),
            CANCEL_REPAIR => {
                machine.actions.repair.as_ref().is_some_and(|repair| repair.allowed) && machine.repair_due.is_some()
            }
            _ => machine.actions.settings.allowed,
        })
        .collect()
}

fn names(machines: &[&MachineUpdate]) -> Vec<MachineName> {
    machines.iter().map(|machine| machine.machine.clone()).collect()
}

impl UpdatesPage {
    /// The versions known, newest first: the hub's list, or the releases
    /// where an older hub lists none.
    fn versions(&self) -> Vec<(String, Option<String>)> {
        let Some(Ok(view)) = &self.view else { return Vec::new() };
        let mut versions: Vec<(String, Option<String>)> = if view.versions.is_empty() {
            view.releases.iter().map(|manifest| (manifest.version.clone(), manifest.pub_date.clone())).collect()
        } else {
            view.versions.iter().map(|choice| (choice.version.clone(), choice.published.clone())).collect()
        };
        versions.sort_by(|a, b| fastctx_types::update::release(&b.0).cmp(&fastctx_types::update::release(&a.0)));
        versions.dedup_by(|a, b| a.0 == b.0);
        versions
    }

    fn withdrawn(&self, version: &str) -> bool {
        matches!(&self.view, Some(Ok(view)) if view.policy.as_ref().is_some_and(|policy| policy.withdrawn.contains(version)))
    }

    /// Begins what Enter on `spot` does.
    pub(super) fn begin(&mut self, ctx: &Ctx, spot: Spot) -> Act {
        let words = &ctx.words;
        let Some(Ok(view)) = &self.view else { return Act::Stay };
        let policy = view.policy.clone();
        match spot {
            Spot::Machine(_) => {
                let chosen = self.chosen();
                if chosen.is_empty() {
                    return Act::Stay;
                }
                let offered = [
                    (UPDATE_TO, words.updates_update_to()),
                    (CANCEL, words.updates_cancel()),
                    (REPAIR, words.updates_repair()),
                    (CANCEL_REPAIR, words.updates_cancel_repair()),
                    (WAYS, words.updates_ways()),
                ];
                let items = offered
                    .into_iter()
                    .filter(|(act, _)| match *act {
                        REPAIR | CANCEL_REPAIR => view.repair_supported,
                        _ => true,
                    })
                    .map(|(act, name)| {
                        let may = allowed(&chosen, act).len();
                        let item = Item::new(name, act);
                        if may == 0 {
                            item.off(Some(words.updates_none_may().into()))
                        } else if chosen.len() > 1 {
                            item.about(words.updates_of_them(may))
                        } else {
                            item
                        }
                    })
                    .collect();
                let title =
                    if chosen.len() == 1 { chosen[0].machine.to_string() } else { words.updates_chosen(chosen.len()) };
                self.over = Some(Over::Acts(Menu::new(title, items)));
            }
            Spot::Minimum => {
                let Some(policy) = policy else { return Act::Stay };
                let mut items = vec![Item::new(words.updates_no_minimum(), None)];
                items.extend(self.versions().into_iter().map(|(version, day)| {
                    let item = Item::new(version.clone(), Some(version));
                    if let Some(day) = day { item.about(super::updates::day(&day)) } else { item }
                }));
                let current = policy.minimum.clone();
                let menu = Menu::new(words.updates_minimum(), items).on(|value| *value == current);
                self.over = Some(Over::Minimum(menu));
            }
            Spot::ManagedAuto => {
                let Some(policy) = policy else { return Act::Stay };
                let items = vec![Item::new(words.kit_on(), true), Item::new(words.kit_off(), false)];
                let menu = Menu::new(words.updates_managed_auto(), items).on(|on| *on == policy.managed_auto);
                self.over = Some(Over::Managed(menu));
            }
            Spot::Rollout => {
                let Some(policy) = policy else { return Act::Stay };
                match &policy.rollout {
                    Some(rollout) => {
                        let pause = if rollout.paused || rollout.stopped.is_some() {
                            words.updates_rollout_resume()
                        } else {
                            words.updates_rollout_pause()
                        };
                        let items = vec![
                            Item::new(words.updates_rollout_change(), CHANGE),
                            Item::new(pause, PAUSE),
                            Item::new(words.updates_rollout_end(), END).grave(),
                        ];
                        self.over = Some(Over::Rollout(Menu::new(words.updates_rollout(), items)));
                    }
                    None => self.rollout_form(ctx),
                }
            }
            Spot::Withdrawn => {
                let items = self
                    .versions()
                    .into_iter()
                    .map(|(version, day)| {
                        let withdrawn = self.withdrawn(&version);
                        let name =
                            if withdrawn { words.updates_restore(&version) } else { words.updates_withdraw(&version) };
                        let item = Item::new(name, (version, withdrawn));
                        match (withdrawn, day) {
                            (true, _) => item.about(words.updates_withdrawn()),
                            (false, Some(day)) => item.about(super::updates::day(&day)),
                            (false, None) => item,
                        }
                    })
                    .collect();
                self.over = Some(Over::Withdrawn(Menu::new(words.updates_withdraw_menu(), items)));
            }
        }
        Act::Stay
    }

    /// The form that starts a rollout or changes the one going.
    fn rollout_form(&mut self, ctx: &Ctx) {
        let words = &ctx.words;
        let Some(Ok(view)) = &self.view else { return };
        let rollout = view.policy.as_ref().and_then(|policy| policy.rollout.clone());
        let options: Vec<(String, String)> = self
            .versions()
            .into_iter()
            .filter(|(version, _)| !self.withdrawn(version))
            .map(|(version, _)| (version.clone(), version))
            .collect();
        if options.is_empty() {
            return;
        }
        let current = rollout.as_ref().map(|rollout| rollout.version.clone()).unwrap_or_else(|| options[0].1.clone());
        let share = rollout.as_ref().map_or(0, |rollout| rollout.share).to_string();
        let first: Vec<(String, String, bool)> = self
            .machines()
            .iter()
            .map(|machine| {
                let on = view.rollout_first.contains(&machine.machine);
                (machine.machine.to_string(), machine.machine.to_string(), on)
            })
            .collect();
        let mut fields = vec![
            Field::choice("version", words.updates_rollout_version(), options, &current),
            Field::text("share", words.updates_rollout_share(), &share)
                .hint(words.updates_rollout_share_hint())
                .needed(),
        ];
        if !first.is_empty() {
            fields.push(Field::ticks("first", words.updates_rollout_first(), first));
        }
        let go = if rollout.is_some() { words.kit_save() } else { words.updates_rollout_start() };
        self.over = Some(Over::RolloutForm(Form::new(words.updates_rollout(), go, fields)));
    }

    /// Asks the hub `request` as the account chosen; `said` once it is done,
    /// or for an act on machines, what came of each.
    fn network(&self, request: ViewCall, said: String) -> Act {
        let (hub, account) = (self.hub.clone(), self.account.clone());
        let act = match &request {
            ViewCall::Schedule { version: None, .. } => CANCEL,
            ViewCall::Repair { .. } => REPAIR,
            ViewCall::CancelRepair { .. } => CANCEL_REPAIR,
            _ => UPDATE_TO,
        };
        Act::Ask(Ask::new(move |world| async move {
            let call = Call::NetworkUpdates { hub, account, request };
            match world.call(call).await {
                Ok((Reply::NetworkUpdates(ViewReply::Scheduled { results }), _)) => Came::Scheduled(act, Ok(results)),
                Ok((Reply::NetworkUpdates(_), _)) => Came::Done(Ok(said)),
                Ok((other, _)) => Came::Done(Err(format!("{other:?}"))),
                Err(error) => Came::Done(Err(error.to_string())),
            }
        }))
    }

    /// Sets how each of `machines` takes new versions.
    fn ways(&self, machines: Vec<MachineName>, auto: bool) -> Act {
        Act::Ask(Ask::new(move |world| async move {
            let mut outcomes = Vec::new();
            for machine in machines {
                let update = UpdateCall::Preferences { auto: Some(auto), relays: None };
                let call = Call::MachineUpdates { machine: Written::from(&machine), update };
                let outcome = match world.call(call).await {
                    Ok((Reply::Update(_) | Reply::Done, _)) => Ok(()),
                    Ok((other, _)) => Err(format!("{other:?}")),
                    Err(error) => Err(error.to_string()),
                };
                outcomes.push((machine, outcome));
            }
            Came::Ways(outcomes)
        }))
    }

    pub(super) fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let Some(over) = &mut self.over else { return Act::Stay };
        let policy = match &self.view {
            Some(Ok(view)) => view.policy.clone(),
            _ => None,
        };
        match over {
            Over::Acts(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(act) => {
                    let (may, oldest) = {
                        let chosen = self.chosen();
                        let may = allowed(&chosen, act);
                        let oldest = may
                            .iter()
                            .filter_map(|machine| running(machine))
                            .min_by(|a, b| fastctx_types::update::release(a).cmp(&fastctx_types::update::release(b)))
                            .map(ToString::to_string);
                        (names(&may), oldest)
                    };
                    match act {
                        UPDATE_TO => {
                            let items = self
                                .versions()
                                .into_iter()
                                .map(|(version, day)| {
                                    let item = Item::new(version.clone(), version.clone());
                                    let item =
                                        if let Some(day) = day { item.about(super::updates::day(&day)) } else { item };
                                    if self.withdrawn(&version) {
                                        item.off(Some(words.updates_withdrawn().into()))
                                    } else if oldest.as_deref().is_some_and(|oldest| !later(&version, oldest)) {
                                        item.off(Some(words.updates_not_newer().into()))
                                    } else {
                                        item
                                    }
                                })
                                .collect();
                            self.over = Some(Over::Versions(Menu::new(words.updates_update_to(), items)));
                            Act::Stay
                        }
                        WAYS => {
                            let items = vec![
                                Item::new(words.machine_update_mode(true), true),
                                Item::new(words.machine_update_mode(false), false),
                            ];
                            self.over = Some(Over::Ways(Menu::new(words.updates_ways(), items)));
                            Act::Stay
                        }
                        CANCEL => {
                            self.over = None;
                            self.network(ViewCall::Schedule { machines: may, version: None }, String::new())
                        }
                        REPAIR => {
                            self.over = None;
                            self.network(ViewCall::Repair { machines: may, version: None }, String::new())
                        }
                        _ => {
                            self.over = None;
                            self.network(ViewCall::CancelRepair { machines: may }, String::new())
                        }
                    }
                }
            },
            Over::Versions(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(version) => {
                    self.over = None;
                    let machines = names(&allowed(&self.chosen(), UPDATE_TO));
                    self.network(ViewCall::Schedule { machines, version: Some(version) }, String::new())
                }
            },
            Over::Ways(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(auto) => {
                    self.over = None;
                    let machines = names(&allowed(&self.chosen(), WAYS));
                    self.ways(machines, auto)
                }
            },
            Over::Minimum(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(minimum) => {
                    self.over = None;
                    let Some(policy) = policy else { return Act::Stay };
                    let request = ViewCall::Policy { minimum, managed_auto: policy.managed_auto };
                    self.network(request, words.machine_changed().into())
                }
            },
            Over::Managed(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(managed_auto) => {
                    self.over = None;
                    let Some(policy) = policy else { return Act::Stay };
                    let request = ViewCall::Policy { minimum: policy.minimum.clone(), managed_auto };
                    self.network(request, words.machine_changed().into())
                }
            },
            Over::Rollout(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took(CHANGE) => {
                    self.rollout_form(ctx);
                    Act::Stay
                }
                Chose::Took(PAUSE) => {
                    self.over = None;
                    let Some(rollout) = policy.and_then(|policy| policy.rollout) else { return Act::Stay };
                    let paused = !(rollout.paused || rollout.stopped.is_some());
                    self.network(ViewCall::Pause { paused }, words.machine_changed().into())
                }
                Chose::Took(_) => {
                    self.over = None;
                    let request = ViewCall::Rollout { version: None, first: Vec::new(), share: 0 };
                    self.network(request, words.machine_changed().into())
                }
            },
            Over::RolloutForm(form) => match form.key(ctx, key) {
                Formed::Nothing => Act::Stay,
                Formed::Left => {
                    self.over = None;
                    Act::Stay
                }
                Formed::Send => {
                    let share = match form.text("share").parse::<u8>() {
                        Ok(share) if share <= 100 => share,
                        _ => {
                            form.wrong("share", words.updates_share_rule());
                            return Act::Stay;
                        }
                    };
                    let version = form.text("version");
                    let first =
                        form.ticked("first").into_iter().filter_map(|name| MachineName::try_from(name).ok()).collect();
                    form.working(ctx);
                    let request = ViewCall::Rollout { version: Some(version), first, share };
                    self.network(request, words.machine_changed().into())
                }
            },
            Over::Withdrawn(menu) => match menu.key(key) {
                Chose::Nothing => Act::Stay,
                Chose::Left => {
                    self.over = None;
                    Act::Stay
                }
                Chose::Took((version, true)) => {
                    self.over = None;
                    self.network(ViewCall::Withdraw { version, withdrawn: false }, words.machine_changed().into())
                }
                Chose::Took((version, false)) => {
                    let confirm = Confirm::new(
                        words.updates_withdraw_title(&version),
                        words.updates_withdraw_what(),
                        words.updates_withdraw_go(),
                    )
                    .grave();
                    self.over = Some(Over::Sure(version, confirm));
                    Act::Stay
                }
            },
            Over::Sure(version, confirm) => match confirm.key(key) {
                Answer::Nothing => Act::Stay,
                Answer::Left => {
                    self.over = None;
                    Act::Stay
                }
                Answer::Go => {
                    confirm.working();
                    let version = version.clone();
                    self.network(ViewCall::Withdraw { version, withdrawn: true }, words.machine_changed().into())
                }
            },
        }
    }

    /// What came of something done; the view is read again after anything
    /// that went through.
    pub(super) fn done(&mut self, ctx: &Ctx, came: Came) -> Act {
        let words = &ctx.words;
        let said = match came {
            Came::Done(Ok(said)) => Ok(said),
            Came::Done(Err(why)) | Came::Scheduled(_, Err(why)) => Err(why),
            Came::Scheduled(act, Ok(results)) => Ok(scheduled(ctx, act, &results)),
            Came::Ways(outcomes) => {
                let done = outcomes.iter().filter(|(_, outcome)| outcome.is_ok()).count();
                let failed: Vec<String> = outcomes
                    .iter()
                    .filter_map(|(machine, outcome)| {
                        outcome.as_ref().err().map(|why| format!("{machine}：{}", crate::text::first_line(why)))
                    })
                    .collect();
                Ok(words.updates_set_ways(done, &failed))
            }
            Came::View(_) => return Act::Stay,
        };
        match said {
            Ok(said) => {
                self.over = None;
                self.said = Some((said, false));
                Act::Ask(self.read())
            }
            Err(why) => {
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(Over::RolloutForm(form)) => form.failed(why),
                    Some(Over::Sure(_, confirm)) => confirm.failed(why),
                    _ => self.said = Some((why, true)),
                }
                Act::Stay
            }
        }
    }
}

/// What came of scheduling: how many went through, and why each other did
/// not.
fn scheduled(ctx: &Ctx, act: u8, results: &[Scheduled]) -> String {
    let words = &ctx.words;
    let done = results.iter().filter(|result| result.done).count();
    let failed: Vec<String> = results
        .iter()
        .filter(|result| !result.done)
        .map(|result| {
            let why = result
                .why
                .clone()
                .or_else(|| result.reason.as_ref().map(|reason| words.updates_reason(reason).to_string()))
                .unwrap_or_default();
            format!("{}：{why}", result.machine)
        })
        .collect();
    words.updates_scheduled(act, done, &failed)
}
