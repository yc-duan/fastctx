//! What watches for the account's conversations: whether they may leave
//! sentinels and be held to goals, the machine the sentinels live on, the
//! model they think with and the search they use, the keys these take, and
//! a try of both from that machine. Every sentinel there is has a page of
//! its own (`watched`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::MachineName;
use fastctx_types::agent::{ModelProtocol, ModelSettings};
use fastctx_types::sentinel_settings::{
    HomeStatus, KeyName, SearchProvider, SearchSettings, Secret, Settings, SettingsReply, SettingsView, TryReport,
    WriteSettings, validate,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line as TextLine, Span};

use super::Who;
use super::watched::WatchedPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// How many times a change is made again on the settings as another device
/// left them meanwhile.
const WRITES: usize = 3;

pub(super) async fn read(world: &World, who: &Who) -> Result<SettingsView, String> {
    match world.sentinel_settings(Some(who.hub.clone()), Some(who.account.clone()), None).await {
        Ok(SettingsReply::View { view }) => Ok(view),
        Ok(SettingsReply::Conflict { .. }) => Err("the settings were not told".into()),
        Err(error) => Err(error.to_string()),
    }
}

/// Reads the settings, makes `edit` to them and writes them; where they
/// were written elsewhere meanwhile, again on what stands now.
async fn change(world: &World, who: &Who, edit: impl Fn(&mut Settings)) -> Result<SettingsView, String> {
    for _ in 0..WRITES {
        let view = read(world, who).await?;
        let mut settings = view.settings.clone();
        edit(&mut settings);
        validate(&settings)?;
        let written = WriteSettings { expected: view.version, settings };
        match world.sentinel_settings(Some(who.hub.clone()), Some(who.account.clone()), Some(written)).await {
            Ok(SettingsReply::View { view }) => return Ok(view),
            Ok(SettingsReply::Conflict { .. }) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("the settings were changed elsewhere meanwhile".into())
}

/// One thing set, a line each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Sentinels,
    Goals,
    Home,
    Model,
    ModelKey,
    Search,
    SearchKey,
    Try,
    All,
}

enum Came {
    View(Result<Box<SettingsView>, String>),
    /// The settings as they were written, or why they were not.
    Written(Result<Box<SettingsView>, String>),
    /// A key was handed to the sentinels' home, or why not.
    Keyed(Result<(), String>),
    Tried(Result<Box<TryReport>, String>),
}

enum Over {
    Home(Menu<MachineName>),
    Model(Form),
    Search(Form),
    Key(KeyName, Form),
}

pub struct SentinelsPage {
    crumbs: Vec<String>,
    who: Who,
    view: Option<Box<SettingsView>>,
    failed: Option<String>,
    tried: Option<Result<Box<TryReport>, String>>,
    trying: bool,
    list: List,
    over: Option<Over>,
    working: bool,
    said: Option<(String, bool)>,
}

impl SentinelsPage {
    pub fn new(mut crumbs: Vec<String>, who: Who, name: &str) -> Self {
        crumbs.push(name.to_string());
        Self {
            crumbs,
            who,
            view: None,
            failed: None,
            tried: None,
            trying: false,
            list: List::default(),
            over: None,
            working: false,
            said: None,
        }
    }

    fn read(&self) -> Ask {
        let who = self.who.clone();
        Ask::new(move |world| async move { Came::View(read(&world, &who).await.map(Box::new)) })
    }

    /// The lines there are: where they live and what they think with are
    /// set once either is on; a key goes to a home that is set; they are
    /// tried once a home that answers has a model.
    fn lines(&self) -> Vec<Line> {
        let Some(view) = &self.view else { return Vec::new() };
        let settings = &view.settings;
        let mut lines = vec![Line::Sentinels, Line::Goals];
        if settings.sentinels || settings.goals {
            lines.extend([Line::Home, Line::Model]);
            if settings.home.is_some() && settings.model.is_some() {
                lines.push(Line::ModelKey);
            }
            lines.push(Line::Search);
            if settings.home.is_some() && settings.search.is_some() {
                lines.push(Line::SearchKey);
            }
            if settings.model.is_some() && view.home_status == HomeStatus::Ready {
                lines.push(Line::Try);
            }
        }
        lines.push(Line::All);
        lines
    }

    /// The machines the sentinels may live on: the account's own computers
    /// and those shared with it whole, never a managed one, which acts for
    /// no one; those online first, and the one kept even where it is none
    /// of them now.
    fn homes(&self, ctx: &Ctx) -> Vec<(MachineName, bool)> {
        let mut homes: Vec<(MachineName, bool)> = Vec::new();
        if let Some(world) = &ctx.world
            && let Some(hub) = world.accounts.hubs.iter().find(|hub| hub.hub == self.who.id)
        {
            let account = &self.who.account;
            for member in &hub.members {
                let shared = hub.shares.iter().any(|share| share.machine == member.name && share.account == *account);
                let theirs = member.logins.contains(account) || member.home.as_ref() == Some(account) || shared;
                if member.kind.is_computer() && !member.managed && theirs {
                    homes.push((member.name.clone(), member.online));
                }
            }
        }
        homes.sort_by_key(|(_, online)| !*online);
        if let Some(kept) = self.view.as_ref().and_then(|view| view.settings.home.as_ref())
            && !homes.iter().any(|(name, _)| name == kept)
        {
            homes.push((kept.clone(), false));
        }
        homes
    }

    fn write(&mut self, ctx: &Ctx, edit: impl Fn(&mut Settings) + Send + Sync + 'static) -> Act {
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move { Came::Written(change(&world, &who, edit).await.map(Box::new)) }))
    }

    /// What a line says, and beside it what more is true.
    fn value(&self, ctx: &Ctx, line: Line, view: &SettingsView) -> (String, String, Role) {
        let words = &ctx.words;
        let settings = &view.settings;
        let on = |on: bool| (if on { words.kit_on() } else { words.kit_off() }).to_string();
        let key = |set: Option<bool>| match set {
            Some(true) => words.sentinels_key_set().to_string(),
            Some(false) => words.sentinels_key_missing().to_string(),
            None => words.sentinels_key_unknown().to_string(),
        };
        let quiet = Role::Faint;
        match line {
            Line::Sentinels => (on(settings.sentinels), words.sentinels_line().to_string(), quiet),
            Line::Goals => (on(settings.goals), words.sentinels_goals_line().to_string(), quiet),
            Line::Home => {
                let name = settings.home.as_ref().map_or(words.sentinels_unset().to_string(), ToString::to_string);
                let (status, role) = match &view.home_status {
                    HomeStatus::Unset | HomeStatus::Ready => (String::new(), quiet),
                    HomeStatus::Forbidden => (words.sentinels_home_forbidden().to_string(), Role::Caution),
                    HomeStatus::Offline => (words.sentinels_home_offline().to_string(), Role::Caution),
                    HomeStatus::TooOld => (words.sentinels_home_old().to_string(), Role::Caution),
                    HomeStatus::Unavailable { reason } => (
                        format!("{}{}{}", words.sentinels_home_unavailable(), words.colon(), text::first_line(reason)),
                        Role::Caution,
                    ),
                };
                (name, status, role)
            }
            Line::Model => match &settings.model {
                Some(model) => (
                    model.model.clone(),
                    format!("{} · {}", words.sentinels_protocol(model.protocol), model.endpoint),
                    quiet,
                ),
                None => (words.sentinels_unset().to_string(), String::new(), quiet),
            },
            Line::ModelKey => {
                let goes =
                    settings.home.as_ref().map(|home| words.sentinels_key_goes(home.as_str())).unwrap_or_default();
                (key(view.keys.as_ref().map(|keys| keys.model)), goes, quiet)
            }
            Line::Search => match &settings.search {
                Some(search) => ("Tavily".to_string(), search.endpoint.clone(), quiet),
                None => (words.sentinels_unset().to_string(), words.sentinels_search_about().to_string(), quiet),
            },
            Line::SearchKey => (key(view.keys.as_ref().map(|keys| keys.search)), String::new(), quiet),
            Line::Try => (String::new(), words.sentinels_try_what().to_string(), quiet),
            Line::All => (String::new(), words.sentinels_all_about().to_string(), quiet),
        }
    }

    /// Enter on a line: what it opens or does.
    fn act(&mut self, ctx: &Ctx, line: Line) -> Act {
        let words = &ctx.words;
        let Some(view) = self.view.as_deref() else { return Act::Stay };
        let settings = view.settings.clone();
        match line {
            Line::Sentinels => {
                let on = !settings.sentinels;
                return self.write(ctx, move |settings| settings.sentinels = on);
            }
            Line::Goals => {
                let on = !settings.goals;
                return self.write(ctx, move |settings| settings.goals = on);
            }
            Line::Home => {
                let homes = self.homes(ctx);
                if homes.is_empty() {
                    self.said = Some((words.sentinels_no_homes().to_string(), true));
                    return Act::Stay;
                }
                let items = homes
                    .into_iter()
                    .map(|(name, online)| {
                        let item = Item::new(name.to_string(), name);
                        if online { item } else { item.about(words.offline()) }
                    })
                    .collect();
                let standing = settings.home.clone();
                let menu = Menu::new(words.sentinels_setting(Line::Home), items)
                    .on(move |name| Some(name) == standing.as_ref());
                self.over = Some(Over::Home(menu));
            }
            Line::Model => {
                let model = settings.model.as_ref();
                let protocols = vec![
                    (words.sentinels_protocol(ModelProtocol::OpenAi).to_string(), "open_ai".to_string()),
                    (words.sentinels_protocol(ModelProtocol::Anthropic).to_string(), "anthropic".to_string()),
                ];
                let chosen = match model.map(|model| model.protocol) {
                    Some(ModelProtocol::Anthropic) => "anthropic",
                    _ => "open_ai",
                };
                let fields = vec![
                    Field::choice("protocol", words.sentinels_protocol_label(), protocols, chosen),
                    Field::text(
                        "endpoint",
                        words.sentinels_endpoint(),
                        model.map_or("", |model| model.endpoint.as_str()),
                    )
                    .hint(words.sentinels_endpoint_hint()),
                    Field::text("model", words.sentinels_model_name(), model.map_or("", |model| model.model.as_str())),
                ];
                self.over =
                    Some(Over::Model(Form::new(words.sentinels_setting(Line::Model), words.kit_save(), fields)));
            }
            Line::Search => {
                let endpoint = settings.search.as_ref().map_or("", |search| search.endpoint.as_str());
                let fields = vec![
                    Field::text("endpoint", words.sentinels_search_endpoint(), endpoint)
                        .hint(words.sentinels_search_hint()),
                ];
                self.over =
                    Some(Over::Search(Form::new(words.sentinels_setting(Line::Search), words.kit_save(), fields)));
            }
            Line::ModelKey | Line::SearchKey => {
                let name = if line == Line::ModelKey { KeyName::Model } else { KeyName::Search };
                let goes =
                    settings.home.as_ref().map(|home| words.sentinels_key_goes(home.as_str())).unwrap_or_default();
                let fields = vec![Field::secret("key", words.sentinels_key()).hint(goes).needed()];
                self.over = Some(Over::Key(name, Form::new(words.sentinels_setting(line), words.kit_save(), fields)));
            }
            Line::Try => {
                self.trying = true;
                self.tried = None;
                let who = self.who.clone();
                return Act::Ask(Ask::new(move |world| async move {
                    let tried = world.sentinel_try(Some(who.hub.clone()), Some(who.account.clone())).await;
                    Came::Tried(tried.map(Box::new).map_err(|error| error.to_string()))
                }));
            }
            Line::All => {
                let page = WatchedPage::new(self.crumbs.clone(), words.sentinels_all());
                return Act::Push(Page::View(Box::new(page)));
            }
        }
        Act::Stay
    }
}

