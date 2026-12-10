//! Where a conversation is pointed, and which of its account's MCP servers
//! it runs with. The machines and folders it is pointed at tell its model
//! where the work is; one is added by choosing a machine and walking its
//! folders, and taken away. An MCP server is switched off or on for this
//! conversation alone, from its next start.

use std::collections::BTreeSet;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::Written;
use fastctx_types::focus::{Focus, FocusedMachine};
use fastctx_types::management::{Management, ManagementOutcome};
use fastctx_types::mcp::{Listed, ListedServer, McpCall, McpReply};
use fastctx_types::town::MachineWho;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Of;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::folders::{FolderPick, Picked};
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{List, Sheet, quiet, sheet, wrong};
use crate::paint::{self, Row};
use crate::view::{Ask, Got, View};
use crate::who;

enum Came {
    /// The account's MCP servers.
    Servers(Result<Vec<Listed>, String>),
    /// A change of where it is pointed or of its servers was made, or not.
    Changed(Result<(), String>),
}

enum Over {
    /// The machine to point it at.
    Machine(Menu<Written>),
    /// The folder there.
    Folder(Written, Box<FolderPick>),
}

/// The thing the keys are on.
enum Under {
    /// A machine it is pointed at, and one folder there or the whole of it.
    Place(usize, Option<usize>),
    Server(String),
}

pub struct WherePage {
    of: Of,
    focus: Focus,
    mcp_off: BTreeSet<String>,
    servers: Option<Vec<Listed>>,
    /// The telling of the World last taken.
    world_seen: usize,
    /// A change is on its way: what the World tells meanwhile is older.
    working: bool,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

impl WherePage {
    pub fn new(of: Of) -> Self {
        Self {
            of,
            focus: Focus::default(),
            mcp_off: BTreeSet::new(),
            servers: None,
            world_seen: 0,
            working: false,
            list: List::default(),
            over: None,
            said: None,
        }
    }

    /// Takes where it is pointed and its servers as the World last told
    /// them, once for each telling.
    fn follow_world(&mut self, ctx: &Ctx) {
        let Some(world) = &ctx.world else { return };
        let told = std::sync::Arc::as_ptr(world) as usize;
        if std::mem::replace(&mut self.world_seen, told) == told || self.working {
            return;
        }
        if let Some(resident) = who::standing(ctx, &self.of.address) {
            self.focus = resident.about.focus.clone();
            self.mcp_off = resident.about.mcp_off.clone();
        }
    }

    /// What is listed: each machine it is pointed at, by its folders, then
    /// the account's servers.
    fn items(&self) -> Vec<Under> {
        let mut items = Vec::new();
        for (at, machine) in self.focus.machines.iter().enumerate() {
            if machine.folders.is_empty() {
                items.push(Under::Place(at, None));
            }
            items.extend((0..machine.folders.len()).map(|folder| Under::Place(at, Some(folder))));
        }
        for server in self.servers.iter().flatten() {
            items.push(Under::Server(server.name.clone()));
        }
        items
    }

    fn manage(&mut self, ctx: &Ctx, action: Management) -> Act {
        self.working = true;
        self.said = Some((ctx.words.kit_working().to_string(), false));
        let resident = self.of.address.resident.clone();
        let machine = Written::from(&self.of.address.machine);
        Act::Ask(Ask::new(move |world| async move {
            Came::Changed(match world.manage(resident, Some(machine), action).await {
                Ok((_, managed)) => {
                    // A step that failed, or that its host cannot do, is
                    // why the whole was not done.
                    let failed = managed.steps.iter().find(|step| {
                        matches!(step.outcome, ManagementOutcome::Failed | ManagementOutcome::Unsupported)
                    });
                    failed.map_or(Ok(()), |step| Err(step.detail.clone()))
                }
                Err(error) => Err(error.to_string()),
            })
        }))
    }

