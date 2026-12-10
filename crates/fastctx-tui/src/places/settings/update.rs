//! This computer's own Fastctx (the settings' 更新): the version it runs and
//! on which line, looking for new releases, updating its World program to
//! one as `fastctx update` does with how far it has come, whether it
//! updates by itself and passes packages to the network, and asking for a
//! repair. Where an application here carries the program, it updates with
//! the application.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::update::{Channel, State, UpdateCall, release};
use fastctx_types::{Call, Reply};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Sheet, led, quiet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, Sub, View};

/// How often how an update goes is read while it goes.
const FOLLOW: Duration = Duration::from_secs(1);

type Answered = Result<Box<State>, String>;

enum Came {
    State(Answered),
    Looked(Answered),
    /// The update to a version ended.
    Updated(String, Answered),
    Set(Answered),
    Repaired(Answered),
}

#[derive(Clone, PartialEq)]
enum Spot {
    Look,
    Update(String),
    Auto,
    Relays,
    Repair,
}

enum Sure {
    Update(String),
    Repair,
}

enum Over {
    Auto(Menu<bool>),
    Sure(Sure, Confirm),
}

pub(super) struct UpdatePage {
    crumbs: Vec<String>,
    state: Option<Answered>,
    looking: bool,
    /// The version this computer is being updated to, while it is.
    updating: Option<String>,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

async fn call(world: &World, call: UpdateCall) -> Answered {
    match world.call(Call::Update(call)).await {
        Ok((Reply::Update(state), _)) => Ok(state),
        Ok((other, _)) => Err(format!("{other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

/// The releases this computer may update to, the newest first.
fn candidates(state: &State) -> Vec<String> {
    let running = state.running.clone().unwrap_or_default();
    let mut versions: Vec<String> = state
        .looked
        .newer
        .iter()
        .chain(state.offer.iter())
        .chain(state.available.iter())
        .map(|manifest| manifest.version.clone())
        .filter(|version| release(version) > release(&running))
        .collect();
    versions.sort_by_key(|version| std::cmp::Reverse(release(version)));
    versions.dedup();
    versions.truncate(5);
    versions
}

/// Whether it updates by itself, as the node reckons it.
fn auto(state: &State) -> bool {
    state.auto_enabled.unwrap_or(state.auto)
}

impl UpdatePage {
    pub(super) fn new(crumbs: Vec<String>) -> Self {
        Self { crumbs, state: None, looking: false, updating: None, list: List::default(), over: None, said: None }
    }

    fn state(&self) -> Option<&State> {
        match &self.state {
            Some(Ok(state)) => Some(state),
            _ => None,
        }
    }

    fn spots(&self) -> Vec<Spot> {
        let Some(state) = self.state() else { return Vec::new() };
        let mut spots = vec![Spot::Look];
        if state.app.is_none() && self.updating.is_none() {
            spots.extend(candidates(state).into_iter().map(Spot::Update));
        }
        spots.extend([Spot::Auto, Spot::Relays]);
        if state.repair_supported {
            spots.push(Spot::Repair);
        }
        spots
    }

    /// Changes whether it updates by itself, or passes packages on: only
    /// what is named, where the node takes that.
    fn set(&self, auto: Option<bool>, relays: Option<bool>) -> Act {
        let Some(state) = self.state() else { return Act::Stay };
        let asked = if state.preferences {
            UpdateCall::Preferences { auto, relays }
        } else {
            let mut settings = state.settings.clone();
            if let Some(auto) = auto {
                settings.auto = auto;
                settings.chosen = true;
            }
            if let Some(relays) = relays {
                settings.relays = relays;
            }
            UpdateCall::Set { settings }
        };
        Act::Ask(Ask::new(move |world| async move { Came::Set(call(&world, asked).await) }))
    }

    /// What the page says of how updating stands now.
    fn standing(&self, ctx: &Ctx, state: &State, rows: &mut Vec<Row>, width: usize) {
        let look = &ctx.look;
        let words = &ctx.words;
        let say = |rows: &mut Vec<Row>, said: &str, role: Role| {
            rows.extend(text::wrap_plain(said, look.text(role), width).into_iter().map(Row::new));
        };
        if let Some(version) = &self.updating {
            say(rows, &words.update_updating(version), Role::Accent);
        }
        if let Some(fetching) = &state.fetching {
            let percent = fetching.total.filter(|total| *total > 0).map(|total| fetching.received * 100 / total);
            let mut said = words.updates_fetching(percent, Some(&fetching.via));
            said.push_str(&format!("  {}", fetching.version));
            say(rows, &said, Role::Muted);
        }
        if let Some(renewing) = &state.renewing {
            say(rows, &words.updates_renewing(&renewing.version), Role::Muted);
            if let Some(error) = &renewing.error {
                say(rows, &text::first_line(error), Role::Wrong);
            }
        }
        if let Some(failed) = &state.failed {
            let why = match &failed.reason {
                Some(reason) => words.updates_failure(reason).to_string(),
                None => text::first_line(&failed.why),
            };
            say(rows, &words.updates_failed(&failed.version, &why), Role::Wrong);
            if let Some(at) = state.retry_at {
                say(rows, &words.update_retry(&crate::words::clock(at, ctx.now)), Role::Faint);
            }
        }
    }
}

impl View for UpdatePage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![Ask::new(|world| async move { Came::State(call(&world, UpdateCall::State).await) })]
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top || self.updating.is_none() {
            return Vec::new();
        }
        vec![Sub::new("update-follow", |world, tell| async move {
            loop {
                tokio::time::sleep(FOLLOW).await;
                if !tell.tell(Came::State(call(&world, UpdateCall::State).await)) {
                    return;
                }
            }
        })]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::State(state) => {
                // A reading that failed while an update goes keeps what was shown.
                if state.is_ok() || self.state.is_none() {
                    self.state = Some(state);
                }
            }
            Came::Looked(state) => {
                self.looking = false;
                match state {
                    Ok(state) => self.state = Some(Ok(state)),
                    Err(why) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
                }
            }
            Came::Updated(version, state) => {
                self.updating = None;
                match state {
                    Ok(state) => {
                        self.said = Some((words.update_in_place(&version), false));
                        self.state = Some(Ok(state));
                    }
                    Err(why) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
                }
            }
            Came::Set(state) => match state {
                Ok(state) => {
                    self.said = Some((words.here_said_changed().to_string(), false));
                    self.state = Some(Ok(state));
                }
                Err(why) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
            },
            Came::Repaired(state) => match state {
                Ok(state) => {
                    self.over = None;
                    self.said = Some((words.update_repair_asked().to_string(), false));
                    self.state = Some(Ok(state));
                }
                Err(why) => match &mut self.over {
                    Some(Over::Sure(_, confirm)) => confirm.failed(crate::problem::said(&ctx.words, &why)),
                    _ => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
                },
            },
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some(over) = &mut self.over {
            match over {
                Over::Auto(menu) => match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(chosen) => {
                        self.over = None;
                        return self.set(Some(chosen), None);
                    }
                },
                Over::Sure(sure, confirm) => match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => match sure {
                        Sure::Update(version) => {
                            let version = version.clone();
                            self.over = None;
                            self.updating = Some(version.clone());
                            return Act::Ask(Ask::new(move |world| async move {
                                let asked = UpdateCall::Kernel { version: Some(version.clone()) };
                                Came::Updated(version, call(&world, asked).await)
                            }));
                        }
                        Sure::Repair => {
                            confirm.working();
                            return Act::Ask(Ask::new(|world| async move {
                                Came::Repaired(call(&world, UpdateCall::Repair { version: None, id: None }).await)
                            }));
                        }
                    },
                },
            }
            return Act::Stay;
        }
        let spots = self.spots();
        if self.list.key(&key, spots.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter => {
                self.said = None;
                match spots.get(self.list.selected).cloned() {
                    Some(Spot::Look) => {
                        if self.looking {
                            return Act::Stay;
                        }
                        self.looking = true;
                        Act::Ask(Ask::new(|world| async move { Came::Looked(call(&world, UpdateCall::Look).await) }))
                    }
                    Some(Spot::Update(version)) => {
                        let confirm =
                            Confirm::new(words.update_to_title(&version), words.update_to_what(), words.update_go());
                        self.over = Some(Over::Sure(Sure::Update(version), confirm));
                        Act::Stay
                    }
                    Some(Spot::Auto) => {
                        let now = self.state().map(auto);
                        let items =
                            [true, false].into_iter().map(|one| Item::new(words.update_auto_item(one), one)).collect();
                        self.over = Some(Over::Auto(Menu::new(words.update_auto(), items).on(|one| Some(*one) == now)));
                        Act::Stay
                    }
                    Some(Spot::Relays) => {
                        let relays = self.state().is_some_and(|state| state.settings.relays);
                        self.set(None, Some(!relays))
                    }
                    Some(Spot::Repair) => {
                        let confirm = Confirm::new(
                            words.update_repair_title(),
                            words.update_repair_what(),
                            words.update_repair(),
                        );
                        self.over = Some(Over::Sure(Sure::Repair, confirm));
                        Act::Stay
                    }
                    None => Act::Stay,
                }
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = paint::frame(area).body.width as usize;
        let spots = self.spots();
        self.list.clamp(spots.len());
        let item = |spot: &Spot| spots.iter().position(|one| one == spot);
        let row = |name: String, value: String, role: Role| {
            led(ctx, vec![Span::styled(name, look.text(Role::Text))], Span::styled(value, look.text(role)), width)
        };
        let mut rows = Vec::new();
        match &self.state {
            None => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            Some(Err(why)) => {
                rows.push(Row::new(wrong(ctx, words.data_failed())));
                rows.push(Row::new(quiet(ctx, text::first_line(why))));
            }
            Some(Ok(state)) => {
                paint::open_section(&mut rows, paint::section(words.update_version(), look));
                let running = state.running.clone().unwrap_or_else(|| "?".into());
                let mut named = vec![crate::pages::title(ctx, words.update_current(&running))];
                if state.channel == Channel::Beta {
                    named.push(Span::styled(format!("  {}", words.update_beta()), look.text(Role::Faint)));
                }
                rows.push(Row::new(Line::from(named)));
                if let Some(app) = &state.app {
                    rows.push(Row::new(quiet(ctx, words.update_carried(&app.version))));
                }
                self.standing(ctx, state, &mut rows, width);
                paint::open_section(&mut rows, paint::section(words.update_check(), look));
                let newest = state.looked.on(state.channel).map(|manifest| manifest.version.clone());
                let newer = newest.filter(|version| release(version) > release(&running));
                let (said, role) = if self.looking || state.looked.checking {
                    (words.update_looking().to_string(), Role::Faint)
                } else if state.looked.why.is_some() {
                    (words.update_check_failed().to_string(), Role::Wrong)
                } else {
                    match (state.looked.github, &newer) {
                        (Some(true), Some(version)) => (words.update_available(version), Role::Accent),
                        (Some(true), None) => (words.update_latest().to_string(), Role::Muted),
                        (Some(false), _) => (words.update_unreachable().to_string(), Role::Caution),
                        (None, _) => (words.updates_github_said(None).to_string(), Role::Faint),
                    }
                };
                if let Some(at) = item(&Spot::Look) {
                    rows.push(row(words.update_look().to_string(), said, role).item(at));
                }
                if let Some(why) = &state.looked.why {
                    rows.push(Row::new(quiet(ctx, text::first_line(why))));
                }
                if state.looked.github == Some(false)
                    && state.network.as_ref().and_then(|network| network.on(state.channel)).is_some()
                {
                    rows.push(Row::new(quiet(ctx, words.update_heard_from_network())));
                }
                let mut when = Vec::new();
                if let Some(at) = state.looked.at {
                    when.push(words.update_looked(&words.ago(at, ctx.now)));
                }
                if let Some(next) = state.looked.next {
                    when.push(words.update_next(&crate::words::clock(next, ctx.now)));
                }
                if !when.is_empty() {
                    rows.push(Row::new(quiet(ctx, when.join(" · "))));
                }
                let offered = candidates(state);
                if !offered.is_empty() {
                    paint::open_section(&mut rows, paint::section(words.update_new(), look));
                    for version in offered {
                        let beta = if Channel::of(&version) == Channel::Beta { words.update_beta() } else { "" };
                        let shown = row(words.machine_update_to(&version), beta.to_string(), Role::Faint);
                        rows.push(match item(&Spot::Update(version)) {
                            Some(at) => shown.item(at),
                            None => shown,
                        });
                    }
                }
                paint::open_section(&mut rows, paint::section(words.update_settings(), look));
                let mut on = (if auto(state) { words.kit_on() } else { words.kit_off() }).to_string();
                if !state.settings.chosen {
                    on = format!("{on} · {}", words.update_by_default());
                }
                if let Some(at) = item(&Spot::Auto) {
                    rows.push(row(words.update_auto().to_string(), on, Role::Muted).item(at));
                }
                let relays = (if state.settings.relays { words.kit_on() } else { words.kit_off() }).to_string();
                if let Some(at) = item(&Spot::Relays) {
                    rows.push(row(words.update_relay().to_string(), relays, Role::Muted).item(at));
                }
                if let Some(at) = item(&Spot::Repair) {
                    paint::open_section(&mut rows, paint::section(words.update_repair(), look));
                    rows.push(
                        row(words.update_repair().to_string(), words.update_repair_about().to_string(), Role::Faint)
                            .item(at),
                    );
                }
            }
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if !spots.is_empty() {
            keys.push(("Enter", words.kit_change()));
        }
        keys.push(("Esc", words.kit_back()));
        let mut crumbs = self.crumbs.clone();
        crumbs.push(words.here_update().to_string());
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs, right: Line::default(), rows, keys, note };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Auto(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Sure(_, confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
