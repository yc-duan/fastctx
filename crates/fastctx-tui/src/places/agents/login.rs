//! One login of an agent on one machine: whose it is, the programs that
//! run it, its limits; and what is set for it, a line each that Enter
//! changes: whether the World's tools are in it, its workbench, Claude's
//! leave to work unattended, the account an Antigravity login is signed in
//! to, the plan shown for one that names none, its limits read anew,
//! whether its conversations are named by themselves, how they are
//! compacted once idle, the models it offers, the week it is reckoned of,
//! whom it assists, and whose use of it is paused. One the login only
//! assists is shown the few of these that are theirs.

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::HubAccount;
use fastctx_types::accounts::{AccountChange, PlanLabel};
use fastctx_types::agents::{Fact, Integration};
use fastctx_types::logins::idle::IdleCompaction;
use fastctx_types::logins::models::ModelChange;
use fastctx_types::logins::{Drift, Login, MachineLogins, MachineLoginsHeard};
use fastctx_types::risk::{Cause, PauseState, Subject};
use fastctx_types::usage::Usd;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::change::{ChangePage, Intent};
use super::{Key, find, limits_line, whose};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::bar::bar;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Chose, Confirm, Item, Menu};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::reach;
use crate::text;
use crate::view::{Ask, Got, Sub, View};
use crate::words::clock;

/// What is set for a login, a line each.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Setting {
    Tools,
    Check,
    Workbench,
    Consent,
    /// The Google account an Antigravity login is signed in to.
    SignIn,
    /// The plan shown for a login that names none.
    Plan,
    Limits,
    Title,
    Idle,
    Models,
    Week,
    /// What it was used for, on a page of its own.
    Usage,
    /// The requests it made, on a page of their own.
    Calls,
    /// Whom it assists, on a page of their own.
    Assist,
    /// Whose use of it is paused, and what Claude's checks left.
    Risk,
}

/// What this computer's accounts are to a login.
enum Stand {
    /// Its machine is in the hands of one of them, named where the machine
    /// is on a network: everything of the login is theirs to set.
    Held(Option<HubAccount>),
    /// It assists one of them, who uses it and sets little of it: the
    /// shares too, where they manage it with its owner.
    Lent { to: HubAccount, manages: bool },
}

/// An observation cannot acknowledge a change, and one started before a
/// write cannot take its place after the response arrives.
struct Observed(u64, Result<Box<MachineLogins>, String>);
struct Applied(Result<Box<MachineLogins>, String>);

/// Leave for Claude was given or withdrawn, or not.
struct Consented(Result<(), String>);

/// The plan shown for the login was set, or not.
struct Planned(Result<(), String>);

enum Over {
    /// The plan shown: none, or one of them, Max named Ultra or not.
    Plan(Menu<Option<(PlanLabel, bool)>>),
    /// The tools are in: brought up to date, or taken out.
    Tools(Menu<Intent>),
    Consent(Confirm, bool),
    Idle(Form),
    /// The models it offers: one to take out, one to add, or as the World's
    /// own table has them.
    Models(Menu<Option<String>>),
    ModelAdd(Form),
    Week(Form),
}

pub struct LoginPage {
    key: Key,
    logins: Option<Box<MachineLogins>>,
    failed: Option<String>,
    list: List,
    over: Option<Over>,
    working: bool,
    revision: u64,
    said: Option<(String, bool)>,
}

impl LoginPage {
    pub fn new(key: Key) -> Self {
        Self {
            key,
            logins: None,
            failed: None,
            list: List::default(),
            over: None,
            working: false,
            revision: 0,
            said: None,
        }
    }

    fn read(&self) -> Ask {
        let machine = self.key.written();
        let revision = self.revision;
        Ask::new(move |world| async move { Observed(revision, machine_logins(&world, machine).await) })
    }

    /// The login as its machine last told it, and whether it is among the
    /// logins or only found.
    fn login(&self) -> Option<(&Login, bool)> {
        find(self.logins.as_deref()?, &self.key)
    }

    fn agent(&self) -> &str {
        self.key.agent.as_str()
    }

