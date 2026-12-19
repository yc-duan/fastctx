//! The interface driven by a script against this computer's World, with no
//! terminal: the same pages, answers and following as on a terminal, drawn
//! on a screen kept in memory; the keys come from the script, and what the
//! screen shows is written out where the script asks. For looking at the
//! interface as it is with a real World, and for checking what it shows
//! against what the World says elsewhere.
//!
//! A script is lines, one step each; `#` begins a line that is said to the
//! reader only:
//!
//! ```text
//! key down            a key: enter esc tab backtab up down left right pgup
//!                     pgdn home end backspace delete space f1..f12, or one
//!                     character; ctrl+ alt+ shift+ before it
//! type some words     each character as a key
//! paste some words    the words as one paste
//! wait 300            milliseconds
//! until 3 台机器 5000  waits until the screen holds the words, at most so
//!                     many milliseconds (3000 unless said); the script
//!                     fails where they never come
//! seek 协助 40         presses Down until the line the keys are on holds
//!                     the words, at most so many times (80 unless said);
//!                     the script fails where it never does
//! on 协助              fails unless the line the keys are on holds the
//!                     words: said before a key that changes something
//! shot world          writes the screen as world.txt and world.json
//! clip id             writes what was last copied as id.clip.txt
//! clippicture a.png   the clipboard holds the picture in the file (a bitmap
//!                     where its name ends in .dib), or none after `none`
//! ask cmd REQUEST {…} the page on the screen is told its host asks
//!                     REQUEST with these parameters, as JSON; what the
//!                     interface answers it is written as answer-cmd.json
//!                     and sent to no node
//! resolve cmd         that request is answered elsewhere
//! ```
//!
//! What the interface copies while a script drives it stays in the program,
//! and the clipboard it reads holds only what the script put there: the
//! user's clipboard is left alone. Everything that comes back for a page
//! is written, a line each with when it came, to `came.log` beside the
//! screens: what the World told, to set against what the screen shows.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, bail};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_client::World;
use fastctx_types::calls::HostCommand;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Modifier;
use tokio::sync::mpsc;

use crate::app::App;
use crate::design::Look;
use crate::input::Input;
use crate::words::{Lang, Words};

pub struct Options {
    pub script: PathBuf,
    /// Where the screens asked for are written.
    pub out: PathBuf,
    pub width: u16,
    pub height: u16,
    pub lang: Lang,
    pub look: Look,
}

/// Where what comes back for the pages is written, and since when.
static CAME: std::sync::OnceLock<Mutex<(std::time::Instant, std::fs::File)>> = std::sync::OnceLock::new();

/// Something came back for the page `page`: written down while a script
/// drives the interface, its head only where it is long.
pub(crate) fn came(page: u64, data: &crate::app::Data) {
    use std::io::Write;
    let Some(log) = CAME.get() else { return };
    let said: String = format!("{data:?}").chars().take(600).collect();
    let mut log = log.lock().expect("the log of what came");
    let at = log.0.elapsed().as_millis();
    let _ = writeln!(log.1, "{at:>7} page {page}: {said}");
}

/// Where the script's screens are written.
static OUT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// What the script tells the page on the screen happened in its
/// conversation, until the interface takes it.
static TOLD: Mutex<Vec<fastctx_types::session::SessionEvent>> = Mutex::new(Vec::new());

/// What the script told since last asked.
pub(crate) fn told() -> Vec<fastctx_types::session::SessionEvent> {
    std::mem::take(&mut *TOLD.lock().expect("what the script told"))
}

/// A request the script made up is answered: the answer is written beside
/// the screens, and true says no node is to be asked.
pub(crate) fn answers(request: &serde_json::Value, answer: &serde_json::Value) -> bool {
    let name = match request.as_array().map(Vec::as_slice) {
        Some([first, name]) if first == "script" => name.as_str(),
        _ => None,
    };
    let Some(name) = name else { return false };
    if let Some(out) = OUT.get() {
        let written = serde_json::to_string_pretty(answer).unwrap_or_default();
        let _ = std::fs::write(out.join(format!("answer-{name}.json")), written);
    }
    true
}