    fn point(&mut self, ctx: &Ctx) -> Act {
        self.manage(ctx, Management::Focus { focus: self.focus.clone() })
    }

    fn key_over(&mut self, ctx: &Ctx, key: &KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Machine(menu)) => match menu.key(key) {
                Chose::Nothing => {}
                Chose::Left => self.over = None,
                Chose::Took(machine) => {
                    let (pick, ask) = FolderPick::new(words.where_pick_folder(), machine.clone(), None, true);
                    self.over = Some(Over::Folder(machine, Box::new(pick)));
                    return Act::Ask(ask);
                }
            },
            Some(Over::Folder(machine, pick)) => match pick.key(ctx, key) {
                Picked::Nothing => {}
                Picked::Left => self.over = None,
                Picked::Ask(ask) => return Act::Ask(ask),
                Picked::Took(folder) => {
                    let machine = machine.clone();
                    self.over = None;
                    let at = match self.focus.machines.iter().position(|one| one.machine == machine) {
                        Some(at) => at,
                        None => {
                            self.focus.machines.push(FocusedMachine { machine, folders: Vec::new() });
                            self.focus.machines.len() - 1
                        }
                    };
                    if let Some(folder) = folder
                        && !self.focus.machines[at].folders.contains(&folder)
                    {
                        self.focus.machines[at].folders.push(folder);
                    }
                    return self.point(ctx);
                }
            },
            None => {}
        }
        Act::Stay
    }
}

impl View for WherePage {
    fn start(&mut self, ctx: &Ctx) -> Vec<Ask> {
        self.follow_world(ctx);
        let (hub, account) = self.of.account(ctx);
        vec![Ask::new(move |world| async move {
            Came::Servers(match world.mcp(hub, account, McpCall::List).await {
                Ok(McpReply::Listed { servers }) => Ok(servers),
                Ok(other) => Err(format!("{other:?}")),
                Err(error) => Err(error.to_string()),
            })
        })]
    }

