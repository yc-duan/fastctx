//! Those a conversation works with: the colleagues it asked, each with how
//! it stands, for how long and how its goal stands; and the agents its host
//! ran beside it, theirs under them. A colleague's conversation is opened
//! from here; what one of the host's agents did is read as a conversation.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::Written;
use fastctx_types::collab::GoalState;
use fastctx_types::collaboration::{Branch, NativeAgent, Tree};
use fastctx_types::goals::Status;
use fastctx_types::residents::Activity;
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Of;
use super::agent::AgentPage;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::pages::{List, Page, Sheet, quiet, sheet, talk};
use crate::paint::{self, Row};
use crate::view::{Got, Sub, View};
use crate::{text, who};

/// The tree as it stands, told as it changes.
struct Came(Result<Box<Tree>, String>);

/// How one of them stands, as the page says it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    Working,
    Waiting,
    Done,
    Failed,
    Stopped,
    Unknown,
}

impl Standing {
    fn going(self) -> bool {
        matches!(self, Self::Working | Self::Waiting)
    }
}

/// How a colleague stands: one in trouble failed; one its machine tells
/// nothing of is not known to be done.
fn colleague(branch: &Branch) -> Standing {
    match &branch.now {
        Some(now) if now.trouble.is_some() => Standing::Failed,
        None => Standing::Unknown,
        Some(now) if now.waiting_for_user => Standing::Waiting,
        Some(now) if now.activity == Activity::Busy => Standing::Working,
        Some(_) => Standing::Done,
    }
}

/// How one of the host's agents stands, by the state its host gave.
pub(super) fn agent(agent: &NativeAgent) -> Standing {
    match agent.state.as_deref() {
        Some("running") => Standing::Working,
        Some("completed") => Standing::Done,
        Some("failed") => Standing::Failed,
        Some("interrupted" | "killed" | "stopped") => Standing::Stopped,
        _ if agent.ended_at.is_some() => Standing::Done,
        _ => Standing::Unknown,
    }
}

/// One of those listed.
enum Member<'a> {
    Colleague(&'a Branch),
    /// One of the host's agents, and how deep under the conversation.
    Agent(&'a NativeAgent, usize),
}

pub struct TeamPage {
    of: Of,
    tree: Option<Box<Tree>>,
    failed: Option<String>,
    list: List,
}

impl TeamPage {
    pub fn new(of: Of) -> Self {
        Self { of, tree: None, failed: None, list: List::default() }
    }

    /// The page as it shows `tree`, for the preview's scenes.
    #[cfg(feature = "preview")]
    pub(crate) fn showing(of: Of, tree: Tree) -> Self {
        Self { of, tree: Some(Box::new(tree)), failed: None, list: List::default() }
    }
}

/// Those listed: the colleagues, those at work first and the longest at it
/// on top, then those that ended, the latest first; then the host's
/// agents, each with its own under it.
fn members(tree: &Option<Box<Tree>>, now: Timestamp) -> Vec<Member<'_>> {
    fn under<'a>(agents: &'a [NativeAgent], depth: usize, members: &mut Vec<Member<'a>>) {
        for agent in agents {
            members.push(Member::Agent(agent, depth));
            under(&agent.children, depth + 1, members);
        }
    }
    let Some(tree) = tree else { return Vec::new() };
    let mut colleagues: Vec<&Branch> = tree.colleagues.iter().collect();
    let since = |branch: &Branch| branch.now.as_ref().map(|now| now.since).or(branch.born_at).unwrap_or(now);
    colleagues.sort_by(|a, b| {
        let (going_a, going_b) = (colleague(a).going(), colleague(b).going());
        going_b
            .cmp(&going_a)
            .then_with(|| if going_a { since(a).cmp(&since(b)) } else { since(b).cmp(&since(a)) })
            .then_with(|| a.address.resident.as_str().cmp(b.address.resident.as_str()))
    });
    let mut members: Vec<Member<'_>> = colleagues.into_iter().map(Member::Colleague).collect();
    under(&tree.conversation.agents, 0, &mut members);
    members
}

