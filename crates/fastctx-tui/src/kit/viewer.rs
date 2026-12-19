//! A text read as an editor shows a file: its lines under their numbers, in
//! its language's colours where its name tells the language; Markdown is
//! its source. Long lines fold to the width, or run off it and are slid
//! under the view; words are found in it and a line is gone to by its
//! number. A file, a note, a plan, a command's output are all read with it.

mod window;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use crate::app::Ctx;
use crate::design::Role;
use crate::editor::{Edit, Editor};
use crate::markdown::highlight::{Memo, Piece};
use crate::text;

/// Past this many lines a text is shown without its language's colours:
/// reading its grammar would hold the screen.
const COLOURED: usize = 20_000;

/// What a key did to a viewer.
#[derive(PartialEq, Eq)]
pub enum Read {
    /// The key was the viewer's.
    Took,
    /// The key was not one it knows: its owner may.
    Passed,
}

enum Asking {
    /// Words to find, typed after `/`.
    Find(Editor),
    /// A line's number, typed after `:`.
    Line(Editor),
}

pub struct Viewer {
    /// How many lines of the text come before those held: the text held is
    /// the end of a longer one.
    first: usize,
    /// The lines, their tabs widened.
    lines: Vec<String>,
    /// Each line in its colours, where the language is known.
    pieces: Option<Vec<Vec<Piece>>>,
    /// Long lines fold to the width.
    pub wrap: bool,
    /// The first line in view, and how many of its folded rows are above
    /// the view.
    top: (usize, usize),
    /// How many cells of each line are to the left of the view, unfolded.
    left: usize,
    asking: Option<Asking>,
    /// What was last looked for, and the lines that hold it.
    found: Option<(String, Vec<usize>)>,
    /// Said at the foot until the next key: nothing found, no such line.
    said: Option<String>,
    /// The rows the view had when it was last drawn.
    height: usize,
    width: usize,
}

impl Viewer {
    /// A viewer of `text`, which is the file `path` or is named like one:
    /// the name's ending tells its language.
    pub fn new(path: &str, text: &str) -> Self {
        let text = text.replace("\r\n", "\n").replace('\t', "    ");
        let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        let token = path.rsplit(['/', '\\']).next().and_then(|name| name.rsplit_once('.')).map(|(_, ending)| ending);
        let pieces = match token {
            Some(token) if lines.len() <= COLOURED => Memo::default().highlight(0, token, &text),
            _ => None,
        };
        // Markdown folds, as prose does; everything else keeps its lines.
        let wrap = matches!(token, Some("md" | "markdown" | "txt") | None);
        Self {
            first: 0,
            lines,
            pieces,
            wrap,
            top: (0, 0),
            left: 0,
            asking: None,
            found: None,
            said: None,
            height: 1,
            width: 80,
        }
    }

    /// A viewer of lines given as they are, in no language's colours, the
    /// first of them the text's line `first` (counted from none): what a
    /// command wrote, read from its end.
    pub fn plain(first: usize, lines: Vec<String>) -> Self {
        let mut viewer = Self::new("", "");
        viewer.first = first;
        viewer.lines = lines.into_iter().map(|line| widened(&line)).collect();
        viewer.wrap = false;
        viewer
    }

    /// The text is `text` now: read on from where the view was.
    pub fn retext(&mut self, path: &str, text: &str) {
        let fresh = Self::new(path, text);
        self.lines = fresh.lines;
        self.pieces = fresh.pieces;
        self.found = None;
        self.top = (self.top.0.min(self.lines.len().saturating_sub(1)), 0);
    }

    /// From its line `from` on (counted from none in the whole text), the
    /// text is `lines` now: what a text still being written tells.
    pub fn grow(&mut self, from: usize, lines: Vec<String>) {
        if from < self.first || from > self.first + self.lines.len() {
            self.lines.clear();
            self.first = from;
        }
        self.lines.truncate(from.saturating_sub(self.first));
        self.lines.extend(lines.into_iter().map(|line| widened(&line)));
        self.found = None;
    }

    /// The lines that come right before those held.
    pub fn earlier(&mut self, lines: Vec<String>) {
        let count = lines.len().min(self.first);
        let mut all: Vec<String> = lines.into_iter().rev().take(count).rev().map(|line| widened(&line)).collect();
        all.append(&mut self.lines);
        self.lines = all;
        self.first -= count;
        self.top.0 += count;
        self.found = None;
    }

    /// How many lines of the text come before those held.
    pub fn first(&self) -> usize {
        self.first
    }

