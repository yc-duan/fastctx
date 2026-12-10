//! One preset of the account's model collaboration: its name and when it is
//! asked, the login it runs in, its model and how hard it reasons, whether
//! it may work the screen, how many of it work at once, the text its
//! callers are given and the rules it is given itself. A line each, changed
//! and saved at once.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::collab::{AtOnce, Callee, Collab, CollabView};
use fastctx_types::collab_presets::{Kind, Preset, in_host};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Who;
use super::collab::{Came, Known, at_once_items, at_once_said, change, known, read, with_saved};
use super::text_page::{Read, Saved, Text, TextPage, Ways};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::Row;
use crate::text;
use crate::view::{Ask, Got, View};

/// The longest name a preset has.
const NAME_MOST: usize = 64;

/// One part of what a preset is, a line each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Name,
    UseWhen,
    Login,
    Model,
    Effort,
    Screen,
    AtOnce,
    Prompt,
    Rules,
}

enum Over {
    /// A line written in a form of its one field.
    Written(Part, Form),
    /// The login it runs in, by its place among those known.
    Login(Menu<usize>),
    /// Its model or how hard it reasons: the value, or none for the
    /// login's own.
    Chosen(Part, Menu<Option<String>>),
    AtOnce(Menu<AtOnce>),
}

pub struct PresetPage {
    crumbs: Vec<String>,
    who: Who,
    /// The preset's name as it stands: it changes when it is renamed.
    name: String,
    view: Option<Box<CollabView>>,
    failed: Option<String>,
    logins: Vec<Known>,
    list: List,
    over: Option<Over>,
    working: bool,
    said: Option<(String, bool)>,
}

/// The preset called `name` among those the settings keep, and whether it
/// is turned on.
fn kept<'a>(collab: &'a Collab, name: &str) -> Option<(&'a Callee, bool)> {
    let on = collab.callees.iter().any(|callee| callee.name == name);
    collab.kept().find(|callee| callee.name == name).map(|callee| (callee, on))
}

impl PresetPage {
    pub fn new(crumbs: Vec<String>, who: Who, name: String) -> Self {
        Self {
            crumbs,
            who,
            name,
            view: None,
            failed: None,
            logins: Vec::new(),
            list: List::default(),
            over: None,
            working: false,
            said: None,
        }
    }

    fn preset(&self) -> Option<(&Callee, bool)> {
        kept(&self.view.as_ref()?.collab, &self.name)
    }

    /// Whether presets are not kept where the settings are.
    fn legacy(&self) -> bool {
        !self.view.as_ref().is_some_and(|view| view.keeps_presets)
    }

    /// The logins it may run in: Codex's alone where presets are not kept.
    fn logins(&self) -> Vec<&Known> {
        let legacy = self.legacy();
        self.logins.iter().filter(|one| !legacy || one.login.agent.as_str() == "codex").collect()
    }

    /// The login it runs in, among those known.
    fn login(&self) -> Option<&Known> {
        let (callee, _) = self.preset()?;
        self.logins.iter().find(|one| one.login == callee.login)
    }

    /// The lines there are: only Codex works a screen, and a hub from
    /// before presets keeps neither of a preset's texts.
    fn parts(&self) -> Vec<Part> {
        let Some((callee, _)) = self.preset() else { return Vec::new() };
        let mut parts = vec![Part::Name, Part::UseWhen, Part::Login, Part::Model, Part::Effort];
        if callee.login.agent.as_str() == "codex" {
            parts.push(Part::Screen);
        }
        parts.push(Part::AtOnce);
        if !self.legacy() {
            parts.extend([Part::Prompt, Part::Rules]);
        }
        parts
    }

    /// Saves the preset as `edit` leaves it; it is the one of the page's
    /// name as the settings stand when it is saved.
    fn save(&mut self, ctx: &Ctx, renamed: Option<String>, edit: impl Fn(&mut Callee) + Send + Sync + 'static) -> Act {
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let (who, previous, legacy) = (self.who.clone(), self.name.clone(), self.legacy());
        Act::Ask(Ask::new(move |world| async move {
            let written = change(&world, &who, |view| {
                let (callee, on) = kept(&view.collab, &previous).ok_or("the preset is no longer there")?;
                let mut callee = callee.clone();
                edit(&mut callee);
                Ok(with_saved(&view.collab, Some(&previous), callee, on, legacy))
            })
            .await;
            Came::Done(renamed, written.map(Box::new))
        }))
    }

