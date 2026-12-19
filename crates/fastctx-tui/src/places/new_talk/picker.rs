//! The host choice stays visible above a filterable machine directory.
//! An inventory refresh follows the login, never the row number.

use super::{
    AGENTS, Chose, Ctx, Editor, Fact, Frame, KeyCode, KeyEvent, KeyModifiers, Line, Login, NewTalkPage, Position, Rect,
    Role, Row, Span, paint, text,
};
use crate::{
    kit::bar::bar,
    pages::{self, List, Sheet, quiet},
};
use ratatui::style::Modifier;

pub(super) struct Picker {
    choices: Vec<Login>,
    host: usize,
    find: Editor,
    list: List,
    shown: Vec<usize>,
    accepted: Option<Login>,
}

impl Picker {
    pub fn new(choices: Vec<Login>, selected: Option<&Login>) -> Self {
        let host = selected
            .and_then(|active| AGENTS.iter().position(|name| *name == active.facts.agent.as_str()))
            .unwrap_or(0);
        let mut result = Self {
            choices,
            host,
            find: Editor::single(),
            list: List::default(),
            shown: Vec::new(),
            accepted: selected.cloned(),
        };
        result.filter(selected);
        result
    }
    fn selected(&self) -> Option<&Login> {
        self.shown.get(self.list.selected).and_then(|i| self.choices.get(*i))
    }
    fn filter(&mut self, selected: Option<&Login>) {
        let query = self.find.text().to_lowercase();
        let choices = &self.choices;
        self.shown = choices
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                if row.facts.agent.as_str() != AGENTS[self.host] {
                    return None;
                }
                if !query.is_empty() {
                    let home = row.facts.home.as_ref().map(|home| home.dir.to_string_lossy()).unwrap_or_default();
                    let who = NewTalkPage::whose(&row.facts);
                    let searchable = format!("{} {who} {home}", row.machine).to_lowercase();
                    if !query.split_whitespace().all(|token| searchable.contains(token)) {
                        return None;
                    }
                }
                Some(i)
            })
            .collect();
        self.shown.sort_by_cached_key(|i| {
            let login = &choices[*i];
            (login.machine.to_string(), login.off.is_some(), login.home().is_some())
        });
        let chosen = selected.and_then(|choice| self.shown.iter().position(|i| choice.is(&choices[*i])));
        self.list.selected = chosen.or_else(|| self.shown.iter().position(|i| choices[*i].off.is_none())).unwrap_or(0);
    }
    pub fn refill(&mut self, choices: Vec<Login>) {
        let prior = self.selected().cloned();
        self.choices = choices;
        self.filter(prior.as_ref());
    }
    pub fn paste(&mut self, words: &str) {
        self.find.insert(&text::first_line(words));
        self.filter(None);
    }
    pub fn key(&mut self, key: &KeyEvent) -> Chose<Login> {
        let reverse =
            key.code == KeyCode::BackTab || key.code == KeyCode::Left || key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Esc => return Chose::Left,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right
                if self.find.is_empty() || matches!(key.code, KeyCode::Tab | KeyCode::BackTab) =>
            {
                self.host = (self.host + if reverse { AGENTS.len() - 1 } else { 1 }) % AGENTS.len();
                self.list = List::default();
                let accepted = self.accepted.clone();
                self.filter(accepted.as_ref());
            }
            KeyCode::Enter => {
                if let Some(login) = self.selected().filter(|row| row.off.is_none()) {
                    return Chose::Took(login.clone());
                }
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End => {
                self.list.key(key, self.shown.len());
            }
            _ => {
                let before = self.find.text().to_string();
                let _ = self.find.key(key);
                if self.find.text() != before {
                    self.filter(None);
                }
            }
        }
        Chose::Nothing
    }
    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let w = &ctx.words;
        let look = &ctx.look;
        let main = paint::column(area);
        let active = look.raised(Role::Accent).add_modifier(Modifier::BOLD);
        let mut tabs = Vec::new();
        for (i, name) in AGENTS.into_iter().enumerate() {
            let style = if i == self.host { active } else { look.text(Role::Muted) };
            tabs.push(Span::styled(format!(" {} ", w.agent(name)), style));
            tabs.push(Span::raw(" "));
        }
        paint::line(
            frame.buffer_mut(),
            main.x,
            area.y,
            main.width,
            &Line::from(tabs),
            &quiet(ctx, format!("{} {}", self.shown.len(), w.pick("个登录", "logins"))),
            false,
            look,
        );
        let content = Rect::new(area.x, area.y + 2, area.width, area.height.saturating_sub(2));
        let side = pages::sheet_width(content);
        let mut rows = Vec::new();
        let mut detail = Vec::new();
        let mut machine = None;
        let current = self.list.selected;
        for (at, index) in self.shown.iter().enumerate() {
            let row = &self.choices[*index];
            if machine != Some(&row.machine) {
                if machine.is_some() {
                    rows.push(Row::blank());
                }
                machine = Some(&row.machine);
                let here = ctx.world.as_ref().is_some_and(|world| world.here == row.machine.name);
                let heading = Row::new(pages::title(ctx, row.machine.to_string()));
                rows.push(if here { heading.right(quiet(ctx, w.pick("本机", "Here"))) } else { heading });
            }
            let same = self.accepted.as_ref().is_some_and(|login| login.is(row));
            let caption = login_name(ctx, row);
            let style = look.text(if row.off.is_some() { Role::Faint } else { Role::Text });
            let summary = row.off.map(str::to_string).unwrap_or_else(|| NewTalkPage::limits(ctx, &row.facts));
            let lead = Span::styled(if same { "• " } else { "  " }, look.text(Role::Accent));
            rows.push(Row::new(Line::from(vec![lead, Span::styled(caption, style)])).item(at));
            if !summary.is_empty() {
                rows.push(
                    Row::new(Line::from(Span::styled(
                        format!("  {summary}"),
                        look.text(if row.off.is_some() { Role::Caution } else { Role::Muted }),
                    )))
                    .item(at),
                );
            }
            if current == at {
                detail = details(ctx, row, side.unwrap_or_else(|| pages::width_beside(content)));
                if side.is_none() {
                    rows.append(&mut detail);
                }
            }
        }
        if self.shown.is_empty() {
            let label = if self.find.is_empty() {
                w.pick("没有此类登录，可在智能体页接入。", "No login here. Connect one under Agents.")
            } else {
                w.kit_none_found()
            };
            rows.push(Row::new(quiet(ctx, label)));
        }
        let page = Sheet {
            place: None,
            crumbs: Vec::new(),
            right: Line::default(),
            rows,
            keys: vec![
                ("Tab", w.pick("切换智能体", "Change host")),
                ("↑↓", w.kit_move()),
                ("Enter", w.kit_choose()),
                ("Esc", w.kit_close()),
            ],
            note: None,
        };
        pages::sheet_beside(ctx, frame, content, &page, &mut self.list, &detail);
        let search = Rect::new(main.x, area.y + 2, main.width.saturating_sub(3), 1);
        let title = if self.find.is_empty() {
            w.pick("搜索机器、账号或目录", "Find a computer, login or directory")
        } else {
            self.find.text()
        };
        let (line, caret) = self.find.layout(search.width.saturating_sub(2) as usize, look.text(Role::Text));
        let mut spans = vec![Span::styled("› ", look.text(Role::Accent))];
        if self.find.is_empty() {
            spans.push(Span::styled(title.to_string(), look.text(Role::Faint)));
        } else if let Some(visible) = line.get(caret.0) {
            spans.extend(visible.spans.clone());
        }
        text::Layout::default().write_line(frame.buffer_mut(), search, &Line::from(spans));
        frame.set_cursor_position(Position::new(
            (search.x + 2 + caret.1 as u16).min(search.right().saturating_sub(1)),
            search.y,
        ));
    }
}

