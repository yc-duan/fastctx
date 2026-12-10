//! What rises from the foot of the screen over a page: a list to choose
//! from, narrowed by what is typed; and a question asked before something
//! not easily taken back. A hairline lies over it, and the page above it
//! steps back a shade and stays in view.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::find;
use crate::app::Ctx;
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::paint::{self, Row};
use crate::text;

/// One thing to choose in a menu.
pub struct Item<T> {
    pub name: String,
    /// Said beside it, quieter: what it is, or where.
    pub about: String,
    /// The key that takes it at once, in a menu with no box to type in.
    pub key: Option<char>,
    pub value: T,
    /// Why it cannot be taken now: it is listed, dimmed, and says so.
    pub off: Option<String>,
    /// What it does is not taken back.
    pub grave: bool,
    /// The group it opens, said over it.
    pub group: Option<String>,
    /// What else finds it, not shown: an id, another name.
    pub also: String,
}

impl<T> Item<T> {
    pub fn new(name: impl Into<String>, value: T) -> Self {
        Self {
            name: name.into(),
            about: String::new(),
            key: None,
            value,
            off: None,
            grave: false,
            group: None,
            also: String::new(),
        }
    }

    pub fn about(mut self, about: impl Into<String>) -> Self {
        self.about = about.into();
        self
    }

    /// The key that takes it. `j` and `k` move through a menu and take
    /// nothing.
    pub fn key(mut self, key: char) -> Self {
        self.key = Some(key);
        self
    }

    pub fn off(mut self, why: Option<String>) -> Self {
        self.off = why;
        self
    }

    pub fn grave(mut self) -> Self {
        self.grave = true;
        self
    }

    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    pub fn also(mut self, also: impl Into<String>) -> Self {
        self.also = also.into();
        self
    }
}

/// What a key did in a menu.
pub enum Chose<T> {
    Nothing,
    /// The menu was left with nothing chosen.
    Left,
    Took(T),
}

/// A list to choose one thing from.
pub struct Menu<T> {
    title: String,
    /// Said under the title, before what is chosen from: what is asked.
    said: Vec<Line<'static>>,
    items: Vec<Item<T>>,
    /// The box that narrows the items; without it they are taken by their
    /// keys.
    find: Option<Editor>,
    /// The items that answer what is typed, the best first.
    shown: Vec<usize>,
    selected: usize,
    top: usize,
}

impl<T: Clone> Menu<T> {
    pub fn new(title: impl Into<String>, items: Vec<Item<T>>) -> Self {
        let shown = (0..items.len()).collect();
        Self { title: title.into(), said: Vec::new(), items, find: None, shown, selected: 0, top: 0 }
    }

    /// With `said` under the title: as much of it as leaves room for what
    /// is chosen from.
    pub fn saying(mut self, said: Vec<Line<'static>>) -> Self {
        self.said = said;
        self
    }

    /// With a box to type in, which narrows the items.
    pub fn finding(mut self) -> Self {
        self.find = Some(Editor::single());
        self
    }

    /// Opens on the item whose value answers `is`.
    pub fn on(mut self, is: impl Fn(&T) -> bool) -> Self {
        if let Some(at) = self.shown.iter().position(|&item| is(&self.items[item].value)) {
            self.selected = at;
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// The items anew, as what they list changed; the one selected stays
    /// where its name still is.
    pub fn refill(&mut self, items: Vec<Item<T>>) {
        let name = self.shown.get(self.selected).map(|&item| self.items[item].name.clone());
        self.items = items;
        self.narrow();
        if let Some(at) = name.and_then(|name| self.shown.iter().position(|&item| self.items[item].name == name)) {
            self.selected = at;
        }
    }

    fn narrow(&mut self) {
        let query = self.find.as_ref().map(|find| find.text().to_string()).unwrap_or_default();
        let texts: Vec<String> =
            self.items.iter().map(|item| format!("{} {} {}", item.name, item.about, item.also)).collect();
        self.shown = find::among(&query, texts.iter().map(String::as_str));
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(find) = &mut self.find {
            find.insert(&text::first_line(text));
            self.selected = 0;
            self.narrow();
        }
    }

    pub fn key(&mut self, key: &KeyEvent) -> Chose<T> {
        let last = self.shown.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => {
                // What was typed is let go first, then the menu.
                if let Some(find) = &mut self.find
                    && !find.is_empty()
                {
                    find.clear();
                    self.narrow();
                    return Chose::Nothing;
                }
                return Chose::Left;
            }
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(8),
            KeyCode::PageDown => self.selected = (self.selected + 8).min(last),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            KeyCode::Enter => return self.take(self.selected),
            KeyCode::Char(c)
                if self.find.is_none() && !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                match c {
                    'k' => self.selected = self.selected.saturating_sub(1),
                    'j' => self.selected = (self.selected + 1).min(last),
                    _ => {
                        if let Some(at) = self.shown.iter().position(|&item| self.items[item].key == Some(c)) {
                            self.selected = at;
                            return self.take(at);
                        }
                    }
                }
            }
            _ => {
                if let Some(find) = &mut self.find
                    && !matches!(find.key(key), Edit::Unhandled | Edit::Enter)
                {
                    self.selected = 0;
                    self.narrow();
                }
            }
        }
        Chose::Nothing
    }