    /// The login's directory as the hub names it: none for the usual one.
    fn home(&self) -> Option<PathBuf> {
        self.login().filter(|(login, _)| !login.default).map(|(login, _)| login.dir.clone())
    }

    /// What this computer's accounts are to the login: one that holds its
    /// machine comes before one the login assists.
    fn stand(&self, ctx: &Ctx) -> Stand {
        let Some(world) = &ctx.world else { return Stand::Held(None) };
        if let Some(holder) = reach::holder(world, &self.key.machine) {
            return Stand::Held(Some(holder));
        }
        if self.key.machine != world.here
            && let Some((to, assist)) = reach::lent(world, &self.key.machine, &self.key.agent, self.home().as_deref())
        {
            return Stand::Lent { to, manages: reach::manages(assist) };
        }
        Stand::Held(None)
    }

    /// The account that holds the login's machine from here, and its hub's
    /// name: what is asked of the hub about the login is asked as it.
    fn holder(&self, ctx: &Ctx) -> Option<(HubAccount, fastctx_types::HubName)> {
        let Stand::Held(Some(by)) = self.stand(ctx) else { return None };
        let hub = reach::hub(ctx.world.as_ref()?, &by)?.name.clone();
        Some((by, hub))
    }

    /// Whether it is a long-lived token, which names no account and no plan.
    fn by_token(&self) -> bool {
        self.login().is_some_and(|(login, _)| {
            matches!(login.identity.as_ref().map(|identity| &identity.who),
                Some(Fact::Known { value }) if value.method.as_deref() == Some("oauth_token"))
        })
    }