impl View for TeamPage {
    fn subs(&self, _ctx: &Ctx, _top: bool) -> Vec<Sub> {
        let resident = self.of.address.resident.clone();
        let machine = Written::from(&self.of.address.machine);
        vec![Sub::new("team", move |world, tell| async move {
            loop {
                match world.watch_collaboration(resident.clone(), Some(machine.clone())).await {
                    Ok((mut watch, first)) => {
                        if !tell.tell(Came(Ok(Box::new(first)))) {
                            return;
                        }
                        while let Ok(Some(tree)) = watch.next().await {
                            if !tell.tell(Came(Ok(Box::new(tree)))) {
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        if !tell.tell(Came(Err(error.to_string()))) {
                            return;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        })]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn animating(&self) -> bool {
        true
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match came.0 {
            Ok(tree) => {
                self.tree = Some(tree);
                self.failed = None;
            }
            Err(why) => self.failed = Some(why),
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let members = members(&self.tree, ctx.now);
        if self.list.key(&key, members.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter => match members.get(self.list.selected) {
                Some(Member::Colleague(branch)) => {
                    let here = ctx.world.as_ref().map(|world| world.here.clone());
                    let page = match who::standing(ctx, &branch.address) {
                        Some(resident) => {
                            let project = resident
                                .town
                                .as_ref()
                                .and_then(|town| ctx.world.as_ref()?.towns.iter().find(|one| one.town == *town))
                                .map(|town| town.record.name.clone());
                            talk::TalkPage::new(resident.clone(), project, here)
                        }
                        // Not among those the World tells of here: opened by
                        // where it is alone.
                        None => {
                            let agent = branch.address.resident.as_str().split('-').next().unwrap_or_default();
                            talk::TalkPage::at(branch.address.clone(), agent.to_string(), None, None, here)
                        }
                    };
                    Act::Push(Page::Talk(Box::new(page)))
                }
                Some(Member::Agent(agent, _)) => {
                    Act::Push(Page::View(Box::new(AgentPage::new(self.of.clone(), agent))))
                }
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let members = members(&self.tree, ctx.now);
        let mut rows = Vec::new();
        let mark = |standing: Standing| match standing {
            Standing::Working => Span::styled("•  ", look.faded(Role::Alive, ctx.breath)),
            Standing::Waiting => Span::styled("•  ", look.text(Role::Caution)),
            Standing::Done => Span::styled("◦  ", look.text(Role::Muted)),
            Standing::Failed => Span::styled("•  ", look.text(Role::Wrong)),
            Standing::Stopped => Span::styled("◦  ", look.text(Role::Muted)),
            Standing::Unknown => Span::styled("◦  ", look.text(Role::Faint)),
        };
        // The host's agents' standing, time and model go in columns of one
        // width each.
        let agent_said = |agent: &NativeAgent| {
            let standing = self::agent(agent);
            let took = match (agent.duration_ms, agent.started_at, standing) {
                (Some(ms), _, _) => words.duration(ms / 1000),
                (None, Some(began), Standing::Working) => words.since(began, ctx.now),
                _ => String::new(),
            };
            [words.team_standing(standing).to_string(), took, agent.model.clone().unwrap_or_default()]
        };
        let cells: Vec<[String; 3]> = members
            .iter()
            .filter_map(|member| match member {
                Member::Agent(agent, _) => Some(agent_said(agent)),
                Member::Colleague(_) => None,
            })
            .collect();
        let widths = [0, 1, 2].map(|at| cells.iter().map(|said| text::width(&said[at])).max().unwrap_or(0));
        let mut sectioned = (false, false);
        for (item, member) in members.iter().enumerate() {
            match member {
                Member::Colleague(branch) => {
                    if !std::mem::replace(&mut sectioned.0, true) {
                        paint::open_section(&mut rows, paint::section(words.team_colleagues(), look));
                    }
                    let standing = colleague(branch);
                    let mut left = vec![
                        mark(standing),
                        Span::styled(who::address_name(ctx, &branch.address), look.text(Role::Text)),
                    ];
                    let task = branch.label.clone().or_else(|| branch.now.as_ref().and_then(|now| now.title.clone()));
                    if let Some(task) = task.filter(|task| !task.trim().is_empty()) {
                        left.push(Span::styled(
                            format!("  {}", words.quoted(&text::first_line(&task))),
                            look.text(Role::Muted),
                        ));
                    }
                    // How it stands and since when; then how its goal stands,
                    // where that says more.
                    let mut said = vec![words.team_standing(standing).to_string()];
                    match (&branch.now, standing) {
                        (Some(now), Standing::Working | Standing::Waiting) => {
                            said.push(words.since(now.since, ctx.now));
                        }
                        (Some(now), _) => said.push(words.ago(now.since, ctx.now)),
                        (None, _) => {}
                    }
                    if let Ok(Some(goal)) = &branch.goal
                        && matches!(goal.state, GoalState::Paused | GoalState::Blocked)
                    {
                        let status = if goal.state == GoalState::Paused { Status::Paused } else { Status::Blocked };
                        said.push(format!("{} {}", words.goal_title(), words.goal_state(status)));
                    }
                    rows.push(
                        Row::new(Line::from(left))
                            .right(Line::from(Span::styled(said.join("  ·  "), look.text(Role::Faint))))
                            .item(item),
                    );
                    // Why its machine could tell no more of it.
                    let goal_unread = branch.goal.as_ref().err();
                    if let Some(why) = branch.unavailable.first().or(goal_unread) {
                        rows.push(
                            Row::new(Span::styled(format!("   {}", text::first_line(why)), look.text(Role::Faint)))
                                .item(item),
                        );
                    }
                }
                Member::Agent(agent, depth) => {
                    if !std::mem::replace(&mut sectioned.1, true) {
                        paint::open_section(&mut rows, paint::section(words.team_agents(), look));
                    }
                    let standing = self::agent(agent);
                    let name = agent.name.clone().filter(|name| !name.trim().is_empty());
                    let task = agent.task.as_deref().map(text::first_line).filter(|task| !task.is_empty());
                    let mut left = vec![Span::raw("  ".repeat(*depth)), mark(standing)];
                    match (name, task) {
                        (Some(name), Some(task)) => {
                            left.push(Span::styled(name, look.text(Role::Text)));
                            left.push(Span::styled(format!("  {task}"), look.text(Role::Muted)));
                        }
                        (Some(only), None) | (None, Some(only)) => left.push(Span::styled(only, look.text(Role::Text))),
                        (None, None) => left.push(Span::styled(agent.id.clone(), look.text(Role::Muted))),
                    }
                    let [how, took, model] = agent_said(agent);
                    let said = format!(
                        "{}   {}   {}",
                        text::padded(&how, widths[0]),
                        text::flush(&took, widths[1]),
                        text::padded(&model, widths[2])
                    );
                    rows.push(
                        Row::new(Line::from(left))
                            .right(Line::from(Span::styled(said, look.text(Role::Faint))))
                            .item(item),
                    );
                }
            }
        }
        if members.is_empty() {
            rows.push(Row::new(match (&self.tree, &self.failed) {
                (None, Some(why)) => Line::from(Span::styled(
                    format!("{}{}{}", words.team_unreadable(), words.colon(), text::first_line(why)),
                    look.text(Role::Wrong),
                )),
                (None, None) => quiet(ctx, words.lines_reading()),
                (Some(_), _) => quiet(ctx, words.team_none()),
            }));
        }
        self.list.clamp(members.len());
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(words.team_title().to_string());
        let at_work = members
            .iter()
            .filter(|member| match member {
                Member::Colleague(branch) => colleague(branch).going(),
                Member::Agent(agent, _) => self::agent(agent).going(),
            })
            .count();
        let right = if at_work > 0 {
            Line::from(Span::styled(words.team_at_work(at_work), look.text(Role::Muted)))
        } else {
            Line::default()
        };
        let mut keys = Vec::new();
        match members.get(self.list.selected) {
            Some(Member::Colleague(_)) => keys.push(("Enter", words.key_open_colleague())),
            Some(Member::Agent(..)) => keys.push(("Enter", words.team_key_did())),
            None => {}
        }
        keys.push(("Esc", words.kit_back()));
        let page = Sheet { place: None, crumbs, right, rows, keys, note: None };
        sheet(ctx, frame, area, &page, &mut self.list);
    }
}
