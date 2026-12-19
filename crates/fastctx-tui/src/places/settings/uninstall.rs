//! Taking Fastctx off this computer (the settings' 卸载): the two ways and
//! what each takes away and keeps, as the uninstaller itself lists them;
//! then this interface closes and the uninstaller runs in its terminal, for
//! it ends every Fastctx program here, this one among them (`crate::then`).

use std::process::Stdio;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::uninstall::{Item, Plan};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Sheet, led, quiet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::then::Then;
use crate::view::{Ask, Got, View};

struct Came {
    everything: bool,
    plan: Result<Box<Plan>, String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Keep,
    Erase,
    Go,
    /// A line of what it does, to read down to.
    Line(usize),
}

pub(super) struct UninstallPage {
    crumbs: Vec<String>,
    /// What keeping the data does, and what removing everything does.
    plans: [Option<Result<Box<Plan>, String>>; 2],
    everything: bool,
    list: List,
    sure: Option<Confirm>,
}

/// What the uninstaller would do, as it lists it: changes nothing.
fn plan(everything: bool) -> Result<Plan, String> {
    let places = fastctx_install::apply::Places::here().map_err(|error| error.to_string())?;
    let installed = fastctx_install::renewal::installed(&places.root);
    let program = if installed.is_file() { installed } else { places.fastctx };
    let mut command = std::process::Command::new(program);
    command.args(["uninstall", "plan", "--json"]);
    if everything {
        command.arg("--everything");
    }
    let output = command.stdin(Stdio::null()).output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.trim();
        return Err(if said.is_empty() { output.status.to_string() } else { text::first_line(said) });
    }
    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}

/// A path as people read it, without the prefix Windows gives long paths.
fn shown(path: &str) -> &str {
    path.strip_prefix(r"\\?\").unwrap_or(path)
}

/// One item: what it is, where, and why it stays where it does.
fn item_line(ctx: &Ctx, item: &Item, why: Option<&str>, width: usize) -> Line<'static> {
    let look = &ctx.look;
    let named = ctx.words.removal_kind(&item.kind).map(str::to_string).unwrap_or_else(|| item.what.clone());
    let mut spans = vec![Span::styled(format!("  {named}"), look.text(Role::Text))];
    let mut used = text::width(&named) + 2;
    if let Some(why) = why {
        spans.push(Span::styled(format!("  {why}"), look.text(Role::Faint)));
        used += text::width(why) + 2;
    }
    if let Some(location) = &item.location {
        let room = width.saturating_sub(used + 2);
        if room >= 8 {
            spans.push(Span::styled(format!("  {}", text::fit(shown(location), room)), look.text(Role::Faint)));
        }
    }
    Line::from(spans)
}

impl UninstallPage {
    pub(super) fn new(crumbs: Vec<String>) -> Self {
        Self { crumbs, plans: [None, None], everything: false, list: List::default(), sure: None }
    }

    fn plan(&self) -> Option<&Plan> {
        match &self.plans[usize::from(self.everything)] {
            Some(Ok(plan)) => Some(plan),
            _ => None,
        }
    }

    /// The lines of what the way chosen does: each item removed, a group's
    /// name over its items, then each kept.
    fn lines(&self, ctx: &Ctx, width: usize) -> Vec<Line<'static>> {
        let words = &ctx.words;
        let Some(plan) = self.plan() else { return Vec::new() };
        let mut lines = Vec::new();
        let mut groups: Vec<&'static str> = Vec::new();
        for item in &plan.steps {
            let group = words.removal_group(&item.kind);
            if !groups.contains(&group) {
                groups.push(group);
            }
        }
        for group in groups {
            lines.push(Line::from(Span::styled(group.to_string(), ctx.look.text(Role::Muted))));
            for item in plan.steps.iter().filter(|item| words.removal_group(&item.kind) == group) {
                let mut line = item_line(ctx, item, None, width);
                if item.admin {
                    line.spans.push(Span::styled(format!("  {}", words.removal_admin()), ctx.look.text(Role::Caution)));
                }
                lines.push(line);
            }
        }
        if !plan.keeps.is_empty() {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(words.removal_stays().to_string(), ctx.look.text(Role::Muted))));
            for item in &plan.keeps {
                lines.push(item_line(ctx, item, words.removal_left_why(&item.kind), width));
            }
        }
        lines
    }

    fn spots(&self, ctx: &Ctx, width: usize) -> Vec<Spot> {
        let mut spots = vec![Spot::Keep, Spot::Erase];
        if self.plan().is_some() {
            spots.push(Spot::Go);
        }
        spots.extend((0..self.lines(ctx, width).len()).map(Spot::Line));
        spots
    }
}

