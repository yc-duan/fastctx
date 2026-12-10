//! One of Claude's subagents for the account: its name and what it is for,
//! the model it runs on and how hard it reasons, the tools it is held to,
//! how many turns it takes, and its prompt. A line each, changed and saved
//! at once.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::agents::AgentModel;
use fastctx_types::profile::{SubagentOperation, SubagentView};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use serde_json::{Map, Value};

use super::subagents::{Came, EFFORTS, list, listed, named, operate, problem, said};
use super::text_page::{Read, Saved, Text, TextPage, Ways};
use super::{Who, prefs};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field as Asked, Form, Formed};
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::Row;
use crate::text;
use crate::view::{Ask, Got, View};

/// One part of what a subagent is, a line each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Name,
    Description,
    Model,
    Effort,
    Tools,
    Disallowed,
    MaxTurns,
    Background,
    ClaudeMd,
    Prompt,
}

const LINES: [Part; 10] = [
    Part::Name,
    Part::Description,
    Part::Model,
    Part::Effort,
    Part::Tools,
    Part::Disallowed,
    Part::MaxTurns,
    Part::Background,
    Part::ClaudeMd,
    Part::Prompt,
];

impl Part {
    /// The key of the agent's definition the line sets, where it is one
    /// string or list of it.
    fn key(self) -> &'static str {
        match self {
            Part::Name => "name",
            Part::Description => "description",
            Part::Model => "model",
            Part::Effort => "effort",
            Part::Tools => "tools",
            Part::Disallowed => "disallowedTools",
            Part::MaxTurns => "maxTurns",
            Part::Background => "background",
            Part::ClaudeMd => "omitClaudeMd",
            Part::Prompt => "prompt",
        }
    }
}

enum OverOne {
    /// A line written in a form of its one field.
    Written(Part, Form),
    /// A line chosen: the value, or none to take the key out.
    Chosen(Part, Menu<Option<String>>),
}

pub struct SubagentPage {
    crumbs: Vec<String>,
    who: Who,
    /// The agent's name as it stands: it changes when the agent is renamed.
    name: String,
    view: Option<Box<SubagentView>>,
    failed: Option<String>,
    models: Vec<AgentModel>,
    list: List,
    over: Option<OverOne>,
    working: bool,
    said: Option<(String, bool)>,
}

impl SubagentPage {
    pub fn new(crumbs: Vec<String>, who: Who, name: String) -> Self {
        Self {
            crumbs,
            who,
            name,
            view: None,
            failed: None,
            models: Vec::new(),
            list: List::default(),
            over: None,
            working: false,
            said: None,
        }
    }

    fn agent(&self) -> Option<&Map<String, Value>> {
        named(self.view.as_deref()?, &self.name)
    }

    fn read(&self) -> Ask {
        let who = self.who.clone();
        Ask::new(move |world| async move { Came::View(list(&world, &who).await.map(Box::new)) })
    }

    /// Saves the agent with `key` set to `value`, or without it; the agent
    /// is the one of the page's name as it stands when it is saved.
    fn save(&mut self, ctx: &Ctx, key: &'static str, value: Option<Value>) -> Act {
        let Some(mut agent) = self.agent().cloned() else { return Act::Stay };
        match &value {
            Some(value) => agent.insert(key.to_string(), value.clone()),
            None => agent.remove(key),
        };
        if let Some(why) = problem(ctx, &agent) {
            match &mut self.over {
                Some(OverOne::Written(_, form)) => form.failed(why),
                _ => self.said = Some((why, true)),
            }
            return Act::Stay;
        }
        self.working = true;
        let (who, previous) = (self.who.clone(), self.name.clone());
        let renamed = (key == "name").then(|| said(&agent, "name").to_string());
        Act::Ask(Ask::new(move |world| async move {
            let saved = operate(&world, &who, |view| {
                let mut agent = named(view, &previous).cloned().ok_or("the subagent is no longer there")?;
                match &value {
                    Some(value) => agent.insert(key.to_string(), value.clone()),
                    None => agent.remove(key),
                };
                Ok(SubagentOperation::Save { version: view.version, previous: Some(previous.clone()), agent })
            })
            .await;
            Came::Done(renamed, saved.map(Box::new))
        }))
    }