/// The screen as it was last drawn: its text line by line, which of its
/// lines are on the ground of the row the keys are on, and its cells.
#[derive(Default)]
struct Drawn {
    lines: Vec<String>,
    on: Vec<bool>,
    cells: serde_json::Value,
}

struct Grid {
    terminal: Terminal<TestBackend>,
    drawn: Arc<Mutex<Drawn>>,
    /// The ground of the row the keys are on.
    cursor: Option<ratatui::style::Color>,
}

impl crate::Surface for Grid {
    fn draw(&mut self, app: &mut App) -> std::io::Result<()> {
        // The look may have changed under the script, as a theme chosen.
        self.cursor = app.ctx.look.color(crate::design::Role::Cursor);
        // The frame as drawn, not the test backend's screen: that one keeps
        // in the cells a wider character covers whatever an earlier frame
        // left there, where a terminal shows the wider character.
        let buffer = self
            .terminal
            .draw(|frame| app.draw(frame))
            .map_err(|error| std::io::Error::other(error.to_string()))?
            .buffer
            .clone();
        let cursor = self.terminal.get_cursor_position().ok();
        let shown = self.terminal.backend().cursor_visible();
        let width = buffer.area.width;
        let mut lines = Vec::new();
        let mut on = Vec::new();
        let mut cells = Vec::new();
        // The cells a wider character covers hold nothing of the screen.
        let mut covered = 0;
        for (index, cell) in buffer.content.iter().enumerate() {
            let (x, y) = ((index as u16) % width, (index as u16) / width);
            if x == 0 {
                lines.push(String::new());
                on.push(false);
                covered = 0;
            }
            // Only cells drawn tell where the keys are.
            let selected = match self.cursor {
                Some(cursor) => cell.bg == cursor,
                None => cell.modifier.contains(Modifier::REVERSED),
            };
            if covered == 0 && selected {
                *on.last_mut().expect("a line was begun") = true;
            }
            if covered > 0 {
                covered -= 1;
            } else {
                lines.last_mut().expect("a line was begun").push_str(cell.symbol());
                covered = crate::text::width(cell.symbol()).saturating_sub(1);
            }
            let caret = shown && cursor.is_some_and(|at| at.x == x && at.y == y);
            cells.push(serde_json::json!({
                "text": cell.symbol(),
                "fg": format!("{:?}", cell.fg),
                "bg": format!("{:?}", cell.bg),
                "reverse": cell.modifier.contains(Modifier::REVERSED) || caret,
                "bold": cell.modifier.contains(Modifier::BOLD),
                "underline": cell.modifier.contains(Modifier::UNDERLINED),
                "dim": cell.modifier.contains(Modifier::DIM),
            }));
        }
        let lines = lines.into_iter().map(|line| line.trim_end().to_string()).collect();
        let cells = serde_json::json!({ "width": width, "height": buffer.area.height, "cells": cells });
        *self.drawn.lock().expect("the drawn screen") = Drawn { lines, on, cells };
        Ok(())
    }

    fn hand_over(
        &mut self,
        _input: &mpsc::UnboundedSender<Input>,
        _command: &HostCommand,
    ) -> std::io::Result<Result<Option<i32>, String>> {
        Ok(Err("a script has no terminal to give".into()))
    }

    fn notify(&mut self, _title: &str, _body: &str) -> std::io::Result<()> {
        Ok(())
    }
}