impl View for UninstallPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        [false, true]
            .into_iter()
            .map(|everything| {
                Ask::new(move |_world| async move {
                    let planned = tokio::task::spawn_blocking(move || plan(everything)).await;
                    let plan = planned.map_err(|error| error.to_string()).and_then(|plan| plan).map(Box::new);
                    Came { everything, plan }
                })
            })
            .collect()
    }

    fn typing(&self) -> bool {
        self.sure.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, text: String) -> Act {
        if let Some(confirm) = &mut self.sure {
            confirm.paste(&text);
        }
        Act::Stay
    }

    fn got(&mut self, _ctx: &Ctx, got: Got) -> Act {
        if let Ok(came) = got.downcast::<Came>() {
            self.plans[usize::from(came.everything)] = Some(came.plan);
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if let Some(confirm) = &mut self.sure {
            match confirm.key(&key) {
                Answer::Nothing => {}
                Answer::Left => self.sure = None,
                Answer::Go => {
                    confirm.working();
                    let Some(plan) = self.plan() else { return Act::Stay };
                    return Act::Finish(Then::Uninstall(Box::new(plan.clone())));
                }
            }
            return Act::Stay;
        }
        let words = &ctx.words;
        let spots = self.spots(ctx, 80);
        if self.list.key(&key, spots.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter | KeyCode::Char(' ') => {
                match spots.get(self.list.selected) {
                    Some(Spot::Keep) => self.everything = false,
                    Some(Spot::Erase) => self.everything = true,
                    Some(Spot::Go) if key.code == KeyCode::Enter => {
                        let Some(plan) = self.plan() else { return Act::Stay };
                        let mut what = words.removal_finish_what().to_string();
                        if self.everything {
                            what = format!("{} {what}", words.removal_erase_more());
                        }
                        let mut confirm =
                            Confirm::new(words.removal_finish(), what, words.removal_go(self.everything)).grave();
                        // Removing a hub's every account and machine waits for its
                        // network's name.
                        if self.everything
                            && let Some(hub) = &plan.hub
                        {
                            confirm = confirm.typing(hub.name.clone());
                        }
                        self.sure = Some(confirm);
                    }
                    _ => {}
                }
                Act::Stay
            }
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = paint::frame(area).body.width as usize;
        let spots = self.spots(ctx, width);
        self.list.clamp(spots.len());
        let item = |spot: Spot| spots.iter().position(|one| *one == spot);
        let mut rows = Vec::new();
        paint::open_section(&mut rows, paint::section(words.removal_way(), look));
        for (spot, everything, name, what) in [
            (Spot::Keep, false, words.removal_keep(), words.removal_keep_what()),
            (Spot::Erase, true, words.removal_erase(), words.removal_erase_what()),
        ] {
            let chosen = self.everything == everything;
            let mark = if chosen { "• " } else { "◦ " };
            let name = vec![
                Span::styled(mark.to_string(), look.text(if chosen { Role::Accent } else { Role::Faint })),
                Span::styled(name.to_string(), look.text(Role::Text)),
            ];
            let shown = led(ctx, name, Span::styled(what.to_string(), look.text(Role::Faint)), width);
            rows.push(match item(spot) {
                Some(at) => shown.item(at),
                None => shown,
            });
        }
        let more = if self.everything { words.removal_erase_more() } else { words.removal_keep_more() };
        rows.extend(text::wrap_plain(more, look.text(Role::Faint), width).into_iter().map(Row::new));
        match &self.plans[usize::from(self.everything)] {
            None => rows.push(Row::new(quiet(ctx, words.removal_planning()))),
            Some(Err(why)) => {
                rows.push(Row::new(wrong(ctx, words.removal_failed())));
                rows.push(Row::new(quiet(ctx, why.clone())));
            }
            Some(Ok(plan)) => {
                let mut warnings: Vec<(String, Role)> = Vec::new();
                if self.everything
                    && let Some(hub) = &plan.hub
                {
                    warnings.push((words.removal_hub_warn(&hub.name), Role::Wrong));
                }
                if let Some(managed) = &plan.managed {
                    warnings.push((words.removal_managed(&managed.owner, &managed.hub), Role::Caution));
                }
                if let Some(other) = &plan.other {
                    // The version it reports names the program too.
                    let version = other.version.as_deref().map(|version| version.trim_start_matches("fastctx ").trim());
                    warnings.push((words.removal_other(shown(&other.path), version), Role::Faint));
                }
                if !warnings.is_empty() {
                    rows.push(Row::blank());
                }
                for (said, role) in warnings {
                    rows.extend(text::wrap_plain(&said, look.text(role), width).into_iter().map(Row::new));
                }
                rows.push(Row::blank());
                let go = words.removal_go(self.everything);
                let role = if self.everything { Role::Wrong } else { Role::Text };
                let shown = Row::new(Line::from(Span::styled(
                    go.to_string(),
                    look.text(role).add_modifier(ratatui::style::Modifier::BOLD),
                )));
                rows.push(match item(Spot::Go) {
                    Some(at) => shown.item(at),
                    None => shown,
                });
                paint::open_section(&mut rows, paint::section(words.removal_goes(), look));
                for (at, line) in self.lines(ctx, width).into_iter().enumerate() {
                    let shown = Row::new(line);
                    rows.push(match item(Spot::Line(at)) {
                        Some(at) => shown.item(at),
                        None => shown,
                    });
                }
            }
        }
        let mut keys: Vec<(&str, &str)> = vec![("Enter", words.kit_change())];
        keys.push(("Esc", words.kit_back()));
        let mut crumbs = self.crumbs.clone();
        crumbs.push(words.here_uninstall().to_string());
        let page = Sheet { place: None, crumbs, right: Line::default(), rows, keys, note: None };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
        if let Some(confirm) = &mut self.sure {
            confirm.draw(ctx, frame, area);
        }
    }
}