    /// The pause that holds the reader's own use of the login: the one they
    /// are told of where it assists them; for one who holds its machine, a
    /// pause of one of their accounts.
    fn paused<'a>(&self, ctx: &Ctx, login: &'a Login) -> Option<&'a PauseState> {
        let mut standing = login.pauses.iter().filter(|pause| pause.paused);
        if matches!(self.stand(ctx), Stand::Lent { .. }) {
            return standing.next();
        }
        let mine = ctx.world.as_ref().map(|world| reach::logins(world)).unwrap_or_default();
        standing.find(|pause| match &pause.subject {
            Subject::Account { hub, account, .. } => {
                mine.iter().any(|login| login.hub == *hub && login.account == *account)
            }
            Subject::Here => mine.is_empty(),
        })
    }

    /// The lines shown for the login as it stands.
    fn settings(&self, ctx: &Ctx) -> Vec<Setting> {
        let Some((login, listed)) = self.login() else { return Vec::new() };
        let agent = self.agent();
        let inside = listed && login.integration == Integration::In;
        let bench = inside && login.workbench;
        // An Antigravity login assists no one and is never paused.
        let lends = agent != "antigravity";
        let compacts = ["claude", "codex"].contains(&agent);
        let holder = match self.stand(ctx) {
            // One it assists sets how their own idle conversations are
            // compacted and reads what they used; the shares too, where they
            // manage it with its owner.
            Stand::Lent { manages, .. } => {
                let mut settings = Vec::new();
                if bench && compacts {
                    settings.push(Setting::Idle);
                }
                if bench {
                    settings.extend([Setting::Usage, Setting::Calls]);
                }
                if bench && manages && lends {
                    settings.push(Setting::Assist);
                }
                return settings;
            }
            Stand::Held(holder) => holder,
        };
        let mut settings = vec![Setting::Tools];
        if inside && ["claude", "codex", "antigravity"].contains(&agent) {
            settings.push(Setting::Workbench);
        }
        if inside {
            settings.push(Setting::Check);
        }
        if inside && agent == "claude" {
            settings.push(Setting::Consent);
        }
        if inside && agent == "antigravity" {
            settings.push(Setting::SignIn);
        }
        if listed && self.by_token() {
            settings.push(Setting::Plan);
        }
        if bench {
            settings.push(Setting::Limits);
            if agent == "codex" {
                settings.push(Setting::Title);
            }
            if compacts {
                settings.push(Setting::Idle);
            }
            if agent == "claude" {
                settings.extend([Setting::Models, Setting::Week]);
            }
            settings.extend([Setting::Usage, Setting::Calls]);
            if holder.is_some() && lends {
                settings.extend([Setting::Assist, Setting::Risk]);
            }
        }
        settings
    }

    fn crumbs(&self, ctx: &Ctx) -> Vec<String> {
        vec![ctx.words.agents().to_string(), format!("{} · {}", ctx.words.agent(self.agent()), self.key.machine)]
    }

    fn begin(&mut self) {
        self.revision += 1;
        self.working = true;
    }

    /// Asks the machine for something that answers with its logins.
    fn ask<F, Fut>(&mut self, ctx: &Ctx, work: F) -> Act
    where
        F: FnOnce(fastctx_client::World, Key) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<MachineLogins, fastctx_client::Error>> + Send + 'static,
    {
        self.begin();
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let key = self.key.clone();
        Act::Ask(Ask::new(move |world| async move {
            Applied(work(world, key).await.map(Box::new).map_err(|error| error.to_string()))
        }))
    }

    /// Enter on a line: what it opens or does.
    fn act(&mut self, ctx: &Ctx, setting: Setting) -> Act {
        let words = &ctx.words;
        let Some((login, listed)) = self.login() else { return Act::Stay };
        let login = login.clone();
        match setting {
            Setting::Tools => {
                if !listed || login.integration != Integration::In {
                    let intent = if login.integration == Integration::Old {
                        Intent::Update { take_back: matches!(login.drift, Some(Drift::Changed { .. })) }
                    } else {
                        Intent::Apply
                    };
                    let page = ChangePage::new(self.crumbs(ctx), self.key.clone(), intent);
                    return Act::Push(Page::View(Box::new(page)));
                }
                // What the user changed of them is written as this release
                // writes it only where they were changed.
                let take_back = matches!(login.drift, Some(Drift::Changed { .. }));
                let items = vec![
                    Item::new(words.key_update_login(), Intent::Update { take_back }),
                    Item::new(words.change_go_remove(), Intent::Remove).grave(),
                ];
                self.over = Some(Over::Tools(Menu::new(words.login_tools_title(), items)));
            }
            Setting::Check => {
                let page = super::check::Check::new(self.crumbs(ctx), self.key.machine.clone(), words.run_check());
                return Act::Push(Page::View(Box::new(page)));
            }
            Setting::Workbench => {
                let page = ChangePage::new(self.crumbs(ctx), self.key.clone(), Intent::Workbench(!login.workbench));
                return Act::Push(Page::View(Box::new(page)));
            }
            Setting::Consent => {
                let give = login.unattended != Some(true);
                let confirm = if give {
                    Confirm::new(words.new_consent_title(), words.new_consent_what(), words.login_consent_give())
                } else {
                    Confirm::new(
                        words.login_consent_withdraw(),
                        words.login_consent_withdraw_what(),
                        words.login_consent_withdraw(),
                    )
                };
                self.over = Some(Over::Consent(confirm, give));
            }
            Setting::Limits => {
                // Claude's are read by its conversations as they work.
                if self.agent() == "claude" {
                    self.said = Some((words.login_limits_claude().to_string(), false));
                    return Act::Stay;
                }
                return self.ask(ctx, |world, key| async move {
                    world.read_agent_limits(key.written(), key.agent, key.dir).await
                });
            }
            Setting::Title => {
                let on = !login.auto_title;
                return self.ask(ctx, move |world, key| async move {
                    world.set_agent_title(key.written(), key.agent, key.dir, on).await
                });
            }
            Setting::Idle => {
                let idle = login.idle_compaction.unwrap_or_default();
                let fields = vec![
                    Field::toggle("on", words.login_idle_on(), idle.on),
                    Field::text("after", words.login_idle_after(), &idle.after_minutes.to_string()),
                    Field::text("min", words.login_idle_min(), &idle.min_tokens.to_string()),
                ];
                self.over = Some(Over::Idle(Form::new(words.login_idle(), words.kit_save(), fields)));
            }
            Setting::Models => {
                let mut items = vec![Item::new(words.login_model_add(), Some(String::new()))];
                for model in &login.models {
                    items.push(Item::new(words.new_place_remove(&model.display_name), Some(model.model.clone())));
                }
                if login.model_edits.as_ref().is_some_and(|edits| !edits.is_empty()) {
                    items.push(Item::new(words.login_model_reset(), None));
                }
                self.over = Some(Over::Models(Menu::new(words.login_models(), items)));
            }
            Setting::Usage => {
                let page = super::usage::UsagePage::new(self.crumbs(ctx), self.key.clone(), words.usage_title());
                return Act::Push(Page::View(Box::new(page)));
            }
            Setting::Calls => {
                let page = super::calls::CallsPage::new(self.crumbs(ctx), self.key.clone(), None);
                return Act::Push(Page::View(Box::new(page)));
            }
            Setting::SignIn => {
                let page = super::sign_in::SignInPage::new(
                    self.crumbs(ctx),
                    self.key.clone(),
                    login.workbench,
                    words.sign_in_title(),
                );
                return Act::Push(Page::View(Box::new(page)));
            }
            // Its network's super administrator sets what is shown.
            Setting::Plan => {
                let admin = self
                    .holder(ctx)
                    .is_some_and(|(by, _)| ctx.world.as_ref().is_some_and(|world| reach::is_super(world, &by)));
                if !admin {
                    self.said = Some((words.login_plan_admin().to_string(), false));
                    return Act::Stay;
                }
                let items = vec![
                    Item::new(words.login_plan_none(), None),
                    Item::new("Pro", Some((PlanLabel::Pro, false))),
                    Item::new("Max", Some((PlanLabel::Max, false))),
                    Item::new("Ultra", Some((PlanLabel::Max, true))),
                    Item::new("Free", Some((PlanLabel::Free, false))),
                ];
                self.over = Some(Over::Plan(Menu::new(words.login_plan(), items)));
            }
            Setting::Assist => {
                let world = ctx.world.as_ref();
                let (by, owner) = match self.stand(ctx) {
                    Stand::Held(Some(by)) => (by, true),
                    Stand::Lent { to, manages: true } => (to, false),
                    _ => return Act::Stay,
                };
                let Some(hub) = world.and_then(|world| reach::hub(world, &by)).map(|hub| hub.name.clone()) else {
                    return Act::Stay;
                };
                let page = super::assist::AssistPage::new(
                    self.crumbs(ctx),
                    self.key.clone(),
                    self.home(),
                    by,
                    hub,
                    owner,
                    words.assist_title(),
                );
                return Act::Push(Page::View(Box::new(page)));
            }
            Setting::Risk => {
                let Some((by, _)) = self.holder(ctx) else { return Act::Stay };
                let page = super::risk::RiskPage::new(
                    self.crumbs(ctx),
                    self.key.clone(),
                    self.home(),
                    by,
                    login.pauses.clone(),
                    login.auto_off,
                    words.risk_title(),
                );
                return Act::Push(Page::View(Box::new(page)));
            }
            Setting::Week => {
                let week = login.week.map(|week| format!("{:.2}", week.0 as f64 / 1_000_000.0)).unwrap_or_default();
                let swing = login.swing.map(|swing| swing.to_string()).unwrap_or_default();
                let fields = vec![
                    Field::text("week", words.login_week_dollars(), &week).hint(words.login_week_hint()),
                    Field::text("swing", words.login_week_swing(), &swing).hint(words.login_week_swing_hint()),
                ];
                self.over = Some(Over::Week(Form::new(words.login_week(), words.kit_save(), fields)));
            }
        }
        Act::Stay
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        let Some(over) = &mut self.over else { return Act::Stay };
        match over {
            Over::Plan(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(plan) => {
                    self.over = None;
                    let Some((by, hub)) = self.holder(ctx) else { return Act::Stay };
                    // Ultra goes as Max marked so: a hub or node that knows
                    // no Ultra keeps it as Max.
                    let change = AccountChange::Plan {
                        machine: self.key.machine.clone(),
                        agent: self.key.agent.clone(),
                        home: self.home(),
                        plan: plan.map(|(plan, _)| plan),
                        ultra: plan.is_some_and(|(_, ultra)| ultra),
                    };
                    self.begin();
                    self.said = Some((words.kit_working().to_string(), false));
                    return Act::Ask(Ask::new(move |world| async move {
                        let changed = world.account(Some(hub), by.account, change).await;
                        Planned(changed.map(|_| ()).map_err(|error| error.to_string()))
                    }));
                }
            },
            Over::Tools(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(intent) => {
                    self.over = None;
                    let page = ChangePage::new(self.crumbs(ctx), self.key.clone(), intent);
                    return Act::Push(Page::View(Box::new(page)));
                }
            },
            Over::Consent(confirm, give) => match confirm.key(key) {
                Answer::Nothing => {}
                Answer::Left => self.over = None,
                Answer::Go => {
                    confirm.working();
                    let (machine, give) = (self.key.written(), *give);
                    self.begin();
                    // The usual login is named by no folder.
                    let home = self.login().filter(|(login, _)| !login.default).map(|(login, _)| login.dir.clone());
                    return Act::Ask(Ask::new(move |world| async move {
                        Consented(
                            world
                                .claude_consent(machine, give, home)
                                .await
                                .map(|_| ())
                                .map_err(|error| error.to_string()),
                        )
                    }));
                }
            },
            Over::Idle(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let (Ok(after), Ok(min)) = (form.text("after").parse::<u32>(), form.text("min").parse::<u64>())
                    else {
                        form.failed(words.login_number_wrong());
                        return Act::Stay;
                    };
                    let setting = IdleCompaction { on: form.on("on"), after_minutes: after, min_tokens: min };
                    if let Some(problem) = setting.problem() {
                        form.failed(problem);
                        return Act::Stay;
                    }
                    form.working(ctx);
                    return self.ask(ctx, move |world, key| async move {
                        world.set_idle_compaction(key.written(), key.agent, key.dir, setting).await
                    });
                }
            },
            Over::Models(menu) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(Some(model)) if model.is_empty() => {
                    let fields =
                        vec![Field::text("model", words.login_model_id(), "").hint(words.login_model_hint()).needed()];
                    self.over =
                        Some(Over::ModelAdd(Form::new(words.login_model_add(), words.login_model_add(), fields)));
                }
                Chose::Took(change) => {
                    self.over = None;
                    let change = match change {
                        Some(model) => ModelChange::Remove { model },
                        None => ModelChange::Reset,
                    };
                    return self.ask(ctx, move |world, key| async move {
                        world.change_agent_models(key.written(), key.agent, key.dir, change).await
                    });
                }
            },
            Over::ModelAdd(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    let model = form.text("model");
                    form.working(ctx);
                    return self.ask(ctx, move |world, key| async move {
                        world.change_agent_models(key.written(), key.agent, key.dir, ModelChange::Add { model }).await
                    });
                }
            },
            Over::Week(form) => match form.key(ctx, key) {
                Formed::Nothing => {}
                Formed::Left => self.over = None,
                Formed::Send => {
                    // Nothing typed is the default again.
                    let week = form.text("week");
                    let week = match week.trim_start_matches('$').parse::<f64>() {
                        _ if week.is_empty() => None,
                        Ok(dollars) => match Usd::from_dollars(dollars) {
                            Some(week) => Some(week),
                            None => {
                                form.wrong("week", words.login_number_wrong());
                                return Act::Stay;
                            }
                        },
                        Err(_) => {
                            form.wrong("week", words.login_number_wrong());
                            return Act::Stay;
                        }
                    };
                    let swing = form.text("swing");
                    let swing = match swing.parse::<u8>() {
                        _ if swing.is_empty() => None,
                        Ok(swing) if swing <= 20 => Some(swing),
                        _ => {
                            form.wrong("swing", words.login_week_swing_hint());
                            return Act::Stay;
                        }
                    };
                    form.working(ctx);
                    return self.ask(ctx, move |world, key| async move {
                        world.set_agent_week(key.written(), key.agent, key.dir, week, swing).await
                    });
                }
            },
        }
        Act::Stay
    }

    /// What a line says: what is set, and beside it what more is true.
    fn value(&self, ctx: &Ctx, setting: Setting, login: &Login, listed: bool) -> (String, Vec<Span<'static>>) {
        let look = &ctx.look;
        let words = &ctx.words;
        let faint = |said: String| vec![Span::styled(said, look.text(Role::Faint))];
        match setting {
            Setting::Tools => {
                let said = if listed || login.integration == Integration::Old {
                    words.login_tools(login.integration)
                } else {
                    words.agents_candidate()
                };
                let more = match &login.drift {
                    Some(Drift::Changed { location, .. }) => words.login_changed(location),
                    Some(Drift::Asks { limit }) => words.login_asks(limit.current, limit.requested),
                    None => String::new(),
                };
                (said.to_string(), faint(more))
            }
            Setting::Check => (self.key.machine.to_string(), faint(words.check_details().to_string())),
            Setting::Workbench => (
                (if login.workbench { words.kit_on() } else { words.kit_off() }).to_string(),
                faint(words.login_bench_what().to_string()),
            ),
            Setting::Consent => (
                match login.unattended {
                    Some(true) => words.login_consent_given().to_string(),
                    Some(false) => words.login_needs_consent().to_string(),
                    None => words.login_consent_unknown().to_string(),
                },
                Vec::new(),
            ),
            Setting::Limits => {
                // Not read yet is said plainly; why a reading failed, as told.
                let read = match &login.limits {
                    Fact::Known { value } => words.read_ago(&words.ago(value.observed_at, ctx.now)),
                    Fact::Unavailable { .. } => words.login_limits_unread().to_string(),
                    Fact::Failed { reason } => text::first_line(reason),
                };
                (read, limits_line(ctx, self.key.agent.as_str(), &login.limits))
            }
            Setting::Title => {
                ((if login.auto_title { words.kit_on() } else { words.kit_off() }).to_string(), Vec::new())
            }
            Setting::Idle => {
                let idle = login.idle_compaction.unwrap_or_default();
                let said = if idle.on {
                    words.login_idle_said(idle.after_minutes, idle.min_tokens)
                } else {
                    words.kit_off().to_string()
                };
                (said, Vec::new())
            }
            Setting::Models => {
                let edited = login.model_edits.as_ref().is_some_and(|edits| !edits.is_empty());
                (
                    words.login_models_count(login.models.len()),
                    faint(if edited { words.login_models_edited().to_string() } else { String::new() }),
                )
            }
            Setting::Usage => (words.login_usage_what().to_string(), Vec::new()),
            Setting::Calls => (words.login_calls_what().to_string(), Vec::new()),
            Setting::SignIn => (words.sign_in_what().to_string(), Vec::new()),
            Setting::Plan => {
                let home = (!login.default).then_some(login.dir.as_path());
                let world = ctx.world.as_ref();
                match world.and_then(|world| reach::plan(world, &self.key.machine, &self.key.agent, home)) {
                    Some(seen) => {
                        let name = match seen.plan {
                            PlanLabel::Max if seen.ultra => "Ultra",
                            PlanLabel::Max => "Max",
                            PlanLabel::Pro => "Pro",
                            PlanLabel::Free => "Free",
                        };
                        (name.to_string(), faint(words.login_plan_by_admin().to_string()))
                    }
                    None => (words.login_plan_none().to_string(), faint(words.login_plan_token().to_string())),
                }
            }
            Setting::Assist => {
                let home = (!login.default).then_some(login.dir.as_path());
                let count = ctx
                    .world
                    .as_ref()
                    .map_or(0, |world| reach::assists(world, &self.key.machine, &self.key.agent, home).len());
                (words.login_assist_count(count), Vec::new())
            }
            Setting::Risk => {
                let paused = login.pauses.iter().filter(|pause| pause.paused).count();
                let auto = if self.agent() == "claude" && login.auto_off { words.login_risk_auto_off() } else { "" };
                (words.login_risk_count(paused), faint(auto.to_string()))
            }
            Setting::Week => {
                let week = match login.week {
                    Some(week) => format!("${:.2}", week.0 as f64 / 1_000_000.0),
                    None => words.new_usual().to_string(),
                };
                (week, faint(login.swing.map(|swing| words.login_week_swing_said(swing)).unwrap_or_default()))
            }
        }
    }

    fn label(&self, ctx: &Ctx, setting: Setting) -> &'static str {
        let words = &ctx.words;
        match setting {
            Setting::Tools => words.login_tools_title(),
            Setting::Workbench => words.agents_workbench(),
            Setting::Check => words.run_check(),
            Setting::Consent => words.login_consent(),
            Setting::Limits => words.usage_limits(),
            Setting::Title => words.login_title(),
            Setting::Idle => words.login_idle(),
            Setting::Models => words.login_models(),
            Setting::Week => words.login_week(),
            Setting::Usage => words.usage_title(),
            Setting::Calls => words.calls_title(),
            Setting::SignIn => words.sign_in_title(),
            Setting::Plan => words.login_plan(),
            Setting::Assist => words.assist_title(),
            Setting::Risk => words.risk_title(),
        }
    }
}

