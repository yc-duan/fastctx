//! A few answers asked together: each a line of its own, its name on the
//! left and what is answered beside it; typed, chosen from several with the
//! arrows, or ticked. The last one's Enter sends them. Drawn as a page of
//! its own, or risen from the screen's foot where the answers are few.

use std::borrow::Cow;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::panel;
use crate::app::Ctx;
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::paint::{self, Row};
use crate::text;

/// How one answer is given.
pub enum Kind {
    /// Typed on one line.
    Text(Editor),
    /// Typed on as many lines as it takes.
    Lines(Editor),
    /// Typed, and shown as dots.
    Secret(Editor),
    /// One of several: what is shown, and the value it stands for.
    Choice { options: Vec<(String, String)>, index: usize },
    /// Any of several, ticked or not: what is shown, its value, whether it
    /// is ticked; `at` is the one the keys are on.
    Ticks { options: Vec<(String, String, bool)>, at: usize },
    /// On or off.
    Toggle(bool),
    /// Said, not asked.
    Said(String),
}

pub struct Field {
    pub id: Cow<'static, str>,
    pub label: String,
    /// Said under it while the keys are on it.
    pub hint: Option<String>,
    pub kind: Kind,
    /// It must be answered before the form is sent.
    pub needed: bool,
}

impl Field {
    fn new(id: impl Into<Cow<'static, str>>, label: impl Into<String>, kind: Kind) -> Self {
        Self { id: id.into(), label: label.into(), hint: None, kind, needed: false }
    }

    pub fn text(id: impl Into<Cow<'static, str>>, label: impl Into<String>, value: &str) -> Self {
        Self::new(id, label, Kind::Text(Editor::single().with(value)))
    }

    pub fn lines(id: impl Into<Cow<'static, str>>, label: impl Into<String>, value: &str) -> Self {
        Self::new(id, label, Kind::Lines(Editor::multi().with(value)))
    }

    pub fn secret(id: impl Into<Cow<'static, str>>, label: impl Into<String>) -> Self {
        Self::new(id, label, Kind::Secret(Editor::single()))
    }

    /// One of `options` (shown, value), opening on the one whose value is
    /// `chosen`.
    pub fn choice(
        id: impl Into<Cow<'static, str>>,
        label: impl Into<String>,
        options: Vec<(String, String)>,
        chosen: &str,
    ) -> Self {
        let index = options.iter().position(|(_, value)| value == chosen).unwrap_or(0);
        Self::new(id, label, Kind::Choice { options, index })
    }

    pub fn ticks(
        id: impl Into<Cow<'static, str>>,
        label: impl Into<String>,
        options: Vec<(String, String, bool)>,
    ) -> Self {
        Self::new(id, label, Kind::Ticks { options, at: 0 })
    }

    pub fn toggle(id: impl Into<Cow<'static, str>>, label: impl Into<String>, on: bool) -> Self {
        Self::new(id, label, Kind::Toggle(on))
    }

    pub fn said(id: impl Into<Cow<'static, str>>, label: impl Into<String>, said: impl Into<String>) -> Self {
        Self::new(id, label, Kind::Said(said.into()))
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn needed(mut self) -> Self {
        self.needed = true;
        self
    }

    fn asked(&self) -> bool {
        !matches!(self.kind, Kind::Said(_))
    }

    /// What is answered, as text: what was typed, the value chosen, the
    /// values ticked with commas between, `true` or nothing.
    fn value(&self) -> String {
        match &self.kind {
            Kind::Text(editor) | Kind::Lines(editor) | Kind::Secret(editor) => editor.text().to_string(),
            Kind::Choice { options, index } => options.get(*index).map(|(_, value)| value.clone()).unwrap_or_default(),
            Kind::Ticks { options, .. } => options
                .iter()
                .filter(|(_, _, on)| *on)
                .map(|(_, value, _)| value.as_str())
                .collect::<Vec<_>>()
                .join(","),
            Kind::Toggle(on) => {
                if *on {
                    "true".into()
                } else {
                    String::new()
                }
            }
            Kind::Said(said) => said.clone(),
        }
    }
}

/// What a key did to a form.
pub enum Formed {
    Nothing,
    /// The form was left unsent.
    Left,
    /// Its answers are to be sent.
    Send,
}

pub struct Form {
    pub title: String,
    /// What sending it does, said beside the last field's Enter.
    finish: String,
    pub fields: Vec<Field>,
    focus: usize,
    top: usize,
    /// Said at its foot: what is being done, or what is wrong with an
    /// answer.
    note: Option<(String, bool)>,
    working: bool,
    /// The answers as it opened, to tell whether any was changed.
    opened: Vec<String>,
}

impl Form {
    pub fn new(title: impl Into<String>, finish: impl Into<String>, fields: Vec<Field>) -> Self {
        let opened = fields.iter().map(Field::value).collect();
        let focus = fields.iter().position(Field::asked).unwrap_or(0);
        Self { title: title.into(), finish: finish.into(), fields, focus, top: 0, note: None, working: false, opened }
    }

