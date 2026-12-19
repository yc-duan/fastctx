//! A text on some machine read where it is, by its lines, and followed as
//! it changes: what a command writes while it runs, or a file. A long one
//! is read from its end; the lines before are read when asked for.

mod seek;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_client::World;
use fastctx_types::JobId;
use fastctx_types::access::Written;
use fastctx_types::lines::{self, Decoding, Extent, Request};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::copy;
use crate::kit::viewer::{Read, Viewer};
use crate::view::{Ask, Got, Sub, View};
use crate::{paint, text};

/// The most lines read at once: the text's end, or the lines before those
/// held.
const FILE_LINES: u64 = 5_000;
/// Logs, unlike files, support random access and server-side search.
/// Fetch several screens so the first paint needs only one round trip.
const KEEP: u64 = 192;

/// The most lines asked of the machine in one call.
const CHUNK: u64 = 1_000;

enum Came {
    /// The text as it stands: the lines from `first` to its end.
    Opened {
        source: String,
        first: usize,
        lines: Vec<String>,
        extent: Extent,
    },
    /// From `from` on it is these lines now.
    Grew {
        from: usize,
        lines: Vec<String>,
        extent: Extent,
    },
    /// The lines that come before those held.
    Earlier {
        source: String,
        first: usize,
        serial: u64,
        result: Result<Vec<String>, String>,
    },
    Located(seek::Located),
    Failed(String),
}

pub struct LinesPage {
    /// The way to the page; the last is its own name.
    crumbs: Vec<String>,
    machine: Written,
    path: String,
    decoding: Decoding,
    viewer: Option<Viewer>,
    tail: Option<Viewer>,
    jump: Option<seek::Jump>,
    /// What the machine holds open for the page, let go as it closes.
    source: Option<String>,
    extent: Option<Extent>,
    failed: Option<String>,
    /// The view stays at the end while the text grows.
    follow: bool,
    cursor: seek::Cursor,
    reading_earlier: bool,
    /// Said at the foot: what was done, or what went wrong.
    said: Option<(String, bool)>,
}

/// The lines of `source` from `start`, `count` of them at most.
async fn read(
    world: &World,
    machine: &Written,
    source: &str,
    start: u64,
    count: u64,
) -> Result<Vec<String>, fastctx_client::Error> {
    let mut held = Vec::new();
    let mut at = start;
    while at < start + count {
        let ask = (start + count - at).min(CHUNK);
        let request = Request::Read { source: source.to_string(), start: at, count: ask };
        let lines::Result::Lines { start: got, lines, .. } = world.lines(machine.clone(), request).await?.result else {
            return Err(fastctx_client::Error::Unexpected("expected lines from the requested range".into()));
        };
        if got != at {
            return Err(fastctx_client::Error::Unexpected("the source returned a different range".into()));
        }
        if lines.is_empty() {
            break;
        }
        at += lines.len() as u64;
        held.extend(lines);
    }
    Ok(held)
}

impl LinesPage {
    /// What the command `job` wrote, on the machine it runs on.
    pub fn output(
        crumbs: Vec<String>,
        machine: Written,
        path: String,
        job: JobId,
        owner: Option<&fastctx_types::Address>,
    ) -> Self {
        let archive =
            owner.map(|owner| Box::new(lines::OutputArchive { owner: owner.clone(), executor: machine.name.clone() }));
        Self::new(crumbs, machine, path, Decoding::Output { job, archive })
    }

    /// The file `path` on `machine`.
    pub fn file(crumbs: Vec<String>, machine: Written, path: String) -> Self {
        Self::new(crumbs, machine, path, Decoding::File { encoding: None })
    }

    fn new(crumbs: Vec<String>, machine: Written, path: String, decoding: Decoding) -> Self {
        let follow = matches!(decoding, Decoding::Output { .. });
        Self {
            crumbs,
            machine,
            path,
            decoding,
            viewer: None,
            tail: None,
            jump: None,
            source: None,
            extent: None,
            failed: None,
            follow,
            cursor: seek::Cursor::default(),
            reading_earlier: false,
            said: None,
        }
    }

    pub(super) fn immutable(&mut self, content: fastctx_types::session::Fingerprint, policy: Option<String>) {
        self.decoding =
            Decoding::Immutable { content, policy, annotation: None, decoding: Box::new(self.decoding.clone()) };
    }

    pub(super) fn complete(&self) -> bool {
        self.extent.as_ref().is_some_and(|extent| extent.complete)
    }

    fn is_output(&self) -> bool {
        self.decoding.output().is_some()
    }
}