    fn of_conversations(&self) -> bool {
        true
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Machine(menu)) => menu.paste(&pasted),
            Some(Over::Folder(_, pick)) => return pick.paste(&pasted).map_or(Act::Stay, Act::Ask),
            None => {}
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let got = match &mut self.over {
            Some(Over::Folder(_, pick)) => match pick.got(got) {
                Ok(()) => return Act::Stay,
                Err(got) => got,
            },
            _ => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Servers(Ok(servers)) => self.servers = Some(servers),
            // An account with no servers, or one not read, has none to switch.
            Came::Servers(Err(_)) => self.servers = Some(Vec::new()),
            Came::Changed(Ok(())) => {
                self.working = false;
                self.said = None;
            }
            Came::Changed(Err(why)) => {
                // Not made: shown again as the World tells it.
                self.working = false;
                self.world_seen = 0;
                self.follow_world(ctx);
                self.said = Some((
                    format!("{}{}{}", words.where_failed(), words.colon(), crate::problem::said(&ctx.words, &why)),
                    true,
                ));
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        self.follow_world(ctx);
        let words = &ctx.words;
        if self.over.is_some() {
            return self.key_over(ctx, &key);
        }
        let items = self.items();
        if self.list.key(&key, items.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        match (key.code, items.get(self.list.selected)) {
            (KeyCode::Esc | KeyCode::Backspace, _) => return Act::Back,
            (KeyCode::Char('a'), _) => {
                // The machines that answer now: a folder is chosen by
                // asking the machine for its folders.
                let machines: Vec<Item<Written>> = ctx
                    .world
                    .iter()
                    .flat_map(|world| world.who.machines.iter())
                    .filter(|machine| matches!(machine, MachineWho::Answered { .. }))
                    .map(|machine| {
                        let written = machine.written();
                        Item::new(written.to_string(), written)
                    })
                    .collect();
                self.over = Some(Over::Machine(Menu::new(words.where_pick_machine(), machines).finding()));
            }
            (KeyCode::Char('d'), Some(Under::Place(at, folder))) => {
                let machine = &mut self.focus.machines[*at];
                if let Some(folder) = folder {
                    machine.folders.remove(*folder);
                }
                // A machine whose last folder went is no longer pointed at.
                if machine.folders.is_empty() {
                    self.focus.machines.remove(*at);
                }
                return self.point(ctx);
            }
            (KeyCode::Char(' ') | KeyCode::Enter, Some(Under::Server(name))) => {
                if !self.mcp_off.remove(name) {
                    self.mcp_off.insert(name.clone());
                }
                return self.manage(ctx, Management::Mcp { off: self.mcp_off.clone() });
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        self.follow_world(ctx);
        let look = &ctx.look;
        let words = &ctx.words;
        let items = self.items();
        let mut rows = Vec::new();
        paint::open_section(&mut rows, paint::section(words.where_places(), look));
        if self.focus.machines.is_empty() {
            rows.push(Row::new(quiet(ctx, words.where_none())));
        }
        let mut item = 0;
        for machine in &self.focus.machines {
            let name = Span::styled(machine.machine.to_string(), look.text(Role::Muted));
            let folders: Vec<Option<&String>> =
                if machine.folders.is_empty() { vec![None] } else { machine.folders.iter().map(Some).collect() };
            for folder in folders {
                let left = match folder {
                    Some(folder) => Line::from(vec![
                        Span::styled(folder.clone(), look.text(Role::Text)),
                        Span::raw("   "),
                        name.clone(),
                    ]),
                    None => Line::from(vec![
                        Span::styled(machine.machine.to_string(), look.text(Role::Text)),
                        Span::styled(format!("   {}", words.where_whole()), look.text(Role::Faint)),
                    ]),
                };
                rows.push(Row::new(left).item(item));
                item += 1;
            }
        }
        let next = Line::from(Span::styled(words.where_mcp_next(), look.text(Role::Faint)));
        paint::open_section(&mut rows, paint::section("MCP", look).right(next));
        match &self.servers {
            None => rows.push(Row::new(quiet(ctx, words.lines_reading()))),
            Some(servers) if servers.is_empty() => rows.push(Row::new(quiet(ctx, words.where_mcp_none()))),
            Some(servers) => {
                for server in servers {
                    let on = !self.mcp_off.contains(&server.name);
                    let (mark, role) = if on { ("•", Role::Alive) } else { ("◦", Role::Faint) };
                    let left = Line::from(vec![
                        Span::styled(format!("{mark}  "), look.text(role)),
                        Span::styled(server.name.clone(), look.text(if on { Role::Text } else { Role::Muted })),
                    ]);
                    let kind = match &server.server {
                        ListedServer::Remote(_) => words.where_mcp_remote().to_string(),
                        ListedServer::Command { machine, .. } => format!("{}  ·  {machine}", words.where_mcp_command()),
                        ListedServer::Unknown => words.where_mcp_unknown().to_string(),
                    };
                    let said = format!("{kind}   {}", if on { words.kit_on() } else { words.kit_off() });
                    rows.push(Row::new(left).right(Line::from(Span::styled(said, look.text(Role::Faint)))).item(item));
                    item += 1;
                }
            }
        }
        self.list.clamp(items.len());
        let mut crumbs = self.of.crumbs.clone();
        crumbs.push(words.where_title().to_string());
        // Where it lives, which nothing here changes.
        let right =
            Line::from(Span::styled(words.where_lives(self.of.address.machine.as_str()), look.text(Role::Muted)));
        let mut keys = vec![("a", words.where_key_add())];
        match items.get(self.list.selected) {
            Some(Under::Place(..)) => keys.push(("d", words.where_key_remove())),
            Some(Under::Server(_)) => keys.push(("Space", words.where_key_switch())),
            None => {}
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Machine(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Folder(_, pick)) => pick.draw(ctx, frame, area),
            None => {}
        }
    }
}