    fn field(&self, id: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.id == id)
    }

    /// What was typed or chosen in `id`, its ends trimmed.
    pub fn text(&self, id: &str) -> String {
        self.field(id).map(|field| field.value().trim().to_string()).unwrap_or_default()
    }

    /// What was typed in `id` exactly: a password is what it is.
    pub fn raw(&self, id: &str) -> String {
        self.field(id).map(Field::value).unwrap_or_default()
    }

    /// Whether `id` is switched on.
    pub fn on(&self, id: &str) -> bool {
        matches!(self.field(id).map(|field| &field.kind), Some(Kind::Toggle(true)))
    }

    /// The values ticked in `id`.
    pub fn ticked(&self, id: &str) -> Vec<String> {
        match self.field(id).map(|field| &field.kind) {
            Some(Kind::Ticks { options, .. }) => {
                options.iter().filter(|(_, _, on)| *on).map(|(_, value, _)| value.clone()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The options of the choice `id` anew, the value chosen kept where it
    /// is still among them.
    pub fn options(&mut self, id: &str, options: Vec<(String, String)>) {
        if let Some(Field { kind: Kind::Choice { options: held, index }, .. }) =
            self.fields.iter_mut().find(|field| field.id == id)
        {
            let chosen = held.get(*index).map(|(_, value)| value.clone());
            *held = options;
            *index = chosen.and_then(|chosen| held.iter().position(|(_, value)| *value == chosen)).unwrap_or(0);
        }
    }

    /// Whether any answer differs from what the form opened with.
    pub fn changed(&self) -> bool {
        self.fields.iter().map(Field::value).ne(self.opened.iter().cloned())
    }

    /// Its answers were sent: the keys wait.
    pub fn working(&mut self, ctx: &Ctx) {
        self.working = true;
        self.note = Some((ctx.words.kit_working().to_string(), false));
    }

    pub fn is_working(&self) -> bool {
        self.working
    }

    /// Says `said` under the fields, quietly: what came of a step before the
    /// form is sent again.
    pub fn say(&mut self, said: impl Into<String>) {
        self.working = false;
        self.note = Some((said.into(), false));
    }

    /// Focus the next field and show a non-error instruction.
    pub fn hint_at(&mut self, id: &str, hint: impl Into<String>) {
        self.focus_on(id);
        self.say(hint);
    }

    /// What sending the form does is now `finish`.
    pub fn finish_as(&mut self, finish: impl Into<String>) {
        self.finish = finish.into();
    }

    /// What was asked could not be done, and why; the form stands to be
    /// sent again.
    pub fn failed(&mut self, why: impl Into<String>) {
        self.working = false;
        self.note = Some((text::first_line(&why.into()), true));
    }

    /// Says what is wrong with the answer in `id`, and puts the keys on it;
    /// the form stands to be sent again.
    pub fn wrong(&mut self, id: &str, why: impl Into<String>) {
        self.focus_on(id);
        self.working = false;
        self.note = Some((why.into(), true));
    }

    fn focus_on(&mut self, id: &str) {
        if let Some(at) = self.fields.iter().position(|field| field.id == id) {
            self.focus = at;
        }
    }

    pub fn paste(&mut self, text: &str) {
        match self.fields.get_mut(self.focus).map(|field| &mut field.kind) {
            Some(Kind::Lines(editor)) => editor.insert(text),
            Some(Kind::Text(editor) | Kind::Secret(editor)) => editor.insert(&text::first_line(text)),
            _ => {}
        }
    }

    fn step(&mut self, forward: bool) {
        let count = self.fields.len();
        let mut at = self.focus;
        for _ in 0..count {
            at = if forward { (at + 1).min(count - 1) } else { at.saturating_sub(1) };
            if self.fields[at].asked() {
                self.focus = at;
                return;
            }
            if at == 0 || at == count - 1 {
                return;
            }
        }
    }

    fn last(&self) -> bool {
        self.fields.iter().rposition(Field::asked).is_none_or(|last| self.focus >= last)
    }

    /// The first answer still needed, its field's name.
    fn lacking(&self) -> Option<(usize, String)> {
        self.fields
            .iter()
            .enumerate()
            .find(|(_, field)| field.needed && field.value().trim().is_empty())
            .map(|(at, field)| (at, field.label.clone()))
    }

    fn send(&mut self, ctx: &Ctx) -> Formed {
        if let Some((at, label)) = self.lacking() {
            self.focus = at;
            self.note = Some((ctx.words.kit_required(&label), true));
            return Formed::Nothing;
        }
        self.note = None;
        Formed::Send
    }

    pub fn key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Formed {
        if key.code == KeyCode::Esc {
            return Formed::Left;
        }
        if self.working || self.fields.is_empty() {
            return if !self.working && key.code == KeyCode::Enter { self.send(ctx) } else { Formed::Nothing };
        }
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Tab if !shift => {
                self.step(true);
                return Formed::Nothing;
            }
            KeyCode::BackTab | KeyCode::Tab => {
                self.step(false);
                return Formed::Nothing;
            }
            // Ctrl+S sends from any field, as it saves anywhere.
            KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => return self.send(ctx),
            _ => {}
        }
        let last = self.last();
        let moved = match &mut self.fields[self.focus].kind {
            Kind::Text(editor) | Kind::Lines(editor) | Kind::Secret(editor) => match editor.key(key) {
                Edit::Enter => KeyCode::Enter,
                Edit::Unhandled => key.code,
                _ => {
                    self.note = None;
                    return Formed::Nothing;
                }
            },
            Kind::Choice { options, index } => match key.code {
                KeyCode::Left => {
                    *index = index.saturating_sub(1);
                    return Formed::Nothing;
                }
                KeyCode::Right | KeyCode::Char(' ') => {
                    *index = (*index + 1).min(options.len().saturating_sub(1));
                    return Formed::Nothing;
                }
                other => other,
            },
            Kind::Ticks { options, at } => match key.code {
                KeyCode::Left => {
                    *at = at.saturating_sub(1);
                    return Formed::Nothing;
                }
                KeyCode::Right => {
                    *at = (*at + 1).min(options.len().saturating_sub(1));
                    return Formed::Nothing;
                }
                KeyCode::Char(' ') => {
                    if let Some((_, _, on)) = options.get_mut(*at) {
                        *on = !*on;
                    }
                    return Formed::Nothing;
                }
                other => other,
            },
            Kind::Toggle(on) => match key.code {
                KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') => {
                    *on = !*on;
                    return Formed::Nothing;
                }
                other => other,
            },
            Kind::Said(_) => key.code,
        };
        match moved {
            KeyCode::Enter if last => return self.send(ctx),
            KeyCode::Enter | KeyCode::Down => self.step(true),
            KeyCode::Up => self.step(false),
            _ => {}
        }
        Formed::Nothing
    }

    /// The form as rows, and where the caret is among them.
    fn rows(&self, ctx: &Ctx, width: usize) -> (Vec<Row>, Option<(usize, usize)>) {
        let look = &ctx.look;
        let words = &ctx.words;
        let label_width = self.fields.iter().map(|field| text::width(&field.label)).max().unwrap_or(0) + 3;
        let value_width = width.saturating_sub(label_width).max(8);
        let mut rows = Vec::new();
        let mut caret = None;
        for (index, field) in self.fields.iter().enumerate() {
            let focused = index == self.focus && !self.working && field.asked();
            let label_style =
                if focused { look.text(Role::Text).add_modifier(Modifier::BOLD) } else { look.text(Role::Muted) };
            let pad = " ".repeat(label_width - text::width(&field.label));
            let mut value_lines: Vec<Line<'static>> = match &field.kind {
                Kind::Secret(editor) => {
                    let dots = "•".repeat(editor.text().chars().count());
                    if focused {
                        caret = Some((rows.len(), label_width + text::width(&dots)));
                    }
                    vec![Line::from(Span::styled(dots, look.text(Role::Text)))]
                }
                Kind::Text(editor) | Kind::Lines(editor) => {
                    let (lines, at) = editor.layout(value_width, look.text(Role::Text));
                    if focused {
                        caret = Some((rows.len() + at.0, label_width + at.1));
                    }
                    if editor.text().is_empty() && !focused {
                        vec![Line::from(Span::styled("—", look.text(Role::Faint)))]
                    } else {
                        let most = if matches!(field.kind, Kind::Lines(_)) { 10 } else { 1 };
                        // The lines around the caret, where there are more
                        // than the field shows.
                        let first = (at.0 + 1).saturating_sub(most);
                        if focused {
                            caret = Some((rows.len() + at.0 - first, label_width + at.1));
                        }
                        lines.into_iter().skip(first).take(most).collect()
                    }
                }
                Kind::Choice { options, index: chosen } => {
                    let mut spans = Vec::new();
                    for (at, (shown, _)) in options.iter().enumerate() {
                        if at > 0 {
                            spans.push(Span::raw("    "));
                        }
                        if at == *chosen {
                            spans.push(Span::styled("‹ ", look.text(Role::Accent)));
                            spans.push(Span::styled(shown.clone(), look.text(Role::Text).add_modifier(Modifier::BOLD)));
                            spans.push(Span::styled(" ›", look.text(Role::Accent)));
                        } else {
                            spans.push(Span::styled(shown.clone(), look.text(Role::Faint)));
                        }
                    }
                    // Many options do not fit a line: the one chosen and
                    // its place among them are what is said.
                    if text::line_width(&Line::from(spans.clone())) > value_width {
                        let shown = options.get(*chosen).map(|(shown, _)| shown.clone()).unwrap_or_default();
                        spans = vec![
                            Span::styled("‹ ", look.text(Role::Accent)),
                            Span::styled(shown, look.text(Role::Text).add_modifier(Modifier::BOLD)),
                            Span::styled(" ›", look.text(Role::Accent)),
                            Span::styled(format!("   {} / {}", chosen + 1, options.len()), look.text(Role::Faint)),
                        ];
                    }
                    vec![Line::from(spans)]
                }
                Kind::Ticks { options, at } => {
                    let mut lines = Vec::new();
                    let mut spans: Vec<Span<'static>> = Vec::new();
                    for (index, (shown, _, on)) in options.iter().enumerate() {
                        let mark = if *on {
                            Span::styled("• ", look.text(Role::Accent))
                        } else {
                            Span::styled("◦ ", look.text(Role::Faint))
                        };
                        let mut style = if *on { look.text(Role::Text) } else { look.text(Role::Muted) };
                        if focused && index == *at {
                            style = style.add_modifier(Modifier::UNDERLINED);
                        }
                        let one = [
                            Span::raw(if spans.is_empty() { "" } else { "    " }),
                            mark,
                            Span::styled(shown.clone(), style),
                        ];
                        let wide =
                            text::line_width(&Line::from(spans.clone())) + text::line_width(&Line::from(one.to_vec()));
                        if !spans.is_empty() && wide > value_width {
                            lines.push(Line::from(std::mem::take(&mut spans)));
                            spans.extend(one.into_iter().skip(1));
                        } else {
                            spans.extend(one);
                        }
                    }
                    lines.push(Line::from(spans));
                    lines
                }
                Kind::Toggle(on) => {
                    let (yes, no) = (words.kit_on(), words.kit_off());
                    let side = |shown: &'static str, chosen: bool| {
                        if chosen {
                            vec![
                                Span::styled("‹ ", look.text(Role::Accent)),
                                Span::styled(shown, look.text(Role::Text).add_modifier(Modifier::BOLD)),
                                Span::styled(" ›", look.text(Role::Accent)),
                            ]
                        } else {
                            vec![Span::styled(shown, look.text(Role::Faint))]
                        }
                    };
                    let mut spans = side(yes, *on);
                    spans.push(Span::raw("    "));
                    spans.extend(side(no, !*on));
                    vec![Line::from(spans)]
                }
                Kind::Said(said) => text::wrap_plain(said, look.text(Role::Muted), value_width),
            };
            if value_lines.is_empty() {
                value_lines.push(Line::default());
            }
            for (line_index, mut line) in value_lines.into_iter().enumerate() {
                let lead = if line_index == 0 { format!("{}{pad}", field.label) } else { " ".repeat(label_width) };
                line.spans.insert(0, Span::styled(lead, label_style));
                rows.push(Row::new(line).item(index));
            }
            if focused && let Some(hint) = &field.hint {
                for mut line in text::wrap_plain(hint, look.text(Role::Faint), value_width) {
                    line.spans.insert(0, Span::raw(" ".repeat(label_width)));
                    rows.push(Row::new(line).item(index));
                }
            }
            rows.push(Row::blank());
        }
        rows.pop();
        (rows, caret)
    }