    fn whose(&self) -> String {
        format!("{}  ·  {}", self.who.account, self.who.hub)
    }

    /// The page one of the preset's two texts is read and written on: the
    /// one its callers are given, or the rules it is given itself.
    fn text(&self, ctx: &Ctx, part: Part) -> TextPage {
        let words = &ctx.words;
        let own = self.preset().is_some_and(|(callee, _)| callee.kind() == Kind::Own);
        let kind = if own { Kind::Own } else { Kind::Review };
        let mut crumbs = self.crumbs.clone();
        crumbs.extend([self.name.clone(), words.preset_line(part, kind).to_string()]);
        let (reader, writer) = (self.who.clone(), self.who.clone());
        let (read_name, save_name) = (self.name.clone(), self.name.clone());
        let callers = part == Part::Prompt;
        let ways = Ways {
            read: Box::new(move || {
                let (who, name) = (reader.clone(), read_name.clone());
                Ask::new(move |world| async move {
                    Read(read(&world, &who).await.and_then(|view| {
                        let (callee, _) = kept(&view.collab, &name).ok_or("the preset is no longer there")?;
                        let text = if callers {
                            view.collab.text_for(callee).into_owned()
                        } else {
                            callee.rules().to_string()
                        };
                        Ok(Text { text, held: None })
                    }))
                })
            }),
            save: Box::new(move |text: String| {
                let (who, name) = (writer.clone(), save_name.clone());
                Ask::new(move |world| async move {
                    let written = change(&world, &who, |view| {
                        let (callee, on) = kept(&view.collab, &name).ok_or("the preset is no longer there")?;
                        let mut callee = callee.clone();
                        let kind = callee.kind();
                        // The World's own text for its kind is not kept as
                        // the account's: it follows each release.
                        let worlds = in_host(kind.prompt(), callee.login.agent.as_str()).into_owned();
                        let preset =
                            callee.preset.get_or_insert_with(|| Preset { kind, prompt: None, rules: String::new() });
                        if callers {
                            let own = !text.trim().is_empty() && text != worlds;
                            preset.prompt = own.then(|| text.clone());
                        } else {
                            preset.rules = text.trim().to_string();
                        }
                        Ok(with_saved(&view.collab, Some(&name), callee, on, false))
                    })
                    .await;
                    Saved(text, written.map(|_| ()))
                })
            }),
        };
        let about = match (callers, own) {
            (true, _) => words.preset_prompt_about(),
            (false, true) => words.preset_own_rules_about(),
            (false, false) => words.preset_rules_about(),
        };
        let file = if callers { "prompt.md" } else { "rules.md" };
        TextPage::new(crumbs, self.whose(), file, Some(Preset::TEXT_MOST), ways).saying(
            about,
            about,
            words.collab_saved(),
        )
    }

    /// What a line says of the preset.
    fn value(&self, ctx: &Ctx, part: Part, callee: &Callee) -> String {
        let words = &ctx.words;
        let standard = words.prefs_standard().to_string();
        match part {
            Part::Name => callee.name.clone(),
            Part::UseWhen if callee.use_when.is_empty() => words.preset_use_when_of(callee.kind()).to_string(),
            Part::UseWhen => text::first_line(&callee.use_when),
            Part::Login => match self.login() {
                Some(known) => known.label(ctx),
                None => format!("{} · {}", words.agent(callee.login.agent.as_str()), callee.login.machine),
            },
            Part::Model => match &callee.model {
                None => standard,
                Some(model) => self
                    .login()
                    .and_then(|known| known.models.iter().find(|one| one.model == *model))
                    .map_or(model.clone(), |one| one.display_name.clone()),
            },
            Part::Effort => callee.effort.as_deref().map_or(standard, |effort| words.effort(effort)),
            Part::Screen => (if callee.screen { words.kit_on() } else { words.kit_off() }).to_string(),
            Part::AtOnce => at_once_said(ctx, AtOnce::most(callee.at_once)),
            Part::Prompt => match callee.preset.as_ref().and_then(|preset| preset.prompt.as_ref()) {
                Some(own) => words.settings_prompt_size(own.len()),
                None if callee.kind() == Kind::Own => words.settings_prompt_size(0),
                None => words.preset_prompt_worlds().to_string(),
            },
            Part::Rules => words.settings_prompt_size(callee.rules().len()),
        }
    }