    /// The page the agent's own prompt is read and written on.
    fn prompt(&self, ctx: &Ctx) -> TextPage {
        let words = &ctx.words;
        let mut crumbs = self.crumbs.clone();
        crumbs.extend([self.name.clone(), words.subagent_line(Part::Prompt).to_string()]);
        let (reader, writer) = (self.who.clone(), self.who.clone());
        let (read_name, save_name) = (self.name.clone(), self.name.clone());
        let ways = Ways {
            read: Box::new(move || {
                let (who, name) = (reader.clone(), read_name.clone());
                Ask::new(move |world| async move {
                    Read(list(&world, &who).await.and_then(|view| {
                        let agent = named(&view, &name).ok_or("the subagent is no longer there")?;
                        Ok(Text { text: said(agent, "prompt").to_string(), held: None })
                    }))
                })
            }),
            save: Box::new(move |text: String| {
                let (who, name) = (writer.clone(), save_name.clone());
                Ask::new(move |world| async move {
                    let written = operate(&world, &who, |view| {
                        let mut agent = named(view, &name).cloned().ok_or("the subagent is no longer there")?;
                        agent.insert("prompt".into(), Value::String(text.clone()));
                        Ok(SubagentOperation::Save { version: view.version, previous: Some(name.clone()), agent })
                    })
                    .await;
                    Saved(text, written.map(|_| ()))
                })
            }),
        };
        let whose = format!("{}  ·  {}", self.who.account, self.who.hub);
        TextPage::new(crumbs, whose, &format!("{}.md", self.name), None, ways).saying(
            words.subagent_prompt_about(),
            words.subagent_prompt_about(),
            words.subagents_takes_effect(),
        )
    }

    /// What a line says of the agent.
    fn value(&self, ctx: &Ctx, line: Part, agent: &Map<String, Value>) -> String {
        let words = &ctx.words;
        let on = |on: bool| (if on { words.kit_on() } else { words.kit_off() }).to_string();
        match line {
            Part::Name | Part::Description => text::first_line(said(agent, line.key())),
            Part::Model => match said(agent, "model") {
                "" => words.subagent_inherit().to_string(),
                model => self
                    .models
                    .iter()
                    .find(|known| known.model == model)
                    .map_or(model.to_string(), |known| known.display_name.clone()),
            },
            Part::Effort => match agent.get("effort") {
                None => words.subagent_inherit().to_string(),
                Some(Value::String(effort)) => words.effort(effort),
                Some(other) => other.to_string(),
            },
            Part::Tools | Part::Disallowed => match listed(agent, line.key()) {
                tools if tools.is_empty() => words.subagent_tools_all(line == Part::Tools).to_string(),
                tools => tools,
            },
            Part::MaxTurns => agent
                .get("maxTurns")
                .and_then(Value::as_u64)
                .map_or(words.assist_none().to_string(), |turns| turns.to_string()),
            Part::Background => on(agent.get("background") == Some(&Value::Bool(true))),
            Part::ClaudeMd => on(agent.get("omitClaudeMd") != Some(&Value::Bool(true))),
            Part::Prompt => words.settings_prompt_size(said(agent, "prompt").len()),
        }
    }

    /// Enter on a line: what it opens or does.
    fn act(&mut self, ctx: &Ctx, line: Part) -> Act {
        let words = &ctx.words;
        let Some(agent) = self.agent().cloned() else { return Act::Stay };
        let title = words.subagent_line(line);
        match line {
            Part::Prompt => return Act::Push(Page::View(Box::new(self.prompt(ctx)))),
            Part::Background => {
                let on = agent.get("background") == Some(&Value::Bool(true));
                return self.save(ctx, "background", (!on).then_some(Value::Bool(true)));
            }
            // Read unless it is said not to be.
            Part::ClaudeMd => {
                let omitted = agent.get("omitClaudeMd") == Some(&Value::Bool(true));
                return self.save(ctx, "omitClaudeMd", (!omitted).then_some(Value::Bool(true)));
            }
            Part::Model => {
                let written = said(&agent, "model").to_string();
                let mut items = vec![Item::new(words.subagent_inherit(), None)];
                items.extend(
                    self.models.iter().map(|model| Item::new(model.display_name.clone(), Some(model.model.clone()))),
                );
                // One kept that no machine lists now is still to be chosen.
                if !written.is_empty() && !self.models.iter().any(|model| model.model == written) {
                    items.push(Item::new(written.clone(), Some(written.clone())));
                }
                let standing = (!written.is_empty()).then_some(written);
                self.over = Some(OverOne::Chosen(line, Menu::new(title, items).on(move |value| *value == standing)));
            }
            Part::Effort => {
                let written = agent.get("effort").and_then(Value::as_str).map(str::to_string);
                let mut items = vec![Item::new(words.subagent_inherit(), None)];
                items.extend(EFFORTS.iter().map(|effort| Item::new(words.effort(effort), Some((*effort).to_string()))));
                self.over = Some(OverOne::Chosen(line, Menu::new(title, items).on(move |value| *value == written)));
            }
            Part::Name | Part::Description | Part::Tools | Part::Disallowed | Part::MaxTurns => {
                let written = match line {
                    Part::Tools | Part::Disallowed => listed(&agent, line.key()),
                    Part::MaxTurns => {
                        agent.get("maxTurns").and_then(Value::as_u64).map(|turns| turns.to_string()).unwrap_or_default()
                    }
                    _ => said(&agent, line.key()).to_string(),
                };
                let hint = match line {
                    Part::Name => words.subagent_name_rule(),
                    Part::Description => words.subagent_description_hint(),
                    Part::MaxTurns => words.subagent_turns_rule(),
                    _ => words.subagent_tools_hint(),
                };
                let field = Asked::text("value", title, &written).hint(hint);
                self.over = Some(OverOne::Written(line, Form::new(title, words.kit_save(), vec![field])));
            }
        }
        Act::Stay
    }

