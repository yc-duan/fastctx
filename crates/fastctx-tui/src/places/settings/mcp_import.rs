//! Bringing in MCP servers that other programs on a computer have
//! configured: Claude Desktop, each Claude Code and Codex login, Cursor,
//! the plugins a Claude Code login turned on. The computer says only their
//! names: what starts a command stays on it, and what reaches an address
//! is read there again for the account.

use std::collections::BTreeSet;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::access::Written;
use fastctx_types::mcp::{ImportCandidate, ImportKind, McpCall, McpReply, Source};
use fastctx_types::profile::{free_name, name_of};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::Who;
use super::mcp::ask;
use super::mcp_machines::Spot;
use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Chose, Item, Menu};
use crate::pages::{List, Sheet, field, quiet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::transcript::DOT;
use crate::view::{Ask, Got, View};

/// The dot of a server not ticked.
const HOLLOW: &str = "◦";

struct Candidate {
    found: ImportCandidate,
    /// The name it is brought in by.
    name: String,
    /// The account has a server of its name already.
    had: bool,
    ticked: bool,
}

enum Found {
    Asking,
    Read(Vec<Candidate>),
    Failed(String),
}

enum Came {
    Read(u32, Result<Vec<ImportCandidate>, String>),
    /// How many were brought in, and why the one after them was not.
    Imported(usize, Option<String>),
}

pub struct ImportPage {
    crumbs: Vec<String>,
    who: Who,
    /// The computers servers may be brought in from.
    spots: Vec<Spot>,
    machine: Option<Written>,
    /// The names the account's servers have.
    taken: Vec<String>,
    found: Found,
    /// Which reading the page shows: what an earlier one answers is let go.
    round: u32,
    list: List,
    pick: Option<Menu<usize>>,
    working: bool,
    said: Option<(String, bool)>,
}

/// A source as the list says it.
fn source_name(ctx: &Ctx, source: &Source) -> String {
    let last = |home: &str| home.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(home).to_string();
    match source {
        Source::ClaudeDesktop => "Claude Desktop".into(),
        Source::Cursor => "Cursor".into(),
        Source::ClaudeCode { home } => format!("Claude Code · {}", last(home)),
        Source::Codex { home } => format!("Codex · {}", last(home)),
        Source::ClaudePlugin { plugin, .. } => ctx.words.mcp_import_plugin(plugin),
    }
}

impl ImportPage {
    pub(super) fn new(mut crumbs: Vec<String>, who: Who, spots: Vec<Spot>, taken: Vec<String>, name: &str) -> Self {
        crumbs.push(name.to_string());
        let spots: Vec<Spot> = spots.into_iter().filter(|spot| spot.hands).collect();
        let machine = spots
            .iter()
            .find(|spot| spot.here)
            .or_else(|| spots.iter().find(|spot| spot.usable()))
            .map(|spot| spot.written.clone());
        Self {
            crumbs,
            who,
            spots,
            machine,
            taken,
            found: Found::Asking,
            round: 0,
            list: List::default(),
            pick: None,
            working: false,
            said: None,
        }
    }

    fn read(&mut self) -> Vec<Ask> {
        self.round += 1;
        self.found = Found::Asking;
        self.list = List::default();
        let Some(machine) = self.machine.clone() else { return Vec::new() };
        let (who, round) = (self.who.clone(), self.round);
        vec![Ask::new(move |world| async move {
            let read = match ask(&world, &who, McpCall::Candidates { machine: Some(machine) }).await {
                Ok(McpReply::Candidates { servers, .. }) => Ok(servers),
                Ok(other) => Err(format!("{other:?}")),
                Err(why) => Err(why),
            };
            Came::Read(round, read)
        })]
    }

    fn candidates(&self) -> &[Candidate] {
        match &self.found {
            Found::Read(candidates) => candidates,
            _ => &[],
        }
    }

    /// The candidates source by source, as each source first comes.
    fn sources(&self, ctx: &Ctx) -> Vec<(String, Vec<usize>)> {
        let mut sources: Vec<(String, Vec<usize>)> = Vec::new();
        for (at, candidate) in self.candidates().iter().enumerate() {
            let name = source_name(ctx, &candidate.found.source);
            match sources.iter_mut().find(|(one, _)| *one == name) {
                Some((_, ats)) => ats.push(at),
                None => sources.push((name, vec![at])),
            }
        }
        sources
    }

    /// The candidate the keys are on.
    fn under(&self, ctx: &Ctx) -> Option<usize> {
        self.sources(ctx).into_iter().flat_map(|(_, ats)| ats).nth(self.list.selected)
    }

    /// Brings in each ticked candidate in turn: one refused stops those
    /// after it.
    fn import(&mut self, ctx: &Ctx) -> Act {
        let Some(machine) = self.machine.clone() else { return Act::Stay };
        let ticked: Vec<(Source, String, String)> = self
            .candidates()
            .iter()
            .filter(|candidate| candidate.ticked)
            .map(|candidate| (candidate.found.source.clone(), candidate.found.name.clone(), candidate.name.clone()))
            .collect();
        if ticked.is_empty() {
            return Act::Stay;
        }
        self.working = true;
        self.said = Some((ctx.words.mcp_importing().to_string(), false));
        let who = self.who.clone();
        Act::Ask(Ask::new(move |world| async move {
            let mut done = 0;
            for (source, name, as_name) in ticked {
                let call = McpCall::Import { machine: machine.clone(), source, name, as_name };
                match ask(&world, &who, call).await {
                    Ok(McpReply::Kept { .. }) => done += 1,
                    Ok(other) => return Came::Imported(done, Some(format!("{other:?}"))),
                    Err(why) => return Came::Imported(done, Some(why)),
                }
            }
            Came::Imported(done, None)
        }))
    }
}

impl View for ImportPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        self.read()
    }

    fn typing(&self) -> bool {
        self.pick.is_some()
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Read(round, read) if round == self.round => {
                self.found = match read {
                    Ok(found) => {
                        // One of a name the account has is not ticked; two
                        // of one name from two programs are told apart.
                        let mut names: BTreeSet<String> = self.taken.iter().cloned().collect();
                        let candidates = found
                            .into_iter()
                            .map(|found| {
                                let had = self.taken.contains(&found.name);
                                let name = if had {
                                    found.name.clone()
                                } else {
                                    free_name(&found.name, "", |one| names.contains(one))
                                };
                                names.insert(name.clone());
                                let ticked = !had && name_of(&name).is_ok();
                                Candidate { found, name, had, ticked }
                            })
                            .collect();
                        Found::Read(candidates)
                    }
                    Err(why) => Found::Failed(why),
                };
            }
            Came::Read(..) => {}
            Came::Imported(_, None) => return Act::Back,
            Came::Imported(done, Some(why)) => {
                self.working = false;
                // Those brought in before the refusal are the account's now.
                if let Found::Read(candidates) = &mut self.found {
                    for candidate in candidates.iter_mut().filter(|candidate| candidate.ticked).take(done) {
                        candidate.ticked = false;
                        candidate.had = true;
                    }
                }
                let said =
                    format!("{}{}{}", words.mcp_import_failed(), words.colon(), crate::problem::said(&ctx.words, &why));
                self.said = Some((said, true));
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if let Some(menu) = &mut self.pick {
            match menu.key(&key) {
                Chose::Nothing => {}
                Chose::Left => self.pick = None,
                Chose::Took(at) => {
                    self.pick = None;
                    if let Some(spot) = self.spots.get(at) {
                        self.machine = Some(spot.written.clone());
                        return Act::All(self.read().into_iter().map(Act::Ask).collect());
                    }
                }
            }
            return Act::Stay;
        }
        if key.code == KeyCode::Esc || key.code == KeyCode::Backspace {
            return Act::Back;
        }
        let count = self.candidates().len();
        if self.list.key(&key, count) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.working {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Char(' ') => {
                if let Some(at) = self.under(ctx)
                    && let Found::Read(candidates) = &mut self.found
                    && let Some(candidate) = candidates.get_mut(at)
                    && name_of(&candidate.name).is_ok()
                {
                    candidate.ticked = !candidate.ticked;
                }
            }
            KeyCode::Enter => return self.import(ctx),
            KeyCode::Char('m') => {
                let items = self
                    .spots
                    .iter()
                    .enumerate()
                    .map(|(at, spot)| {
                        let off = (!spot.usable()).then(|| words.mcp_away().to_string());
                        Item::new(spot.shown(words.mcp_here(), words.mcp_away()), at).off(off)
                    })
                    .collect();
                self.pick = Some(Menu::new(words.mcp_import_from(), items));
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let faint = look.text(Role::Faint);
        let mut rows = Vec::new();
        let from = match &self.machine {
            Some(machine) => {
                let spot = self.spots.iter().find(|spot| spot.written == *machine);
                spot.map_or_else(|| machine.to_string(), |spot| spot.shown(words.mcp_here(), words.mcp_away()))
            }
            None => words.mcp_no_machine().to_string(),
        };
        rows.push(field(ctx, words.mcp_import_from(), vec![Span::styled(from, look.text(Role::Text))]));
        match &self.found {
            Found::Asking if self.machine.is_some() => {
                rows.push(Row::blank());
                rows.push(Row::new(quiet(ctx, words.mcp_import_reading())));
            }
            Found::Asking => {}
            Found::Failed(why) => {
                rows.push(Row::blank());
                rows.push(Row::new(wrong(ctx, text::first_line(why))));
            }
            Found::Read(candidates) if candidates.is_empty() => {
                rows.push(Row::blank());
                rows.push(Row::new(quiet(ctx, words.mcp_import_none())));
            }
            Found::Read(_) => {}
        }
        let mut item = 0;
        for (source, ats) in self.sources(ctx) {
            paint::open_section(&mut rows, paint::section(&source, look));
            for at in ats {
                let candidate = &self.candidates()[at];
                let dot = if candidate.ticked {
                    Span::styled(DOT, look.text(Role::Accent))
                } else {
                    Span::styled(HOLLOW, faint)
                };
                let name = look.text(if candidate.ticked { Role::Text } else { Role::Muted });
                let left = Line::from(vec![dot, Span::raw(" "), Span::styled(candidate.name.clone(), name)]);
                let kind = match candidate.found.kind {
                    ImportKind::Command => words.mcp_kind_command(),
                    ImportKind::Remote => words.mcp_kind_remote(),
                };
                let beside =
                    if candidate.had { format!("{kind} · {}", words.mcp_import_had()) } else { kind.to_string() };
                rows.push(Row::new(left).right(Line::from(Span::styled(beside, faint))).item(item));
                item += 1;
            }
        }
        self.list.clamp(item);
        let ticked = self.candidates().iter().filter(|candidate| candidate.ticked).count();
        let go = words.mcp_import_go(ticked);
        let mut keys: Vec<(&str, &str)> = Vec::new();
        if item > 0 && !self.working {
            keys.push(("Space", words.kit_tick()));
            if ticked > 0 {
                keys.push(("Enter", go.as_str()));
            }
        }
        if self.spots.len() > 1 {
            keys.push(("m", words.mcp_import_machine()));
        }
        keys.push(("Esc", words.kit_back()));
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right =
            Line::from(Span::styled(format!("{}  ·  {}", self.who.account, self.who.hub), look.text(Role::Muted)));
        let page = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
        if let Some(menu) = &mut self.pick {
            menu.draw(ctx, frame, area);
        }
    }
}