    /// Enter on a line: what it opens or does.
    fn act(&mut self, ctx: &Ctx, part: Part) -> Act {
        let words = &ctx.words;
        let Some((callee, _)) = self.preset() else { return Act::Stay };
        let callee = callee.clone();
        let title = words.preset_line(part, callee.kind());
        match part {
            Part::Prompt | Part::Rules => return Act::Push(Page::View(Box::new(self.text(ctx, part)))),
            Part::Screen => {
                let screen = !callee.screen;
                return self.save(ctx, None, move |callee| callee.screen = screen);
            }
            Part::Login => {
                let logins = self.logins();
                if logins.is_empty() {
                    self.said = Some((words.collab_no_logins().to_string(), true));
                    return Act::Stay;
                }
                let standing = logins.iter().position(|one| one.login == callee.login);
                let items = logins.iter().enumerate().map(|(at, known)| Item::new(known.label(ctx), at)).collect();
                self.over = Some(Over::Login(Menu::new(title, items).on(move |at| Some(*at) == standing)));
            }
            Part::Model => {
                let mut items = vec![Item::new(words.prefs_standard(), None)];
                let models = self.login().map(|known| known.models.as_slice()).unwrap_or_default();
                items.extend(
                    models.iter().map(|model| Item::new(model.display_name.clone(), Some(model.model.clone()))),
                );
                // One kept that the login does not list now is still to be
                // chosen.
                let kept = callee.model.clone().filter(|written| !models.iter().any(|one| one.model == *written));
                if let Some(written) = kept {
                    items.push(Item::new(written.clone(), Some(written)));
                }
                let standing = callee.model.clone();
                self.over = Some(Over::Chosen(part, Menu::new(title, items).on(move |value| *value == standing)));
            }
            Part::Effort => {
                // The steps of the model chosen, or of the one the login
                // starts on.
                let models = self.login().map(|known| known.models.as_slice()).unwrap_or_default();
                let model = models
                    .iter()
                    .find(|one| Some(&one.model) == callee.model.as_ref())
                    .or(models.iter().find(|one| one.is_default));
                let mut efforts: Vec<String> = model
                    .map(|model| model.reasoning_efforts.iter().map(|one| one.effort.clone()).collect())
                    .unwrap_or_default();
                if let Some(written) = callee.effort.clone().filter(|written| !efforts.contains(written)) {
                    efforts.push(written);
                }
                let mut items = vec![Item::new(words.prefs_standard(), None)];
                items.extend(efforts.into_iter().map(|effort| Item::new(words.effort(&effort), Some(effort))));
                let standing = callee.effort.clone();
                self.over = Some(Over::Chosen(part, Menu::new(title, items).on(move |value| *value == standing)));
            }
            Part::AtOnce => {
                let standing = callee.at_once.unwrap_or(AtOnce::DEFAULT);
                let items = at_once_items(ctx, AtOnce::most(callee.at_once));
                self.over = Some(Over::AtOnce(Menu::new(title, items).on(move |one| *one == standing)));
            }
            Part::Name | Part::UseWhen => {
                let (written, hint) = match part {
                    Part::Name => (callee.name.clone(), words.preset_name_rule()),
                    _ => (callee.use_when.clone(), words.preset_use_hint()),
                };
                let field = Field::text("value", title, &written).hint(hint);
                self.over = Some(Over::Written(part, Form::new(title, words.kit_save(), vec![field])));
            }
        }
        Act::Stay
    }

    /// What was written of the name or of when it is asked, saved; or what
    /// is wrong with it said.
    fn written(&mut self, ctx: &Ctx, part: Part, typed: String) -> Act {
        let words = &ctx.words;
        let Some(view) = &self.view else { return Act::Stay };
        let Some((callee, on)) = kept(&view.collab, &self.name) else { return Act::Stay };
        let wrong = match part {
            Part::Name => {
                let fits = !typed.is_empty()
                    && typed.len() <= NAME_MOST
                    && typed.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
                let taken = typed != self.name && view.collab.kept().any(|other| other.name == typed);
                match (fits, taken) {
                    (false, _) => Some(words.preset_name_rule()),
                    (true, true) => Some(words.preset_taken()),
                    (true, false) => None,
                }
            }
            // One of the account's own says when it is asked while it is on.
            _ => (callee.kind() == Kind::Own && on && typed.is_empty()).then_some(words.preset_use_needed()),
        };
        if let Some(wrong) = wrong {
            if let Some(Over::Written(_, form)) = &mut self.over {
                form.failed(wrong);
            }
            return Act::Stay;
        }
        if part == Part::Name {
            let renamed = typed.clone();
            return self.save(ctx, Some(renamed), move |callee| callee.name = typed.clone());
        }
        self.save(ctx, None, move |callee| callee.use_when = typed.clone())
    }
}