/// Plays the script against this computer's World; fails where a step
/// could not be read or what it waited for never came.
pub fn run(options: Options) -> anyhow::Result<()> {
    let steps =
        std::fs::read_to_string(&options.script).with_context(|| format!("reading {}", options.script.display()))?;
    std::fs::create_dir_all(&options.out)?;
    crate::kit::copy::hold();
    crate::kit::clipboard::hold(None)?;
    if let Ok(log) = std::fs::File::create(options.out.join("came.log")) {
        let _ = CAME.set(Mutex::new((std::time::Instant::now(), log)));
    }
    let _ = OUT.set(options.out.clone());
    let world = World::here_keeping().context("finding this user's World")?;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(async move {
        let (input_sender, inputs) = mpsc::unbounded_channel();
        let app = App::new(options.look, Words::new(options.lang));
        let drawn = Arc::new(Mutex::new(Drawn::default()));
        let mut grid = Grid {
            terminal: Terminal::new(TestBackend::new(options.width, options.height))?,
            drawn: drawn.clone(),
            cursor: options.look.color(crate::design::Role::Cursor),
        };
        let playing = tokio::spawn(play(steps, input_sender.clone(), drawn, options.out.clone()));
        let ended = crate::attend(world, app, &mut grid, input_sender, inputs).await?;
        // What the interface left its caller to do is written down, not done.
        if let Some(then) = ended.then {
            std::fs::write(options.out.join("then.txt"), format!("{then:?}\n"))?;
        }
        playing.await?
    })
}

