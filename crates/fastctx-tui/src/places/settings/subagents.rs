//! Claude's subagents for the account: the agents a Claude Code
//! conversation may hand work to, and what its main agent is told of
//! handing work out. They begin as the set Fastctx carries, which follows
//! its releases; the first change makes them the account's own.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::agents::AgentModel;
use fastctx_types::profile::{PROMPT_MOST, SubagentOperation, SubagentView, validate_subagent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use serde_json::{Map, Value};

use super::Who;
use super::subagent::{Part, SubagentPage};
use super::text_page::{Read, Saved, Text, TextPage, Ways};
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field as Asked, Form, Formed};
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Page, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

/// How many times a change is made again on the subagents as another device
/// left them meanwhile.
const WRITES: usize = 3;

/// How hard a subagent reasons, where it does not follow its conversation.
pub(super) const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

pub(super) async fn list(world: &World, who: &Who) -> Result<SubagentView, String> {
    world
        .profile_subagents(Some(who.hub.clone()), Some(who.account.clone()), SubagentOperation::List)
        .await
        .map_err(|error| error.to_string())
}

/// Does to the account's subagents what `make` says of them as they stand;
/// where they were changed elsewhere meanwhile, again on what stands now.
pub(super) async fn operate(
    world: &World,
    who: &Who,
    make: impl Fn(&SubagentView) -> Result<SubagentOperation, String>,
) -> Result<SubagentView, String> {
    let mut why = String::new();
    for _ in 0..WRITES {
        let view = list(world, who).await?;
        let operation = make(&view)?;
        let done = world.profile_subagents(Some(who.hub.clone()), Some(who.account.clone()), operation).await;
        match done {
            Ok(view) => return Ok(view),
            Err(error) => {
                why = error.to_string();
                if !why.contains("the profile changed") {
                    break;
                }
            }
        }
    }
    Err(why)
}

pub(super) fn named<'a>(view: &'a SubagentView, name: &str) -> Option<&'a Map<String, Value>> {
    view.configuration.agents.iter().find(|agent| agent.get("name").and_then(Value::as_str) == Some(name))
}

pub(super) fn said<'a>(agent: &'a Map<String, Value>, key: &str) -> &'a str {
    agent.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The tools a key lists, with commas between.
pub(super) fn listed(agent: &Map<String, Value>, key: &str) -> String {
    let tools = agent.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    tools.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
}

/// Why a subagent is not one the account may keep, in the user's words
/// where the reason is one of the usual ones.
pub(super) fn problem(ctx: &Ctx, agent: &Map<String, Value>) -> Option<String> {
    let why = validate_subagent(agent).err()?;
    let words = &ctx.words;
    Some(if why.contains("name needs") || why.contains("string name") {
        words.subagent_name_rule().to_string()
    } else if why.contains("nonempty description") {
        words.subagent_description_needed().to_string()
    } else if why.contains("maxTurns") {
        words.subagent_turns_rule().to_string()
    } else {
        why
    })
}

pub(super) enum Came {
    View(Result<Box<SubagentView>, String>),
    Models(Vec<AgentModel>),
    /// Something was changed, or why not; the name of the agent to open
    /// where one was made.
    Done(Option<String>, Result<Box<SubagentView>, String>),
}

enum Over {
    Add(Form),
    Remove(String, Confirm),
    Reset(Confirm),
}

pub struct SubagentsPage {
    crumbs: Vec<String>,
    who: Who,
    view: Option<Box<SubagentView>>,
    failed: Option<String>,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

impl SubagentsPage {
    pub fn new(mut crumbs: Vec<String>, who: Who, name: &str) -> Self {
        crumbs.push(name.to_string());
        Self { crumbs, who, view: None, failed: None, list: List::default(), over: None, said: None }
    }

    fn read(&self) -> Ask {
        let who = self.who.clone();
        Ask::new(move |world| async move { Came::View(list(&world, &who).await.map(Box::new)) })
    }

    fn names(&self) -> Vec<String> {
        let agents = self.view.iter().flat_map(|view| view.configuration.agents.iter());
        agents.map(|agent| said(agent, "name").to_string()).collect()
    }

    /// Whether the hub keeps subagents: an older one does not.
    fn kept(&self) -> bool {
        self.view.as_ref().is_some_and(|view| view.supported)
    }