    fn take(&self, at: usize) -> Chose<T> {
        match self.shown.get(at).map(|&item| &self.items[item]) {
            Some(item) if item.off.is_none() => Chose::Took(item.value.clone()),
            _ => Chose::Nothing,
        }
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut rows = Vec::new();
        let mut group: Option<&str> = None;
        let narrowed = self.find.as_ref().is_some_and(|find| !find.is_empty());
        for (at, &item) in self.shown.iter().enumerate() {
            let item = &self.items[item];
            // Groups are said while nothing narrows the items: narrowed, the
            // best answer comes first whatever its group.
            if !narrowed && item.group.is_some() && item.group.as_deref() != group {
                if !rows.is_empty() {
                    rows.push(Row::blank());
                }
                group = item.group.as_deref();
                rows.push(Row::new(Span::styled(group.unwrap_or_default().to_string(), look.text(Role::Faint))));
            }
            let style = if item.off.is_some() {
                look.text(Role::Faint)
            } else if item.grave {
                look.text(Role::Wrong)
            } else {
                look.text(Role::Text)
            };
            let mut left = Vec::new();
            if let Some(key) = item.key {
                left.push(Span::styled(format!("{key}  "), look.text(Role::Muted)));
            }
            left.push(Span::styled(item.name.clone(), style));
            let right = item.off.clone().unwrap_or_else(|| item.about.clone());
            rows.push(Row::new(Line::from(left)).right(Span::styled(right, look.text(Role::Faint))).item(at));
        }
        if self.shown.is_empty() {
            rows.push(Row::new(Span::styled(words.kit_none_found(), look.text(Role::Faint))));
        }
        // What is said keeps to the room the panel has beyond its title
        // and a few of the items; cut, its last line says so.
        let width = paint::column(area).width as usize;
        let mut said: Vec<Line<'static>> = self.said.iter().map(|line| paint::fit_line(line, width)).collect();
        let most = (area.height as usize * 3 / 5).saturating_sub(8 + rows.len().min(6)).max(1);
        if said.len() > most {
            said.truncate(most.saturating_sub(1));
            said.push(Line::from(Span::styled("…", look.text(Role::Faint))));
        }
        let head = usize::from(!self.title.is_empty()) + said.len() + usize::from(self.find.is_some());
        let shape = shape(area, head as u16, rows.len() as u16);
        rise(ctx, frame, area, &shape);
        let buffer = frame.buffer_mut();
        let mut y = shape.head.y;
        if !self.title.is_empty() {
            let title =
                Line::from(Span::styled(self.title.clone(), look.text(Role::Text).add_modifier(Modifier::BOLD)));
            paint::line(buffer, shape.head.x, y, shape.head.width, &title, &Line::default(), false, look);
            y += 1;
        }
        for line in &said {
            paint::line(buffer, shape.head.x, y, shape.head.width, line, &Line::default(), false, look);
            y += 1;
        }
        let mut caret = None;
        if let Some(find) = &self.find {
            let mut spans = vec![Span::styled("› ", look.text(Role::Accent))];
            if find.is_empty() {
                spans.push(Span::styled(words.kit_find(), look.text(Role::Faint)));
            } else {
                spans.push(Span::styled(find.text().to_string(), look.text(Role::Text)));
            }
            paint::line(buffer, shape.head.x, y, shape.head.width, &Line::from(spans), &Line::default(), false, look);
            let (_, at) = find.layout(shape.head.width.saturating_sub(2) as usize, look.text(Role::Text));
            caret = Some(Position::new(shape.head.x + 2 + at.1 as u16, y));
        }
        let height = shape.body.height as usize;
        if let Some((first, last)) = paint::item_rows(&rows, self.selected) {
            // A group's name comes into view with its first item.
            let first = if first > 0 && rows[first - 1].item.is_none() { first - 1 } else { first };
            self.top = paint::keep_in_view(self.top, first, last, height);
        }
        self.top = self.top.min(rows.len().saturating_sub(height));
        let selected = (!self.shown.is_empty()).then_some(self.selected);
        paint::rows(buffer, shape.body, &rows, self.top, selected, look);
        let keys = [("Enter", words.kit_choose()), ("↑ ↓", words.kit_move()), ("Esc", words.kit_close())];
        paint::footer(buffer, shape.keys, look, &keys);
        settle(ctx, frame, &shape);
        if let Some(at) = caret {
            frame.set_cursor_position(at);
        }
    }
}