    /// What is said under the fields, and how.
    fn note(&self, ctx: &Ctx, pasting: Option<usize>) -> Option<(String, Role)> {
        match (pasting, &self.note) {
            (Some(count), _) => Some((ctx.words.pasting(count), Role::Faint)),
            (None, Some((said, wrong))) => Some((said.clone(), if *wrong { Role::Wrong } else { Role::Faint })),
            _ => None,
        }
    }

    fn keys<'a>(&'a self, ctx: &Ctx) -> Vec<(&'a str, &'a str)> {
        let words = &ctx.words;
        if self.working {
            return vec![("Esc", words.kit_back())];
        }
        let mut keys = Vec::new();
        let asked = self.fields.iter().filter(|field| field.asked()).count();
        if asked > 1 {
            keys.push(("Tab", words.kit_next_field()));
        }
        match self.fields.get(self.focus).map(|field| &field.kind) {
            Some(Kind::Choice { .. } | Kind::Toggle(_)) => keys.push(("← →", words.kit_change())),
            Some(Kind::Ticks { .. }) => {
                keys.push(("← →", words.kit_move()));
                keys.push(("Space", words.kit_tick()));
            }
            Some(Kind::Lines(_)) => keys.push(("Ctrl+J", words.key_newline())),
            _ => {}
        }
        keys.push((if self.last() { "Enter" } else { "Ctrl+S" }, self.finish.as_str()));
        keys.push(("Esc", words.kit_cancel()));
        keys
    }

    /// Drawn as a page of its own under `crumbs`.
    pub fn draw_page(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect, crumbs: &[String], pasting: Option<usize>) {
        let look = &ctx.look;
        let parts = paint::frame(area);
        let (mut rows, caret) = self.rows(ctx, parts.body.width as usize);
        // A note longer than its line is folded under the fields instead.
        let note = self.note(ctx, pasting);
        let folded = note.as_ref().is_some_and(|(said, _)| text::width(said) > parts.note.width as usize);
        if let (true, Some((said, role))) = (folded, &note) {
            rows.push(Row::blank());
            rows.extend(text::wrap_plain(said, look.text(*role), parts.body.width as usize).into_iter().map(Row::new));
        }
        let buffer = frame.buffer_mut();
        let mut crumbs = crumbs.to_vec();
        crumbs.push(self.title.clone());
        paint::header(buffer, parts.header, look, &crumbs, &Line::default());
        let height = parts.body.height as usize;
        if let Some((first, last)) = paint::item_rows(&rows, self.focus) {
            self.top = paint::keep_in_view(self.top, first, last, height);
        }
        self.top = self.top.min(rows.len().saturating_sub(height));
        let selected = (!self.working && self.fields.get(self.focus).is_some_and(Field::asked)).then_some(self.focus);
        paint::rows(buffer, parts.body, &rows, self.top, selected, look);
        if let (false, Some((said, role))) = (folded, note) {
            let note = Line::from(Span::styled(said, look.text(role)));
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &note, &Line::default(), false, look);
        }
        paint::footer(buffer, parts.footer, look, &self.keys(ctx));
        if let Some((row, column)) = caret
            && row >= self.top
            && row < self.top + height
        {
            frame.set_cursor_position(Position::new(
                parts.body.x + column as u16,
                parts.body.y + (row - self.top) as u16,
            ));
        }
    }

    /// Drawn risen from the foot of `area`, over the page there.
    pub fn draw_panel(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect, pasting: Option<usize>) {
        let look = &ctx.look;
        let width = paint::column(area).width as usize;
        let (mut rows, caret) = self.rows(ctx, width);
        // A long answer, a hub's reason among them, is folded, not cut.
        if let Some((said, role)) = self.note(ctx, pasting) {
            rows.push(Row::blank());
            rows.extend(text::wrap_plain(&said, look.text(role), width).into_iter().map(Row::new));
        }
        let shape = panel::shape(area, 1, rows.len() as u16);
        panel::rise(ctx, frame, area, &shape);
        let buffer = frame.buffer_mut();
        let title = Line::from(Span::styled(self.title.clone(), look.text(Role::Text).add_modifier(Modifier::BOLD)));
        paint::line(buffer, shape.head.x, shape.head.y, shape.head.width, &title, &Line::default(), false, look);
        let height = shape.body.height as usize;
        if let Some((first, last)) = paint::item_rows(&rows, self.focus) {
            self.top = paint::keep_in_view(self.top, first, last, height);
        }
        self.top = self.top.min(rows.len().saturating_sub(height));
        let selected = (!self.working && self.fields.get(self.focus).is_some_and(Field::asked)).then_some(self.focus);
        paint::rows(buffer, shape.body, &rows, self.top, selected, look);
        paint::footer(buffer, shape.keys, look, &self.keys(ctx));
        panel::settle(ctx, frame, &shape);
        if let Some((row, column)) = caret
            && row >= self.top
            && row < self.top + height
        {
            frame.set_cursor_position(Position::new(
                shape.body.x + column as u16,
                shape.body.y + (row - self.top) as u16,
            ));
        }
    }
}