    fn whose(&self) -> String {
        format!("{}  ·  {}", self.who.account, self.who.hub)
    }

    /// The page what the main agent is told of its subagents is read and
    /// written on.
    fn instructions(&self, ctx: &Ctx) -> TextPage {
        let words = &ctx.words;
        let mut crumbs = self.crumbs.clone();
        crumbs.push(words.subagents_instructions().to_string());
        let (reader, writer) = (self.who.clone(), self.who.clone());
        let older = words.subagents_older_hub().to_string();
        let ways = Ways {
            read: Box::new(move || {
                let (who, older) = (reader.clone(), older.clone());
                Ask::new(move |world| async move {
                    Read(list(&world, &who).await.map(|view| Text {
                        held: (!view.supported).then_some(older),
                        text: view.configuration.instructions,
                    }))
                })
            }),
            save: Box::new(move |text: String| {
                let who = writer.clone();
                Ask::new(move |world| async move {
                    let written = operate(&world, &who, |view| {
                        Ok(SubagentOperation::Instructions { version: view.version, text: text.clone() })
                    })
                    .await;
                    Saved(text, written.map(|_| ()))
                })
            }),
        };
        TextPage::new(crumbs, self.whose(), "instructions.md", Some(PROMPT_MOST), ways).saying(
            words.subagents_instructions_about(),
            words.subagents_instructions_about(),
            words.subagents_takes_effect(),
        )
    }
}

impl View for SubagentsPage {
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
        match &mut self.over {
            Some(Over::Add(form)) => form.paste(&pasted),
            Some(Over::Remove(_, confirm) | Over::Reset(confirm)) => confirm.paste(&pasted),
            None => {}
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
            Came::Models(_) => {}
            Came::Done(open, Ok(view)) => {
                self.over = None;
                self.view = Some(view);
                self.said = Some((words.subagents_takes_effect().to_string(), false));
                if let Some(name) = open {
                    let page = SubagentPage::new(self.crumbs.clone(), self.who.clone(), name);
                    return Act::Push(Page::View(Box::new(page)));
                }
            }
            Came::Done(_, Err(why)) => {
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(Over::Add(form)) => form.failed(why),
                    Some(Over::Remove(_, confirm) | Over::Reset(confirm)) => confirm.failed(why),
                    None => self.said = Some((why, true)),
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        let names = self.names();
        match &mut self.over {
            Some(Over::Add(form)) => {
                match form.key(ctx, &key) {
                    Formed::Nothing => {}
                    Formed::Left => self.over = None,
                    Formed::Send => {
                        let name = form.text("name");
                        let mut agent = Map::new();
                        agent.insert("name".into(), Value::String(name.clone()));
                        agent.insert("description".into(), Value::String(form.text("description")));
                        agent.insert("prompt".into(), Value::String(String::new()));
                        if names.contains(&name) {
                            form.wrong("name", words.subagent_taken());
                            return Act::Stay;
                        }
                        if let Some(why) = problem(ctx, &agent) {
                            form.failed(why);
                            return Act::Stay;
                        }
                        form.working(ctx);
                        let who = self.who.clone();
                        return Act::Ask(Ask::new(move |world| async move {
                            let made = operate(&world, &who, |view| {
                                Ok(SubagentOperation::Save {
                                    version: view.version,
                                    previous: None,
                                    agent: agent.clone(),
                                })
                            })
                            .await;
                            Came::Done(Some(name), made.map(Box::new))
                        }));
                    }
                }
                return Act::Stay;
            }
            Some(Over::Remove(name, confirm)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        let (who, name) = (self.who.clone(), name.clone());
                        return Act::Ask(Ask::new(move |world| async move {
                            let removed = operate(&world, &who, |view| {
                                Ok(SubagentOperation::Delete { version: view.version, name: name.clone() })
                            })
                            .await;
                            Came::Done(None, removed.map(Box::new))
                        }));
                    }
                }
                return Act::Stay;
            }
            Some(Over::Reset(confirm)) => {
                match confirm.key(&key) {
                    Answer::Nothing => {}
                    Answer::Left => self.over = None,
                    Answer::Go => {
                        confirm.working();
                        let who = self.who.clone();
                        return Act::Ask(Ask::new(move |world| async move {
                            let reset =
                                operate(&world, &who, |view| Ok(SubagentOperation::Reset { version: view.version }))
                                    .await;
                            Came::Done(None, reset.map(Box::new))
                        }));
                    }
                }
                return Act::Stay;
            }
            None => {}
        }
        // The agents, then what the main agent is told of them.
        if self.list.key(&key, names.len() + 1) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        let kept = self.kept();
        let under = names.get(self.list.selected).cloned();
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => return Act::Back,
            KeyCode::Enter => {
                let page: Box<dyn View> = match under {
                    Some(name) => Box::new(SubagentPage::new(self.crumbs.clone(), self.who.clone(), name)),
                    None => Box::new(self.instructions(ctx)),
                };
                return Act::Push(Page::View(page));
            }
            KeyCode::Char('a') if kept => {
                let fields = vec![
                    Asked::text("name", words.subagent_line(Part::Name), "").hint(words.subagent_name_rule()).needed(),
                    Asked::text("description", words.subagent_line(Part::Description), "")
                        .hint(words.subagent_description_hint())
                        .needed(),
                ];
                self.over = Some(Over::Add(Form::new(words.subagent_new(), words.assist_add_go(), fields)));
            }
            KeyCode::Char('x') if kept => {
                if let Some(name) = under {
                    let confirm = Confirm::new(
                        words.subagent_remove_title(&name),
                        words.subagent_remove_what(),
                        words.subagent_remove(),
                    )
                    .grave();
                    self.over = Some(Over::Remove(name, confirm));
                }
            }
            KeyCode::Char('R') if kept && self.view.as_ref().is_some_and(|view| view.configured) => {
                let confirm =
                    Confirm::new(words.subagents_reset_title(), words.subagents_reset_what(), words.subagents_reset())
                        .grave();
                self.over = Some(Over::Reset(confirm));
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let muted = look.text(Role::Muted);
        let faint = look.text(Role::Faint);
        let width = paint::column(area).width as usize;
        let mut rows = Vec::new();
        let mut items = 0;
        match (&self.view, &self.failed) {
            (Some(view), _) if !view.supported => rows.push(Row::new(quiet(ctx, words.subagents_older_hub()))),
            (Some(view), _) => {
                if !view.configured {
                    rows.extend(text::wrap_plain(words.subagents_defaults(), faint, width).into_iter().map(Row::new));
                    rows.push(Row::blank());
                }
                let agents = &view.configuration.agents;
                if agents.is_empty() {
                    rows.push(Row::new(quiet(ctx, words.subagents_none())));
                }
                let widest = agents.iter().map(|agent| text::width(said(agent, "name"))).max().unwrap_or(0) + 3;
                for agent in agents {
                    let name = said(agent, "name");
                    let model = match said(agent, "model") {
                        "" => words.subagent_inherit().to_string(),
                        model => model.to_string(),
                    };
                    let left = Line::from(vec![
                        Span::styled(
                            format!("{name}{}", " ".repeat(widest - text::width(name))),
                            look.text(Role::Text),
                        ),
                        Span::styled(text::first_line(said(agent, "description")), muted),
                    ]);
                    rows.push(Row::new(left).right(Line::from(Span::styled(model, faint))).item(items));
                    items += 1;
                }
                paint::open_section(&mut rows, paint::section(words.subagents_instructions(), look));
                let size = words.settings_prompt_size(view.configuration.instructions.len());
                rows.push(
                    Row::new(Span::styled(words.subagents_instructions_about(), muted))
                        .right(Line::from(Span::styled(size, faint)))
                        .item(items),
                );
                items += 1;
            }
            (None, Some(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            (None, None) => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
        }
        self.list.clamp(items);
        let kept = self.kept();
        let mut keys = Vec::new();
        if items > 0 {
            keys.push(("Enter", words.key_open()));
        }
        if kept {
            keys.push(("a", words.subagent_new()));
            if self.list.selected + 1 < items {
                keys.push(("x", words.subagent_remove()));
            }
            if self.view.as_ref().is_some_and(|view| view.configured) {
                keys.push(("R", words.subagents_reset()));
            }
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = Line::from(Span::styled(self.whose(), muted));
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Add(form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Remove(_, confirm) | Over::Reset(confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