/// What a key did to a question.
pub enum Answer {
    Nothing,
    /// The question was left, and nothing is done.
    Left,
    /// It is to be done.
    Go,
}

/// A question asked before something is done: what will happen said
/// plainly, one key to do it and one to leave. It stays up while the thing
/// is done, and says what went wrong where it could not be.
pub struct Confirm {
    title: String,
    what: String,
    go: String,
    grave: bool,
    /// What must be typed first, where the thing is grave enough.
    typed: Option<(String, Editor)>,
    working: bool,
    wrong: Option<String>,
}

impl Confirm {
    pub fn new(title: impl Into<String>, what: impl Into<String>, go: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            what: what.into(),
            go: go.into(),
            grave: false,
            typed: None,
            working: false,
            wrong: None,
        }
    }

    /// What it does is not taken back.
    pub fn grave(mut self) -> Self {
        self.grave = true;
        self
    }

    /// `name` must be typed before it is done.
    pub fn typing(mut self, name: impl Into<String>) -> Self {
        self.typed = Some((name.into(), Editor::single()));
        self
    }

    /// It is being done: the keys wait.
    pub fn working(&mut self) {
        self.working = true;
        self.wrong = None;
    }

    /// It could not be done, and why; the question stands to be tried again.
    pub fn failed(&mut self, why: impl Into<String>) {
        self.working = false;
        self.wrong = Some(why.into());
    }

    pub fn paste(&mut self, text: &str) {
        if let Some((_, typed)) = &mut self.typed {
            typed.insert(&text::first_line(text));
        }
    }

    pub fn key(&mut self, key: &KeyEvent) -> Answer {
        if self.working {
            return Answer::Nothing;
        }
        match key.code {
            KeyCode::Esc => Answer::Left,
            KeyCode::Enter => match &self.typed {
                Some((name, typed)) if typed.text().trim() != name => Answer::Nothing,
                _ => Answer::Go,
            },
            _ => {
                if let Some((_, typed)) = &mut self.typed {
                    typed.key(key);
                }
                Answer::Nothing
            }
        }
    }

    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = paint::column(area).width as usize;
        let mut rows: Vec<Row> =
            text::wrap_plain(&self.what, look.text(Role::Muted), width).into_iter().map(Row::new).collect();
        let mut field = None;
        if let Some((name, typed)) = &self.typed {
            rows.push(Row::blank());
            rows.push(Row::new(Span::styled(words.kit_type_to_confirm(name), look.text(Role::Faint))));
            field = Some((rows.len(), typed.text().to_string()));
            rows.push(Row::new(Line::from(vec![
                Span::styled("› ", look.text(Role::Accent)),
                Span::styled(typed.text().to_string(), look.text(Role::Text)),
            ])));
        }
        if self.working {
            rows.push(Row::blank());
            rows.push(Row::new(Span::styled(words.kit_working(), look.text(Role::Faint))));
        } else if let Some(wrong) = &self.wrong {
            rows.push(Row::blank());
            for line in text::wrap_plain(wrong, look.text(Role::Wrong), width) {
                rows.push(Row::new(line));
            }
        }
        let shape = shape(area, 1, rows.len() as u16);
        rise(ctx, frame, area, &shape);
        let buffer = frame.buffer_mut();
        let role = if self.grave { Role::Wrong } else { Role::Text };
        let title = Line::from(Span::styled(self.title.clone(), look.text(role).add_modifier(Modifier::BOLD)));
        paint::line(buffer, shape.head.x, shape.head.y, shape.head.width, &title, &Line::default(), false, look);
        let top = rows.len().saturating_sub(shape.body.height as usize);
        paint::rows(buffer, shape.body, &rows, top, None, look);
        let keys = [("Enter", self.go.as_str()), ("Esc", words.kit_cancel())];
        paint::footer(buffer, shape.keys, look, if self.working { &keys[..0] } else { &keys });
        settle(ctx, frame, &shape);
        if let Some((row, typed)) = field
            && row >= top
            && !self.working
        {
            frame.set_cursor_position(Position::new(
                shape.body.x + 2 + text::width(&typed) as u16,
                shape.body.y + (row - top) as u16,
            ));
        }
    }
}