impl View for PresetPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        let who = self.who.clone();
        vec![
            Ask::new(move |world| async move { Came::View(read(&world, &who).await.map(Box::new)) }),
            Ask::new(|world| async move { Came::Known(known(&world).await) }),
        ]
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        let who = self.who.clone();
        vec![Ask::new(move |world| async move { Came::View(read(&world, &who).await.map(Box::new)) })]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(Over::Written(_, form)) = &mut self.over {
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
            Came::Known(logins) => self.logins = logins,
            Came::Done(renamed, Ok(view)) => {
                self.working = false;
                self.over = None;
                self.view = Some(view);
                if let Some(name) = renamed {
                    self.name = name;
                }
                self.said = Some((words.collab_saved().to_string(), false));
            }
            Came::Done(_, Err(why)) => {
                self.working = false;
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(Over::Written(_, form)) => form.failed(why),
                    _ => {
                        self.over = None;
                        self.said = Some((why, true));
                    }
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        match &mut self.over {
            Some(Over::Written(part, form)) => {
                let part = *part;
                match form.key(ctx, &key) {
                    Formed::Nothing => {}
                    Formed::Left => self.over = None,
                    Formed::Send => {
                        let typed = form.text("value");
                        form.working(ctx);
                        return self.written(ctx, part, typed);
                    }
                }
                return Act::Stay;
            }
            Some(Over::Login(menu)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(at) => {
                        self.over = None;
                        let Some(login) = self.logins().get(at).map(|known| known.login.clone()) else {
                            return Act::Stay;
                        };
                        return self.save(ctx, None, move |callee| callee.login = login.clone());
                    }
                }
                return Act::Stay;
            }
            Some(Over::Chosen(part, menu)) => {
                let part = *part;
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(value) => {
                        self.over = None;
                        return self.save(ctx, None, move |callee| match part {
                            Part::Model => callee.model = value.clone(),
                            _ => callee.effort = value.clone(),
                        });
                    }
                }
                return Act::Stay;
            }
            Some(Over::AtOnce(menu)) => {
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(at_once) => {
                        self.over = None;
                        return self.save(ctx, None, move |callee| callee.at_once = Some(at_once));
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        let parts = self.parts();
        if self.list.key(&key, parts.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter | KeyCode::Char(' ') => match parts.get(self.list.selected) {
                Some(part) => self.act(ctx, *part),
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
        let parts = self.parts();
        let mut rows = Vec::new();
        match (self.preset(), &self.failed, &self.view) {
            (Some((callee, on)), ..) => {
                // What kind it is and whether it is on, over its lines.
                let state = if on { words.kit_on() } else { words.kit_off() };
                rows.push(Row::new(Line::from(vec![
                    Span::styled(words.collab_kind(callee.kind()), look.text(Role::Text)),
                    Span::styled(format!("   {state}"), muted),
                    Span::styled(format!("   {}", words.collab_kind_line(callee.kind())), faint),
                ])));
                rows.push(Row::blank());
                let label =
                    parts.iter().map(|part| text::width(words.preset_line(*part, callee.kind()))).max().unwrap_or(0)
                        + 3;
                for (item, part) in parts.iter().enumerate() {
                    let name = words.preset_line(*part, callee.kind());
                    let left = Line::from(vec![
                        Span::styled(format!("{name}{}", " ".repeat(label - text::width(name))), muted),
                        Span::styled(self.value(ctx, *part, callee), look.text(Role::Text)),
                    ]);
                    let about = words.preset_line_about(*part);
                    rows.push(Row::new(left).right(Line::from(Span::styled(about, faint))).item(item));
                }
            }
            (None, Some(why), _) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            (None, None, Some(_)) => rows.push(Row::new(quiet(ctx, words.preset_gone()))),
        }
        self.list.clamp(parts.len());
        let mut keys = Vec::new();
        if !parts.is_empty() {
            keys.push(("Enter", words.kit_change()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let mut crumbs = self.crumbs.clone();
        crumbs.push(self.name.clone());
        let right = Line::from(Span::styled(self.whose(), muted));
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Written(_, form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Login(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Chosen(_, menu)) => menu.draw(ctx, frame, area),
            Some(Over::AtOnce(menu)) => menu.draw(ctx, frame, area),
            None => {}
        }
    }
}