async fn play(
    steps: String,
    input: mpsc::UnboundedSender<Input>,
    drawn: Arc<Mutex<Drawn>>,
    out: PathBuf,
) -> anyhow::Result<()> {
    // Left whatever the screen holds, unsaved words too.
    let leave = || {
        let _ = input.send(Input::Failed("the script ended".into()));
    };
    let screen = || drawn.lock().expect("the drawn screen").lines.join("\n");
    // The first screen is drawn before the first step.
    tokio::time::sleep(Duration::from_millis(200)).await;
    for (number, line) in steps.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (step, rest) = line.split_once(' ').map_or((line, ""), |(step, rest)| (step, rest.trim()));
        let failed = |why: String| format!("line {}: {why}", number + 1);
        match step {
            "key" => match key(rest) {
                Some(key) => {
                    let _ = input.send(Input::Key(key));
                    tokio::time::sleep(Duration::from_millis(60)).await;
                }
                None => {
                    leave();
                    bail!(failed(format!("no key is named {rest}")));
                }
            },
            "type" => {
                for c in rest.chars() {
                    let _ = input.send(Input::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)));
                }
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            "paste" => {
                let _ = input.send(Input::Paste(rest.replace("\\n", "\n")));
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            // Pastes what a file holds once something beside the script has
            // written it; the last word, where it is a number, is how long
            // to wait for it.
            "pastefile" => {
                let (path, within) = match rest.rsplit_once(' ') {
                    Some((path, last)) if last.parse::<u64>().is_ok() => (path, last.parse().unwrap_or(10_000)),
                    _ => (rest, 10_000),
                };
                let began = tokio::time::Instant::now();
                let text = loop {
                    match std::fs::read_to_string(path) {
                        Ok(text) if !text.trim().is_empty() => break text,
                        _ if began.elapsed() > Duration::from_millis(within) => {
                            leave();
                            bail!(failed(format!("{path} was never written")));
                        }
                        _ => tokio::time::sleep(Duration::from_millis(100)).await,
                    }
                };
                let _ = input.send(Input::Paste(text.trim().to_string()));
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            "wait" => tokio::time::sleep(Duration::from_millis(rest.parse().unwrap_or(300))).await,
            "until" => {
                // The last word, where it is a number, is how long to wait.
                let (words, within) = match rest.rsplit_once(' ') {
                    Some((words, last)) if last.parse::<u64>().is_ok() => (words, last.parse().unwrap_or(3000)),
                    _ => (rest, 3000),
                };
                let began = tokio::time::Instant::now();
                while !screen().contains(words) {
                    if began.elapsed() > Duration::from_millis(within) {
                        let seen = screen();
                        leave();
                        bail!(failed(format!("「{words}」 never came; the screen was:\n{seen}")));
                    }
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            }
            "seek" | "on" => {
                // The last word of a seek, where it is a number, is how
                // many times Down is pressed at most.
                let (words, tries) = match rest.rsplit_once(' ') {
                    Some((words, last)) if step == "seek" && last.parse::<u32>().is_ok() => {
                        (words, last.parse().unwrap_or(80))
                    }
                    _ if step == "seek" => (rest, 80),
                    _ => (rest, 0),
                };
                let marked = || {
                    let drawn = drawn.lock().expect("the drawn screen");
                    drawn.lines.iter().zip(&drawn.on).any(|(line, on)| *on && line.contains(words))
                };
                let mut pressed = 0;
                while !marked() {
                    if pressed >= tries {
                        let seen = screen();
                        leave();
                        bail!(failed(format!("the keys are not on「{words}」; the screen was:\n{seen}")));
                    }
                    let _ = input.send(Input::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)));
                    pressed += 1;
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
            }
            "shot" => {
                let (lines, cells) = {
                    let drawn = drawn.lock().expect("the drawn screen");
                    (drawn.lines.join("\n"), drawn.cells.to_string())
                };
                std::fs::write(out.join(format!("{rest}.txt")), lines)?;
                std::fs::write(out.join(format!("{rest}.json")), cells)?;
            }
            "ask" | "resolve" => {
                use fastctx_types::session::{Happened, SessionChange, SessionEvent};
                let mut parts = rest.splitn(3, ' ');
                let name = parts.next().unwrap_or_default();
                let id = serde_json::json!(["script", name]);
                let change = if step == "resolve" {
                    SessionChange::Resolved { id, resolution: serde_json::json!({"reason": "the script resolved it"}) }
                } else {
                    let request = parts.next().unwrap_or_default().to_string();
                    let params = match serde_json::from_str(parts.next().unwrap_or("{}")) {
                        Ok(params) => params,
                        Err(error) => {
                            leave();
                            bail!(failed(format!("the request's parameters do not read as JSON: {error}")));
                        }
                    };
                    SessionChange::Request { id, request, params }
                };
                TOLD.lock().expect("what the script told").push(SessionEvent {
                    at: jiff::Timestamp::now(),
                    happened: Happened::Changed { turn: Some("script".into()), change },
                });
                // The interface is woken to take it.
                let _ = input.send(Input::Resize);
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            "clip" => {
                std::fs::write(out.join(format!("{rest}.clip.txt")), crate::kit::copy::held().unwrap_or_default())?;
            }
            "clippicture" => {
                let file = (rest != "none").then(|| std::path::Path::new(rest));
                if let Err(error) = crate::kit::clipboard::hold(file) {
                    leave();
                    bail!(failed(format!("{rest}: {error}")));
                }
            }
            other => {
                leave();
                bail!(failed(format!("no step is named {other}")));
            }
        }
    }
    leave();
    Ok(())
}

/// The key a script names.
fn key(named: &str) -> Option<KeyEvent> {
    let mut modifiers = KeyModifiers::NONE;
    let mut name = named;
    loop {
        let (with, rest) = match name.split_once('+') {
            Some((with, rest)) if !rest.is_empty() => (with, rest),
            _ => break,
        };
        modifiers |= match with {
            "ctrl" => KeyModifiers::CONTROL,
            "alt" => KeyModifiers::ALT,
            "shift" => KeyModifiers::SHIFT,
            _ => return None,
        };
        name = rest;
    }
    let code = match name {
        "enter" => KeyCode::Enter,
        "esc" => KeyCode::Esc,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "pgup" => KeyCode::PageUp,
        "pgdn" => KeyCode::PageDown,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "backspace" => KeyCode::Backspace,
        "delete" => KeyCode::Delete,
        "space" => KeyCode::Char(' '),
        other => match other.strip_prefix('f').and_then(|number| number.parse::<u8>().ok()) {
            Some(number @ 1..=12) => KeyCode::F(number),
            _ => {
                let mut chars = other.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => KeyCode::Char(c),
                    _ => return None,
                }
            }
        },
    };
    Some(KeyEvent::new(code, modifiers))
}