/// Where a panel's parts lie.
pub struct Shape {
    /// The whole of it, from its hairline to the screen's foot.
    pub all: Rect,
    pub head: Rect,
    pub body: Rect,
    pub keys: Rect,
}

/// A panel over the foot of `area`: its hairline, `head` lines said first,
/// as many of `body` lines as there is room for, then its keys. It takes at
/// most three fifths of the screen.
pub fn shape(area: Rect, head: u16, body: u16) -> Shape {
    let column = paint::column(area);
    // The hairline, a blank line, the head and a blank line under it where
    // there is one, the body, a blank line, the keys, a blank line.
    let chrome = 2 + if head > 0 { head + 1 } else { 0 } + 3;
    let most = (area.height * 3 / 5).max(chrome + 3).min(area.height);
    let body = body.min(most.saturating_sub(chrome)).max(1);
    let height = (chrome + body).min(area.height);
    let top = area.bottom().saturating_sub(height);
    let head_y = top + 2;
    let body_y = head_y + if head > 0 { head + 1 } else { 0 };
    Shape {
        all: Rect { x: area.x, y: top, width: area.width, height },
        head: Rect { y: head_y, height: head, ..column },
        body: Rect { y: body_y, height: body, ..column },
        keys: Rect { y: area.bottom().saturating_sub(2), height: 1, ..column },
    }
}

/// Lets the page above step back and lays the panel's ground: a sheet, half
/// a row of it at its top.
pub fn rise(ctx: &Ctx, frame: &mut Frame, area: Rect, shape: &Shape) {
    let look = &ctx.look;
    let buffer = frame.buffer_mut();
    paint::dim(buffer, Rect { height: shape.all.y.saturating_sub(area.y), ..area }, look);
    paint::ground(buffer, shape.all, look);
    let Some(ground) = look.color(Role::Sheet) else {
        // Without a colour for its ground, a hairline tells where it begins.
        let column = paint::column(area);
        let rule = Line::from(Span::styled("─".repeat(column.width as usize), look.text(Role::Rule)));
        text::Layout::default().write_line(buffer, Rect { y: shape.all.y, height: 1, ..column }, &rule);
        return;
    };
    let edge = Line::from(Span::styled("▄".repeat(shape.all.width as usize), look.text(Role::Ground).fg(ground)));
    text::Layout::default().write_line(buffer, Rect { height: 1, ..shape.all }, &edge);
    let under = Rect { y: shape.all.y + 1, height: shape.all.height.saturating_sub(1), ..shape.all };
    paint::fill(buffer, under, look.on(Role::Text, Role::Sheet));
}

/// Lays what was drawn on the panel on its ground, once all of it is drawn.
pub fn settle(ctx: &Ctx, frame: &mut Frame, shape: &Shape) {
    let under = Rect { y: shape.all.y + 1, height: shape.all.height.saturating_sub(1), ..shape.all };
    paint::reground(frame.buffer_mut(), under, &ctx.look, Role::Sheet);
}