    /// Goes to the text's end.
    pub fn end(&mut self, ctx: &Ctx) {
        let last = self.lines.len().saturating_sub(1);
        self.top = (last, self.height_of(ctx, last).saturating_sub(1));
        self.settle(ctx);
    }

    pub fn lines(&self) -> usize {
        self.lines.len()
    }

    /// Whether words are being typed into it, to find or to go to a line.
    pub fn typing(&self) -> bool {
        self.asking.is_some()
    }

    /// A remote owner can search and jump outside this window. The same
    /// editor still handles Unicode input, paste and cancellation.
    pub(crate) fn submitted(&mut self) -> Option<(bool, String)> {
        match self.asking.take()? {
            Asking::Find(editor) => Some((false, editor.text().to_owned())),
            Asking::Line(editor) => Some((true, editor.text().trim().to_owned())),
        }
    }

    pub(crate) fn at_foot(&self, ctx: &Ctx) -> bool {
        if !self.wrap {
            return self.top.0.saturating_add(self.height) >= self.lines.len();
        }
        let mut left = self.height.saturating_add(self.top.1);
        for line in self.top.0..self.lines.len() {
            let rows = self.height_of(ctx, line);
            if rows > left {
                return false;
            }
            left -= rows;
        }
        true
    }

    pub(crate) fn locate(&mut self, ctx: &Ctx, line: usize, query: Option<(String, usize)>) {
        let at = line.saturating_sub(self.first);
        if at >= self.lines.len() {
            return;
        }
        self.show(ctx, at);
        self.left = 0;
        self.found = None;
        if let Some((words, skip)) = query {
            if !self.wrap {
                self.left = skip.saturating_sub(self.width / 3);
            }
            self.found = Some((words, vec![at]));
        }
    }

    /// The whole text, as it was given.
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub(crate) fn measure(&mut self, area: Rect) {
        self.height = (area.height as usize).saturating_sub(1).max(1);
        self.width = (area.width as usize).saturating_sub(self.gutter()).max(1);
    }

    fn gutter(&self) -> usize {
        (self.first + self.lines.len()).max(1).to_string().len() + 2
    }