/// One machine's logins, as it tells them now.
pub(crate) async fn machine_logins(
    world: &fastctx_client::World,
    machine: fastctx_types::access::Written,
) -> Result<Box<MachineLogins>, String> {
    let logins = world.agent_logins_at_once(Some(machine)).await.map_err(|error| error.to_string())?;
    logins
        .machines
        .into_iter()
        .find_map(|machine| match machine {
            MachineLoginsHeard::Answered { logins, .. } => Some(logins),
            _ => None,
        })
        .ok_or_else(|| "the machine did not answer".to_string())
}

impl View for LoginPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top || self.working {
            return Vec::new();
        }
        let machine = self.key.written();
        let revision = self.revision;
        vec![Sub::new(format!("login:{machine}:{revision}"), move |world, tell| async move {
            loop {
                tokio::time::sleep(Duration::from_secs(8)).await;
                if !tell.tell(Observed(revision, machine_logins(&world, machine.clone()).await)) {
                    return;
                }
            }
        })]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Idle(form) | Over::ModelAdd(form) | Over::Week(form)) => form.paste(&pasted),
            Some(Over::Consent(confirm, _)) => confirm.paste(&pasted),
            _ => {}
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let got = match got.downcast::<Observed>() {
            Ok(observed) => {
                if observed.0 == self.revision && !self.working {
                    match observed.1 {
                        Ok(logins) => {
                            self.logins = Some(logins);
                            self.failed = None;
                        }
                        Err(why) => self.failed = Some(crate::problem::said(words, &why)),
                    }
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let got = match got.downcast::<Applied>() {
            Ok(applied) => {
                self.working = false;
                match applied.0 {
                    Ok(logins) => {
                        self.logins = Some(logins);
                        self.failed = None;
                        self.over = None;
                        self.said = None;
                    }
                    Err(why) => {
                        let why = crate::problem::said(words, &why);
                        self.said = None;
                        match &mut self.over {
                            Some(Over::Idle(form) | Over::ModelAdd(form) | Over::Week(form)) => form.failed(why),
                            _ => self.said = Some((why, true)),
                        }
                    }
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let got = match got.downcast::<Consented>() {
            Ok(consented) => {
                self.working = false;
                match consented.0 {
                    Ok(()) => {
                        self.over = None;
                        self.said = Some((words.login_consent_changed().to_string(), false));
                        return Act::Ask(self.read());
                    }
                    Err(why) => {
                        if let Some(Over::Consent(confirm, _)) = &mut self.over {
                            confirm.failed(crate::problem::said(&ctx.words, &why));
                        }
                    }
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        // What the hub keeps of it is told again with the World.
        if let Ok(planned) = got.downcast::<Planned>() {
            self.working = false;
            self.said = Some(match planned.0 {
                Ok(()) => (words.login_plan_changed().to_string(), false),
                Err(why) => (crate::problem::said(&ctx.words, &why), true),
            });
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.working {
            return Act::Stay;
        }
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        let settings = self.settings(ctx);
        if self.list.key(&key, settings.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter | KeyCode::Char(' ') => match settings.get(self.list.selected) {
                Some(setting) => self.act(ctx, *setting),
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let mut rows = Vec::new();
        let settings = self.settings(ctx);
        match (self.login(), &self.failed, &self.logins) {
            (Some((login, listed)), ..) => {
                // Where it is and whose.
                let found = if login.default { words.login_default() } else { "" };
                rows.push(
                    Row::new(Span::styled(login.dir.display().to_string(), look.text(Role::Text)))
                        .right(Line::from(Span::styled(found, look.text(Role::Faint)))),
                );
                let who = whose(login);
                if !who.is_empty() {
                    rows.push(Row::new(Span::styled(who, muted)));
                }
                // The reader's own use paused, no conversation begins on it.
                if let Some(pause) = self.paused(ctx, login) {
                    let by_checks = matches!(pause.cause, Cause::Event { .. });
                    let said = words.risk_paused_said(by_checks, &clock(pause.since, ctx.now));
                    rows.push(Row::new(Span::styled(said, look.text(Role::Caution))));
                }
                // The programs that run it, where its machine told them.
                let of = self.logins.as_ref().and_then(|logins| logins.of(self.agent()));
                for index in &login.programs {
                    let Some(program) = of.and_then(|of| of.programs.get(*index as usize)) else { continue };
                    let path = program.path.as_ref().map(|path| path.display().to_string()).unwrap_or_default();
                    let version = program.version.clone().unwrap_or_default();
                    rows.push(Row::new(Line::from(vec![
                        Span::styled(format!("{}  ", words.login_program()), look.text(Role::Faint)),
                        Span::styled(format!("{version}  "), muted),
                        Span::styled(path, look.text(Role::Faint)),
                    ])));
                }
                // Its limits, a line for each window.
                if let Fact::Known { value: limits } = &login.limits {
                    let mut windows: Vec<_> = limits.windows.iter().collect();
                    windows.sort_by_key(|window| window.minutes.filter(|minutes| *minutes > 0).unwrap_or(u32::MAX));
                    if !windows.is_empty() {
                        rows.push(Row::blank());
                    }
                    for window in windows {
                        let mut line = vec![Span::styled(
                            format!("{:<8}", words.model_window(self.key.agent.as_str(), &window.name, window.minutes)),
                            muted,
                        )];
                        let reset = window.resets_at.is_some_and(|at| at <= ctx.now);
                        if reset {
                            line.push(Span::styled(words.limit_reset(), look.text(Role::Faint)));
                        } else {
                            line.extend(bar(ctx, f64::from(window.used_tenths) / 1000.0, 24));
                            line.push(Span::styled(
                                format!("  {}%", (window.used_tenths + 5) / 10),
                                look.text(Role::Text),
                            ));
                        }
                        let resets = window
                            .resets_at
                            .filter(|at| *at > ctx.now)
                            .map(|at| words.usage_resets(&clock(at, ctx.now)))
                            .unwrap_or_default();
                        rows.push(
                            Row::new(Line::from(line)).right(Line::from(Span::styled(resets, look.text(Role::Faint)))),
                        );
                    }
                }
                paint::open_section(&mut rows, paint::section(words.login_settings(), look));
                let label =
                    settings.iter().map(|setting| text::width(self.label(ctx, *setting))).max().unwrap_or(0) + 3;
                for (item, setting) in settings.iter().enumerate() {
                    let name = self.label(ctx, *setting);
                    let (value, about) = self.value(ctx, *setting, login, listed);
                    let left = Line::from(vec![
                        Span::styled(format!("{name}{}", " ".repeat(label - text::width(name))), muted),
                        Span::styled(value, look.text(Role::Text)),
                    ]);
                    rows.push(Row::new(left).right(Line::from(about)).item(item));
                }
            }
            (None, Some(why), _) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            (None, None, Some(_)) => rows.push(Row::new(quiet(ctx, words.login_gone()))),
        }
        self.list.clamp(settings.len());
        let mut keys = Vec::new();
        if !settings.is_empty() {
            keys.push(("Enter", words.kit_change()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) })
            .or_else(|| self.failed.as_ref().filter(|_| self.logins.is_some()).map(|why| wrong(ctx, why.clone())));
        let page = Sheet { place: None, crumbs: self.crumbs(ctx), right: Line::default(), rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Tools(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Plan(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Models(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Consent(confirm, _)) => confirm.draw(ctx, frame, area),
            Some(Over::Idle(form) | Over::ModelAdd(form) | Over::Week(form)) => form.draw_panel(ctx, frame, area, None),
            None => {}
        }
    }
}