fn login_name(ctx: &Ctx, row: &Login) -> String {
    if let Some((_, owner)) = &row.assists {
        return ctx.words.assisting_choice(&row.machine.to_string(), owner.as_deref(), row.facts.agent.as_str());
    }
    let named = NewTalkPage::whose(&row.facts);
    if !named.is_empty() {
        return named;
    }
    row.home()
        .and_then(|home| home.file_name().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| ctx.words.pick("默认登录", "Default login").to_string())
}

pub(super) fn details(ctx: &Ctx, row: &Login, width: usize) -> Vec<Row> {
    let w = &ctx.words;
    let look = &ctx.look;
    let mut rows = vec![Row::new(pages::title(ctx, login_name(ctx, row)))];
    if let Some(home) = &row.facts.home {
        rows.extend(
            text::wrap_plain(&home.dir.display().to_string(), look.text(Role::Faint), width).into_iter().map(Row::new),
        );
    }
    if let Some(reason) = row.off {
        rows.push(Row::new(Span::styled(reason, look.text(Role::Caution))));
        return rows;
    }
    rows.push(Row::blank());
    let limits = match &row.facts.limits {
        Fact::Known { value } if !value.windows.is_empty() => value,
        _ => {
            rows.push(Row::new(quiet(ctx, w.pick("暂无额度读数", "No quota reading"))));
            return rows;
        }
    };
    rows.push(
        Row::new(pages::title(ctx, w.pick("已用额度", "Usage")))
            .right(quiet(ctx, w.read_ago(&w.ago(limits.observed_at, ctx.now)))),
    );
    for window in &limits.windows {
        let name = w.model_window(row.facts.agent.as_str(), &window.name, window.minutes);
        let reset = window.resets_at.is_some_and(|at| at <= ctx.now);
        let label = if reset { w.limit_reset().into() } else { format!("{:.1}%", f64::from(window.used_tenths) / 10.) };
        rows.push(
            Row::new(quiet(ctx, name))
                .right(Span::styled(label, look.text(if reset { Role::Faint } else { Role::Text }))),
        );
        if !reset {
            let meter =
                Line::from(bar(ctx, f64::from(window.used_tenths) / 1000.0, width.saturating_sub(15).clamp(4, 25)));
            let ends = window.resets_at.map(|at| crate::words::clock(at, ctx.now)).unwrap_or_default();
            rows.push(Row::new(meter).right(quiet(ctx, ends)));
        }
    }
    if row.facts.agent.as_str() == "antigravity" {
        rows.push(Row::new(quiet(ctx, w.pick("官方未提供账号标识", "Account identity unavailable"))));
    }
    rows
}