    /// What was written of a line, as the agent's definition takes it; an
    /// error where it is not something the line takes.
    fn written(&self, ctx: &Ctx, line: Part, typed: &str) -> Result<Option<Value>, String> {
        let words = &ctx.words;
        Ok(match line {
            Part::Tools | Part::Disallowed => {
                let tools: Vec<Value> =
                    typed.split(',').map(str::trim).filter(|tool| !tool.is_empty()).map(Value::from).collect();
                (!tools.is_empty()).then_some(Value::Array(tools))
            }
            Part::MaxTurns if typed.is_empty() => None,
            Part::MaxTurns => match typed.parse::<u64>() {
                Ok(turns) if turns > 0 => Some(Value::from(turns)),
                _ => return Err(words.subagent_turns_rule().to_string()),
            },
            Part::Name => {
                let taken = self.view.iter().flat_map(|view| view.configuration.agents.iter());
                if typed != self.name && taken.map(|agent| said(agent, "name")).any(|name| name == typed) {
                    return Err(words.subagent_taken().to_string());
                }
                Some(Value::String(typed.to_string()))
            }
            _ => Some(Value::String(typed.to_string())),
        })
    }
}

impl View for SubagentPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read(), Ask::new(|world| async move { Came::Models(prefs::models_of(&world, "claude").await) })]
    }

    fn shown(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.read()]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(OverOne::Written(_, form)) = &mut self.over {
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
            Came::Models(models) => self.models = models,
            Came::Done(renamed, Ok(view)) => {
                self.working = false;
                self.over = None;
                self.view = Some(view);
                if let Some(name) = renamed {
                    self.name = name;
                }
                self.said = Some((words.subagents_takes_effect().to_string(), false));
            }
            Came::Done(_, Err(why)) => {
                self.working = false;
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(OverOne::Written(_, form)) => form.failed(why),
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
            Some(OverOne::Written(line, form)) => {
                let line = *line;
                match form.key(ctx, &key) {
                    Formed::Nothing => {}
                    Formed::Left => self.over = None,
                    Formed::Send => {
                        let typed = form.text("value");
                        form.working(ctx);
                        return match self.written(ctx, line, &typed) {
                            Ok(value) => self.save(ctx, line.key(), value),
                            Err(why) => {
                                if let Some(OverOne::Written(_, form)) = &mut self.over {
                                    form.failed(why);
                                }
                                Act::Stay
                            }
                        };
                    }
                }
                return Act::Stay;
            }
            Some(OverOne::Chosen(line, menu)) => {
                let line = *line;
                match menu.key(&key) {
                    Chose::Nothing => {}
                    Chose::Left => self.over = None,
                    Chose::Took(value) => {
                        self.over = None;
                        return self.save(ctx, line.key(), value.map(Value::String));
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        if self.list.key(&key, LINES.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter | KeyCode::Char(' ') => match LINES.get(self.list.selected) {
                Some(line) if self.agent().is_some() => self.act(ctx, *line),
                _ => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let mut rows = Vec::new();
        let mut items = 0;
        match (self.agent(), &self.failed, &self.view) {
            (Some(agent), ..) => {
                let label = LINES.iter().map(|line| text::width(words.subagent_line(*line))).max().unwrap_or(0) + 3;
                for (item, line) in LINES.iter().enumerate() {
                    let name = words.subagent_line(*line);
                    let left = Line::from(vec![
                        Span::styled(format!("{name}{}", " ".repeat(label - text::width(name))), muted),
                        Span::styled(self.value(ctx, *line, agent), look.text(Role::Text)),
                    ]);
                    rows.push(Row::new(left).item(item));
                }
                items = LINES.len();
            }
            (None, Some(why), _) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            (None, None, Some(_)) => rows.push(Row::new(quiet(ctx, words.subagent_gone()))),
        }
        self.list.clamp(items);
        let mut keys = Vec::new();
        if items > 0 {
            keys.push(("Enter", words.kit_change()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let mut crumbs = self.crumbs.clone();
        crumbs.push(self.name.clone());
        let right = Line::from(Span::styled(format!("{}  ·  {}", self.who.account, self.who.hub), muted));
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(OverOne::Written(_, form)) => form.draw_panel(ctx, frame, area, None),
            Some(OverOne::Chosen(_, menu)) => menu.draw(ctx, frame, area),
            None => {}
        }
    }
}
