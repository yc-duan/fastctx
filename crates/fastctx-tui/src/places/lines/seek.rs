//! Search a line source at its owner. A match outside the viewport
//! brings back only its neighborhood. A stale result cannot move a
//! reopened viewer or supersede a later action.
use super::{Act, Ask, Came, Ctx, KEEP, KeyCode, KeyEvent, LinesPage, Request, Viewer, World, Written, read};
use fastctx_types::lines::{Direction, Match, Position, Result as Answer};

#[derive(Default)]
pub(super) struct Cursor {
    pub(super) serial: u64,
    pub(super) last: Option<(String, Match)>,
}

impl Cursor {
    pub(super) fn invalidate(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
}

pub(super) struct Jump {
    pub(super) line: usize,
    pub(super) found: Option<(String, usize)>,
}

pub(super) struct Located {
    source: String,
    serial: u64,
    result: Result<Option<Window>, String>,
}

struct Window {
    start: u64,
    line: u64,
    lines: Vec<String>,
    mark: Option<(String, Match)>,
}

enum Target {
    Find(String, Direction, Option<Match>),
    Line(u64),
}

async fn search(
    world: &World,
    machine: &Written,
    source: &str,
    count: u64,
    query: &str,
    direction: Direction,
    hit: Option<Match>,
) -> Result<Option<Match>, String> {
    let edge =
        Position { line: if direction == Direction::Forward { 0 } else { count.saturating_sub(1) }, offset: None };
    let position = match hit {
        Some(hit) if direction == Direction::Forward => {
            Position { line: hit.line, offset: Some(hit.offset.saturating_add(hit.length.max(1))) }
        }
        Some(hit) if hit.offset > 0 => Position { line: hit.line, offset: Some(hit.offset - 1) },
        Some(hit) if hit.line > 0 => Position { line: hit.line - 1, offset: None },
        _ => edge.clone(),
    };
    for at in [Some(position.clone()), (position != edge).then_some(edge)].into_iter().flatten() {
        let request = Request::Find { source: source.into(), query: query.into(), position: at, direction };
        let answer = world.lines(machine.clone(), request).await.map_err(|e| e.to_string())?.result;
        let Answer::Found { found } = answer else { return Err("expected a search result".into()) };
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

async fn fetch(
    world: &World,
    machine: &Written,
    source: &str,
    count: u64,
    target: Target,
) -> Result<Option<Window>, String> {
    if count == 0 {
        return Ok(None);
    }
    let (line, mark) = match target {
        Target::Line(line) => (line, None),
        Target::Find(query, direction, last) => {
            let Some(hit) = search(world, machine, source, count, &query, direction, last).await? else {
                return Ok(None);
            };
            (hit.line, Some((query, hit)))
        }
    };
    let count = count.max(line.saturating_add(1));
    let start = line.saturating_sub(KEEP / 3).min(count.saturating_sub(KEEP));
    let lines = read(world, machine, source, start, KEEP.min(count - start)).await.map_err(|e| e.to_string())?;
    Ok(Some(Window { start, line, lines, mark }))
}

/// Find offsets count UTF-16 code units, terminal positions count cells.
fn column(text: &str, offset: u64) -> usize {
    let mut units = 0;
    let mut end = 0;
    for ch in text.chars() {
        units += ch.len_utf16() as u64;
        if units > offset {
            break;
        }
        end += ch.len_utf8();
    }
    crate::text::width(&crate::kit::viewer::widened(&text[..end]))
}

impl LinesPage {
    pub(super) fn seek(&mut self, ctx: &Ctx, key: &KeyEvent) -> Option<Act> {
        if !self.is_output()
            || key.modifiers.intersects(crossterm::event::KeyModifiers::ALT | crossterm::event::KeyModifiers::CONTROL)
        {
            return None;
        }
        let source = self.source.clone()?;
        let count = self.extent.as_ref()?.length;
        let viewer = self.viewer.as_mut()?;
        let first = viewer.first() as u64;
        let end = first + viewer.lines() as u64;
        let target = if viewer.typing() {
            if key.code != KeyCode::Enter {
                return None;
            }
            let (line, text) = viewer.submitted()?;
            if line {
                let Some(n) = text.parse::<u64>().ok().filter(|n| *n > 0 && *n <= count) else {
                    self.said = Some((ctx.words.viewer_no_line(count as usize), true));
                    return Some(Act::Stay);
                };
                Target::Line(n - 1)
            } else if !text.trim().is_empty() {
                Target::Find(text, Direction::Forward, None)
            } else {
                self.cursor.last = None;
                return Some(Act::Stay);
            }
        } else {
            match key.code {
                KeyCode::Char('n' | 'N') => {
                    let (words, hit) = self.cursor.last.clone()?;
                    Target::Find(
                        words,
                        if key.code == KeyCode::Char('n') { Direction::Forward } else { Direction::Backward },
                        Some(hit),
                    )
                }
                KeyCode::Home | KeyCode::Char('g') if first > 0 => Target::Line(0),
                KeyCode::End | KeyCode::Char('G') => {
                    if let Some(mut live) = self.tail.take() {
                        live.inherit_view(viewer);
                        *viewer = live;
                    }
                    self.follow = true;
                    self.said = None;
                    self.jump = None;
                    return Some(Act::Stay);
                }
                KeyCode::Char('p') if first > 0 => Target::Line(first - 1),
                KeyCode::PageUp | KeyCode::Up | KeyCode::Char('k' | 'b') if first > 0 && viewer.at_head() => {
                    Target::Line(first - 1)
                }
                KeyCode::PageDown | KeyCode::Down | KeyCode::Char(' ' | 'j') if viewer.at_foot(ctx) && end < count => {
                    Target::Line(end)
                }
                _ => return None,
            }
        };
        let serial = self.cursor.invalidate();
        self.follow = false;
        self.said = Some((ctx.words.lines_reading().to_string(), false));
        let machine = self.machine.clone();
        Some(Act::Ask(Ask::new(move |world| async move {
            let result = fetch(&world, &machine, &source, count, target).await;
            Came::Located(Located { source, serial, result })
        })))
    }

    pub(super) fn located(&mut self, ctx: &Ctx, located: Located) {
        if self.source.as_ref() != Some(&located.source) || self.cursor.serial != located.serial {
            return;
        }
        self.said = None;
        match located.result {
            Ok(Some(page)) => {
                let line = page.line as usize;
                self.cursor.last = page.mark;
                let found = self.cursor.last.as_ref().and_then(|(query, hit)| {
                    let text = page.lines.get(line.saturating_sub(page.start as usize))?;
                    Some((query.clone(), column(text, hit.offset)))
                });
                let mut viewer = Viewer::plain(page.start as usize, page.lines);
                self.follow = false;
                if let Some(previous) = self.viewer.take() {
                    viewer.inherit_view(&previous);
                    self.tail.get_or_insert(previous);
                }
                viewer.bound(KEEP as usize, Some(line));
                self.jump = Some(Jump { line, found });
                self.viewer = Some(viewer);
            }
            Ok(None) => {
                self.cursor.last = None;
                self.said = Some((ctx.words.kit_none_found().into(), false));
            }
            Err(why) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
        }
    }
}