    /// One line as the rows it takes in `width` cells.
    fn rows(&self, ctx: &Ctx, line: usize, width: usize) -> Vec<Line<'static>> {
        let look = &ctx.look;
        if !self.wrap && self.pieces.is_none() {
            let span = Span::styled(self.lines[line].as_str(), look.text(Role::Text));
            let mut visible = slid(&[span], self.left, width);
            if let Some((words, lines)) = &self.found
                && lines.binary_search(&line).is_ok()
            {
                visible = marked(visible, words);
            }
            return vec![Line::from(visible)];
        }
        let spans: Vec<Span<'static>> = match self.pieces.as_ref().and_then(|pieces| pieces.get(line)) {
            Some(pieces) => pieces.iter().map(|(role, run)| Span::styled(run.clone(), look.text(*role))).collect(),
            None => vec![Span::styled(self.lines[line].clone(), look.text(Role::Text))],
        };
        let spans = match &self.found {
            Some((words, lines)) if lines.binary_search(&line).is_ok() => marked(spans, words),
            _ => spans,
        };
        if self.wrap {
            let rows = text::wrap_preserving_spaces(&spans, width.max(1));
            if rows.is_empty() { vec![Line::default()] } else { rows }
        } else {
            vec![Line::from(slid(&spans, self.left, width))]
        }
    }

    /// How many rows `line` takes.
    fn height_of(&self, ctx: &Ctx, line: usize) -> usize {
        if self.wrap && line < self.lines.len() { self.rows(ctx, line, self.width).len() } else { 1 }
    }

    fn down(&mut self, ctx: &Ctx, rows: usize) {
        for _ in 0..rows {
            let (line, row) = self.top;
            if row + 1 < self.height_of(ctx, line) {
                self.top = (line, row + 1);
            } else if line + 1 < self.lines.len() {
                self.top = (line + 1, 0);
            } else {
                break;
            }
        }
        self.settle(ctx);
    }

    fn up(&mut self, ctx: &Ctx, rows: usize) {
        for _ in 0..rows {
            let (line, row) = self.top;
            if row > 0 {
                self.top = (line, row - 1);
            } else if line > 0 {
                self.top = (line - 1, self.height_of(ctx, line - 1) - 1);
            } else {
                break;
            }
        }
    }

    /// Keeps the last line at the view's foot where the text is longer
    /// than the view: nothing is scrolled past its end.
    fn settle(&mut self, ctx: &Ctx) {
        let mut below = 0;
        let (mut line, mut row) = self.top;
        while below < self.height {
            let rows = self.height_of(ctx, line);
            below += rows.saturating_sub(row);
            row = 0;
            line += 1;
            if line >= self.lines.len() {
                break;
            }
        }
        if below < self.height && line >= self.lines.len() {
            let short = self.height - below;
            self.up(ctx, short);
        }
    }

    /// Brings `line` into view, a third of the way down.
    fn show(&mut self, ctx: &Ctx, line: usize) {
        self.top = (line.min(self.lines.len().saturating_sub(1)), 0);
        self.up(ctx, self.height / 3);
        self.settle(ctx);
    }

    fn find(&mut self, ctx: &Ctx, words: &str, forward: bool) {
        let needle = words.to_lowercase();
        if needle.is_empty() {
            self.found = None;
            return;
        }
        let lines: Vec<usize> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.to_lowercase().contains(&needle))
            .map(|(at, _)| at)
            .collect();
        if lines.is_empty() {
            self.said = Some(ctx.words.kit_none_found().to_string());
            self.found = None;
            return;
        }
        // The first below the view's top, or the last above it; around
        // the ends where there is none.
        let here = self.top.0 + usize::from(self.height / 3 > 0 && self.found.is_some()) * (self.height / 3);
        let to = if forward {
            lines.iter().find(|&&line| line > here).or(lines.first())
        } else {
            lines.iter().rev().find(|&&line| line < here).or(lines.last())
        };
        let to = *to.expect("some line holds the words");
        self.said =
            Some(ctx.words.viewer_found(lines.iter().position(|&line| line == to).unwrap_or(0) + 1, lines.len()));
        self.found = Some((words.to_string(), lines));
        self.show(ctx, to);
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(Asking::Find(editor) | Asking::Line(editor)) = &mut self.asking {
            editor.insert(&text::first_line(text));
        }
    }

    pub fn key(&mut self, ctx: &Ctx, key: &KeyEvent) -> Read {
        self.said = None;
        if let Some(asking) = &mut self.asking {
            let editor = match asking {
                Asking::Find(editor) | Asking::Line(editor) => editor,
            };
            match key.code {
                KeyCode::Esc => self.asking = None,
                KeyCode::Enter => {
                    let typed = editor.text().trim().to_string();
                    match self.asking.take() {
                        Some(Asking::Find(_)) => self.find(ctx, &typed, true),
                        Some(Asking::Line(_)) => match typed.parse::<usize>() {
                            Ok(number) if number > self.first && number <= self.first + self.lines.len() => {
                                self.show(ctx, number - 1 - self.first);
                            }
                            _ => self.said = Some(ctx.words.viewer_no_line(self.first + self.lines.len())),
                        },
                        None => {}
                    }
                }
                _ => {
                    if matches!(editor.key(key), Edit::Unhandled) && key.code == KeyCode::Backspace {
                        self.asking = None;
                    }
                }
            }
            return Read::Took;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Read::Passed;
        }
        let page = self.height.saturating_sub(2).max(1);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.up(ctx, 1),
            KeyCode::Down | KeyCode::Char('j') => self.down(ctx, 1),
            KeyCode::PageUp | KeyCode::Char('b') => self.up(ctx, page),
            KeyCode::PageDown | KeyCode::Char(' ') => self.down(ctx, page),
            KeyCode::Home | KeyCode::Char('g') => self.top = (0, 0),
            KeyCode::End | KeyCode::Char('G') => self.end(ctx),
            KeyCode::Left if !self.wrap => self.left = self.left.saturating_sub(8),
            KeyCode::Right if !self.wrap => {
                let right = self
                    .lines
                    .iter()
                    .skip(self.top.0)
                    .take(self.height)
                    .map(|line| text::width(line))
                    .max()
                    .unwrap_or(0)
                    .saturating_sub(self.width);
                self.left = self.left.saturating_add(8).min(right.max(self.left));
            }
            KeyCode::Char('w') => {
                self.wrap = !self.wrap;
                self.left = 0;
                self.top.1 = 0;
            }
            KeyCode::Char('/') => self.asking = Some(Asking::Find(Editor::single())),
            KeyCode::Char(':') => self.asking = Some(Asking::Line(Editor::single())),
            KeyCode::Char('n') => {
                if let Some((words, _)) = self.found.clone() {
                    self.find(ctx, &words, true);
                }
            }
            KeyCode::Char('N') => {
                if let Some((words, _)) = self.found.clone() {
                    self.find(ctx, &words, false);
                }
            }
            _ => return Read::Passed,
        }
        Read::Took
    }

    /// The keys it answers, for the foot of the page that holds it.
    pub fn keys(&self, ctx: &Ctx) -> Vec<(&'static str, &'static str)> {
        let words = &ctx.words;
        vec![
            ("/", words.viewer_find()),
            (":", words.viewer_line()),
            ("w", if self.wrap { words.viewer_unfold() } else { words.viewer_fold() }),
        ]
    }

    /// Draws the text in `area`; its last row is where words to find and
    /// what is said of them go.
    pub fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let gutter = self.gutter();
        self.measure(area);
        if self.top.0 >= self.lines.len() {
            self.top = (self.lines.len().saturating_sub(1), 0);
        }
        let layout = text::Layout::default();
        let buffer = frame.buffer_mut();
        let (mut line, mut skip) = self.top;
        let mut y = area.y;
        let foot = area.y + self.height as u16;
        while y < foot && line < self.lines.len() {
            for (index, row) in self.rows(ctx, line, self.width).into_iter().enumerate().skip(skip) {
                if y >= foot {
                    break;
                }
                // The number stands beside the line's first row.
                if index == 0 {
                    let number = format!("{:>width$}  ", self.first + line + 1, width = gutter - 2);
                    layout.write_line(
                        buffer,
                        Rect::new(area.x, y, gutter as u16, 1),
                        &Line::from(Span::styled(number, look.text(Role::Faint))),
                    );
                }
                layout.write_line(buffer, Rect::new(area.x + gutter as u16, y, self.width as u16, 1), &row);
                y += 1;
            }
            skip = 0;
            line += 1;
        }
        let at = Rect::new(area.x, area.bottom().saturating_sub(1), area.width, 1);
        match &self.asking {
            Some(asking) => {
                let (mark, editor) = match asking {
                    Asking::Find(editor) => ("/", editor),
                    Asking::Line(editor) => (":", editor),
                };
                let said = Line::from(vec![
                    Span::styled(mark, look.text(Role::Accent)),
                    Span::styled(editor.text().to_string(), look.text(Role::Text)),
                ]);
                layout.write_line(buffer, at, &said);
                let (_, caret) = editor.layout(area.width as usize, look.text(Role::Text));
                frame.set_cursor_position(Position::new(area.x + 1 + caret.1 as u16, at.y));
            }
            None => {
                let said = match &self.said {
                    Some(said) => said.clone(),
                    None => ctx.words.viewer_at(self.first + self.top.0 + 1, self.first + self.lines.len()),
                };
                layout.write_line(buffer, at, &Line::from(Span::styled(said, look.text(Role::Faint))));
            }
        }
    }
}