impl View for SentinelsPage {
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
        if let Some(Over::Model(form) | Over::Search(form) | Over::Key(_, form)) = &mut self.over {
            form.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::View(Ok(view)) => {
                self.view = Some(view);
                self.failed = None;
            }
            Came::View(Err(why)) => self.failed = Some(why),
            Came::Written(Ok(view)) => {
                self.working = false;
                self.over = None;
                self.view = Some(view);
                self.said = Some((words.sentinels_saved().to_string(), false));
            }
            Came::Written(Err(why)) | Came::Keyed(Err(why)) => {
                self.working = false;
                // The usual refusal is said in the page's own words.
                let why = if why.contains("not a machine this account may use") {
                    words.sentinels_home_forbidden().to_string()
                } else {
                    crate::problem::said(&ctx.words, &why)
                };
                let why = format!("{}{}{why}", words.sentinels_not_saved(), words.colon());
                match &mut self.over {
                    Some(Over::Model(form) | Over::Search(form) | Over::Key(_, form)) => form.failed(why),
                    _ => {
                        self.over = None;
                        self.said = Some((why, true));
                    }
                }
            }
            // Which keys are there is read again from where they went.
            Came::Keyed(Ok(())) => {
                self.working = false;
                self.over = None;
                self.said = Some((words.sentinels_saved().to_string(), false));
                return Act::Ask(self.read());
            }
            Came::Tried(tried) => {
                self.trying = false;
                self.tried = Some(tried);
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Home(menu)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(home) => {
                        self.over = None;
                        return self.write(ctx, move |settings| settings.home = Some(home.clone()));
                    }
                }
                return Act::Stay;
            }
            Some(Over::Model(form)) => {
                match form.key(ctx, &key) {
                    Formed::Nothing => {}
                    Formed::Left => self.over = None,
                    Formed::Send => {
                        let (endpoint, model) = (form.text("endpoint"), form.text("model"));
                        let protocol = if form.text("protocol") == "anthropic" {
                            ModelProtocol::Anthropic
                        } else {
                            ModelProtocol::OpenAi
                        };
                        // Neither written, they think with no model.
                        let none = endpoint.is_empty() && model.is_empty();
                        if !none && (endpoint.is_empty() || model.is_empty()) {
                            form.failed(words.sentinels_model_needed());
                            return Act::Stay;
                        }
                        form.working(ctx);
                        return self.write(ctx, move |settings| {
                            let output_limit =
                                settings.model.as_ref().map(|kept| kept.output_limit).unwrap_or_default();
                            settings.model = (!none).then(|| ModelSettings {
                                protocol,
                                endpoint: endpoint.clone(),
                                model: model.clone(),
                                output_limit,
                            });
                        });
                    }
                }
                return Act::Stay;
            }
            Some(Over::Search(form)) => {
                match form.key(ctx, &key) {
                    Formed::Nothing => {}
                    Formed::Left => self.over = None,
                    Formed::Send => {
                        let endpoint = form.text("endpoint");
                        form.working(ctx);
                        return self.write(ctx, move |settings| {
                            settings.search = (!endpoint.is_empty()).then(|| SearchSettings {
                                provider: SearchProvider::Tavily,
                                endpoint: endpoint.clone(),
                            });
                        });
                    }
                }
                return Act::Stay;
            }
            Some(Over::Key(name, form)) => {
                let name = *name;
                match form.key(ctx, &key) {
                    Formed::Nothing => {}
                    Formed::Left => self.over = None,
                    Formed::Send => {
                        // A key is what it is: nothing of it is trimmed but
                        // the line's end.
                        let secret = form.raw("key").trim().to_string();
                        if secret.is_empty() {
                            return Act::Stay;
                        }
                        form.working(ctx);
                        self.working = true;
                        let who = self.who.clone();
                        return Act::Ask(Ask::new(move |world| async move {
                            let handed = world
                                .sentinel_key(
                                    Some(who.hub.clone()),
                                    Some(who.account.clone()),
                                    name,
                                    Some(Secret(secret)),
                                )
                                .await;
                            Came::Keyed(handed.map_err(|error| error.to_string()))
                        }));
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        let lines = self.lines();
        if self.list.key(&key, lines.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter | KeyCode::Char(' ') => match lines.get(self.list.selected) {
                Some(line) => self.act(ctx, *line),
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let width = paint::column(area).width as usize;
        let lines = self.lines();
        let mut rows = Vec::new();
        match (&self.view, &self.failed) {
            (Some(view), _) => {
                let label = lines.iter().map(|line| text::width(words.sentinels_setting(*line))).max().unwrap_or(0) + 3;
                for (item, line) in lines.iter().enumerate() {
                    let name = words.sentinels_setting(*line);
                    let (value, about, role) = self.value(ctx, *line, view);
                    let left = TextLine::from(vec![
                        Span::styled(format!("{name}{}", " ".repeat(label - text::width(name))), muted),
                        Span::styled(value, look.text(Role::Text)),
                    ]);
                    rows.push(Row::new(left).right(TextLine::from(Span::styled(about, look.text(role)))).item(item));
                }
                // Why the keys there are not known, where they are not.
                if let Some(why) = &view.key_error {
                    rows.push(Row::blank());
                    rows.extend(
                        text::wrap_plain(&text::first_line(why), look.text(Role::Caution), width)
                            .into_iter()
                            .map(Row::new),
                    );
                }
                // What trying them found, each of the two said by itself.
                if self.trying {
                    rows.push(Row::blank());
                    rows.push(Row::new(Span::styled(words.sentinels_trying(), faint)));
                }
                match &self.tried {
                    Some(Ok(report)) => {
                        rows.push(Row::blank());
                        let tried = [
                            (words.sentinels_setting(Line::Model), &report.model),
                            (words.sentinels_search_name(), &report.search),
                        ];
                        for (name, one) in tried {
                            let Some(one) = one else { continue };
                            let (said, role) = if one.ok {
                                (words.sentinels_worked(), Role::Alive)
                            } else {
                                (words.sentinels_failed(), Role::Wrong)
                            };
                            rows.push(Row::new(TextLine::from(vec![
                                Span::styled(format!("{name}   "), muted),
                                Span::styled(said, look.text(role)),
                                Span::styled(format!("   {}", words.sentinels_seconds(one.ms)), faint),
                            ])));
                            rows.extend(paint::indented(
                                text::wrap_plain(&one.said, faint, width.saturating_sub(3)),
                                3,
                                None,
                            ));
                        }
                    }
                    Some(Err(why)) => {
                        rows.push(Row::blank());
                        let said =
                            format!("{}{}{}", words.sentinels_try_failed(), words.colon(), text::first_line(why));
                        rows.push(Row::new(wrong(ctx, said)));
                    }
                    None => {}
                }
            }
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
        }
        self.list.clamp(lines.len());
        let mut keys = Vec::new();
        if !lines.is_empty() {
            keys.push(("Enter", words.kit_change()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = TextLine::from(Span::styled(format!("{}  ·  {}", self.who.account, self.who.hub), muted));
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Home(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Model(form) | Over::Search(form) | Over::Key(_, form)) => {
                form.draw_panel(ctx, frame, area, None)
            }
            None => {}
        }
    }
}