impl View for LinesPage {
    fn subs(&self, _ctx: &Ctx, _top: bool) -> Vec<Sub> {
        let (machine, path, decoding) = (self.machine.clone(), self.path.clone(), self.decoding.clone());
        let grows = self.is_output();
        vec![Sub::new(format!("lines:{path}"), move |world, tell| async move {
            loop {
                let opened = world.open_lines(Some(machine.clone()), path.clone(), decoding.clone()).await;
                let (source, mut extent) = match opened.map(|reply| reply.result) {
                    Ok(lines::Result::Opened { source, extent, .. }) => (source, extent),
                    Ok(_) => return,
                    Err(error) => {
                        if !tell.tell(Came::Failed(error.to_string())) {
                            return;
                        }
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        continue;
                    }
                };
                let mut first = extent.length.saturating_sub(if grows { KEEP } else { FILE_LINES });
                match read(&world, &machine, &source, first, extent.length - first).await {
                    Ok(lines) => {
                        let opened = Came::Opened {
                            source: source.clone(),
                            first: first as usize,
                            lines,
                            extent: extent.clone(),
                        };
                        if !tell.tell(opened) {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = world.lines(machine.clone(), Request::Close { source }).await;
                        if !tell.tell(Came::Failed(error.to_string())) {
                            return;
                        }
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        continue;
                    }
                }
                // Told each time it changes, until it is whole or the
                // machine no longer answers for it.
                while !extent.complete {
                    let changed = Request::Changed { source: source.clone(), version: extent.version };
                    let Ok(reply) = world.lines(machine.clone(), changed).await else { break };
                    let lines::Result::Changed { extent: now, first_changed_line } = reply.result else { break };
                    // A text that only grows is read on from where it
                    // changed; a file rewritten is read anew.
                    let from = if grows {
                        first_changed_line.max(first).max(now.length.saturating_sub(KEEP))
                    } else {
                        now.length.saturating_sub(FILE_LINES)
                    };
                    let Ok(lines) = read(&world, &machine, &source, from, now.length.saturating_sub(from)).await else {
                        break;
                    };
                    let told = if grows {
                        Came::Grew { from: from as usize, lines, extent: now.clone() }
                    } else {
                        first = from;
                        Came::Opened { source: source.clone(), first: from as usize, lines, extent: now.clone() }
                    };
                    if !tell.tell(told) {
                        return;
                    }
                    extent = now;
                }
                if extent.complete {
                    return;
                }
                let _ = world.lines(machine.clone(), Request::Close { source }).await;
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        })]
    }

    fn left(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        let Some(source) = self.source.take() else { return Vec::new() };
        let machine = self.machine.clone();
        vec![Ask::new(move |world| async move {
            let _ = world.lines(machine, Request::Close { source }).await;
        })]
    }

    fn typing(&self) -> bool {
        self.viewer.as_ref().is_some_and(Viewer::typing)
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if let Some(viewer) = &mut self.viewer {
            viewer.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Located(located) => self.located(ctx, located),
            Came::Opened { source, first, lines, extent } => {
                self.cursor.invalidate();
                self.cursor.last = None;
                self.reading_earlier = false;
                self.jump = None;
                self.tail = None;
                self.said = None;
                self.failed = None;
                self.source = Some(source);
                self.extent = Some(extent);
                let output = self.is_output();
                match &mut self.viewer {
                    // A file read anew is read on from where the view was.
                    Some(viewer) if !output && first == 0 && viewer.first() == 0 => {
                        viewer.retext(&self.path, &lines.join("\n"));
                    }
                    _ => {
                        let mut viewer = if output || first > 0 {
                            Viewer::plain(first, lines)
                        } else {
                            Viewer::new(&self.path, &lines.join("\n"))
                        };
                        if output {
                            viewer.bound(KEEP as usize, None);
                        }
                        self.viewer = Some(viewer);
                    }
                }
            }
            Came::Grew { from, lines, extent } => {
                self.extent = Some(extent);
                if let Some(viewer) = &mut self.viewer {
                    let live = if self.follow { viewer } else { self.tail.get_or_insert_with(|| viewer.output_copy()) };
                    live.grow(from, lines);
                    live.bound(KEEP as usize, None);
                }
            }
            Came::Earlier { source, first, serial, result } => {
                if self.source.as_ref() != Some(&source) || self.cursor.serial != serial {
                    return Act::Stay;
                }
                self.reading_earlier = false;
                self.said = None;
                match result {
                    Ok(lines) => {
                        if let Some(viewer) = &mut self.viewer
                            && viewer.first() == first
                        {
                            viewer.earlier(lines);
                        }
                    }
                    Err(why) => self.said = Some((crate::problem::said(&ctx.words, &why), true)),
                }
            }
            Came::Failed(why) => {
                self.viewer = None;
                self.source = None;
                self.extent = None;
                self.failed = Some(why);
                self.cursor.invalidate();
                self.cursor.last = None;
                self.reading_earlier = false;
                self.tail = None;
                self.jump = None;
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        if !self.typing()
            && matches!(
                key.code,
                KeyCode::Home
                    | KeyCode::End
                    | KeyCode::PageUp
                    | KeyCode::PageDown
                    | KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::Char('g' | 'G' | 'k' | 'j' | ' ' | 'b' | '/' | ':' | 'n' | 'N')
            )
        {
            self.cursor.invalidate();
            self.reading_earlier = false;
            self.jump = None;
        }
        if let Some(act) = self.seek(ctx, &key) {
            return act;
        }
        let typing = self.typing();
        self.said = None;
        if let Some(viewer) = &mut self.viewer
            && let Read::Took = viewer.key(ctx, &key)
        {
            // Read back, the view no longer goes to the end as more comes;
            // gone to the end, it does again.
            if !typing {
                match key.code {
                    KeyCode::End | KeyCode::Char('G') => self.follow = true,
                    KeyCode::Up
                    | KeyCode::PageUp
                    | KeyCode::Home
                    | KeyCode::Char('k' | 'b' | 'g' | '/' | ':' | 'n' | 'N') => self.follow = false,
                    _ => {}
                }
            }
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => return Act::Back,
            KeyCode::Char('p') if !self.reading_earlier => {
                let (Some(viewer), Some(source)) = (&self.viewer, &self.source) else { return Act::Stay };
                let first = viewer.first() as u64;
                if first == 0 {
                    return Act::Stay;
                }
                self.reading_earlier = true;
                self.said = Some((words.lines_reading().to_string(), false));
                let (machine, source) = (self.machine.clone(), source.clone());
                let start = first.saturating_sub(FILE_LINES);
                let serial = self.cursor.invalidate();
                return Act::Ask(Ask::new(move |world| async move {
                    let result =
                        read(&world, &machine, &source, start, first - start).await.map_err(|error| error.to_string());
                    Came::Earlier { source, first: first as usize, serial, result }
                }));
            }
            KeyCode::Char('y') => {
                if let Some(viewer) = &self.viewer {
                    self.said = Some(match copy::copy(&viewer.text()) {
                        copy::Copied::Here => (words.copied_here().to_string(), false),
                        copy::Copied::Terminal => (words.copied_terminal().to_string(), false),
                        copy::Copied::Not(why) => (format!("{}{}{why}", words.not_copied(), words.colon()), true),
                    });
                }
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut parts = paint::frame(area);
        // Long logs use the terminal's full width rather than the measure
        // of a prose column. Keep the gutter and status aligned.
        if self.is_output() {
            let column = |part: Rect| Rect::new(area.x + 2, part.y, area.width.saturating_sub(4), part.height);
            parts.header = column(parts.header);
            parts.body = column(parts.body);
            parts.note = column(parts.note);
            parts.footer = column(parts.footer);
        }
        // How the text stands: still written or whole, and how long it is.
        let mut facts = Vec::new();
        if let Some(extent) = &self.extent {
            if self.is_output() {
                facts.push(
                    if extent.complete {
                        words.lines_over()
                    } else if self.follow {
                        words.pick("跟随中", "Following")
                    } else {
                        words.lines_running()
                    }
                    .to_string(),
                );
            }
            facts.push(words.lines_count(extent.length));
        }
        let right = Line::from(Span::styled(facts.join("  ·  "), look.text(Role::Muted)));
        paint::header(frame.buffer_mut(), parts.header, look, &self.crumbs, &right);
        let body = Rect { height: parts.body.height + 1, ..parts.body };
        let mut keys: Vec<(&str, &str)> = Vec::new();
        match &mut self.viewer {
            Some(viewer) => {
                viewer.measure(body);
                if self.follow {
                    viewer.end(ctx);
                } else if let Some(jump) = self.jump.take() {
                    viewer.locate(ctx, jump.line, jump.found);
                }
                viewer.draw(ctx, frame, body);
                keys.extend(viewer.keys(ctx));
                keys.push(("← →", words.pick("横移", "Pan")));
                if self.cursor.last.is_some() {
                    keys.push(("n/N", words.pick("下处/上处", "Next/previous")));
                }
                if !self.follow && (self.tail.is_some() || self.extent.as_ref().is_some_and(|extent| !extent.complete))
                {
                    keys.push(("G", words.pick("跟随", "Follow")));
                }
                if viewer.first() > 0 {
                    keys.push(("p", words.lines_earlier()));
                }
                keys.push(("y", words.key_copy()));
            }
            None => {
                let said = match &self.failed {
                    Some(why) => Line::from(Span::styled(
                        format!("{}{}{}", words.lines_unreadable(), words.colon(), text::first_line(why)),
                        look.text(Role::Wrong),
                    )),
                    None => Line::from(Span::styled(words.lines_reading(), look.text(Role::Faint))),
                };
                paint::line(frame.buffer_mut(), body.x, body.y, body.width, &said, &Line::default(), false, look);
            }
        }
        keys.push(("Esc", words.kit_back()));
        let buffer = frame.buffer_mut();
        if let Some((said, wrong)) = &self.said {
            let role = if *wrong { Role::Wrong } else { Role::Faint };
            let line = Line::from(Span::styled(said.clone(), look.text(role)));
            paint::ground(buffer, parts.note, look);
            paint::line(buffer, parts.note.x, parts.note.y, parts.note.width, &line, &Line::default(), false, look);
        }
        paint::footer(buffer, parts.footer, look, &keys);
    }
}