/// A line as it is shown: its tabs widened, and no character in it that
/// would move the terminal's caret.
pub(crate) fn widened(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.trim_end_matches('\r').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\t' => out.push_str("    "),
            // A terminal's own sequences, as a command's colours are: left
            // out whole, to its last character.
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The spans with every run of `words` in them, case aside, marked.
fn marked(spans: Vec<Span<'static>>, words: &str) -> Vec<Span<'static>> {
    let needle = words.to_lowercase();
    let mut out = Vec::new();
    for span in spans {
        let lower = span.content.to_lowercase();
        // Lower-casing may change a text's length: marked only where the
        // two still measure alike.
        if lower.len() != span.content.len() || !lower.contains(&needle) {
            out.push(span);
            continue;
        }
        let mut at = 0;
        while let Some(found) = lower[at..].find(&needle) {
            let (from, to) = (at + found, at + found + needle.len());
            if !span.content.is_char_boundary(from) || !span.content.is_char_boundary(to) {
                break;
            }
            if from > at {
                out.push(Span::styled(span.content[at..from].to_string(), span.style));
            }
            out.push(Span::styled(span.content[from..to].to_string(), span.style.add_modifier(Modifier::REVERSED)));
            at = to;
        }
        if at < span.content.len() {
            out.push(Span::styled(span.content[at..].to_string(), span.style));
        }
    }
    out
}

/// The spans from `left` cells in, as far as `width` cells: a line slid
/// under a view narrower than it.
fn slid(spans: &[Span<'_>], left: usize, width: usize) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut column = 0;
    for span in spans {
        let mut run = String::new();
        for grapheme in span.content.graphemes(true) {
            let wide = text::width(grapheme);
            if column >= left && column + wide <= left + width {
                run.push_str(grapheme);
            } else if column < left && column + wide > left {
                // A wide character cut by the view's edge leaves a space.
                run.push(' ');
            }
            column += wide;
            if column >= left + width {
                break;
            }
        }
        if !run.is_empty() {
            out.push(Span::styled(run, span.style));
        }
        if column >= left + width {
            break;
        }
    }
    out
}
