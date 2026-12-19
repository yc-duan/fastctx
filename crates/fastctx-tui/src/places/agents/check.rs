//! Exercise the same MCP endpoint as `fastctx doctor run`.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_install::check_run::{self, Report};
use fastctx_types::MachineName;
use ratatui::{Frame, layout::Rect, text::Line};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::scroll::Scroll;
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, View};

pub(super) struct Check {
    crumbs: Vec<String>,
    target: MachineName,
    result: Option<Result<Report, String>>,
    scroll: Scroll,
}

impl Check {
    pub fn new(mut crumbs: Vec<String>, target: MachineName, title: &str) -> Self {
        crumbs.push(title.to_owned());
        Self { crumbs, target, result: None, scroll: Scroll::default() }
    }

    fn probe(&self) -> Ask {
        let target = self.target.clone();
        Ask::new(move |_| async move { check_run::from_cli(Some(target)).await.map_err(|e| e.to_string()) })
    }
}

impl View for Check {
    fn start(&mut self, _: &Ctx) -> Vec<Ask> {
        vec![self.probe()]
    }

    fn key(&mut self, _: &Ctx, key: KeyEvent) -> Act {
        if self.scroll.key(&key) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            KeyCode::Enter if self.result.is_some() => {
                self.result = None;
                self.scroll.reset();
                Act::Ask(self.probe())
            }
            _ => Act::Stay,
        }
    }

    fn got(&mut self, _: &Ctx, got: Got) -> Act {
        if let Ok(result) = got.downcast::<Result<Report, String>>() {
            self.result = Some(*result);
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let words = &ctx.words;
        let parts = paint::frame(area);
        let buffer = frame.buffer_mut();
        paint::header(buffer, parts.header, &ctx.look, &self.crumbs, &Line::default());
        let mut rows = Vec::new();
        let mut line = |value: &str, role| {
            rows.extend(
                text::wrap_plain(value, ctx.look.text(role), parts.body.width as usize).into_iter().map(Row::new),
            );
        };
        line(words.check_details(), Role::Muted);
        line(&format!("fastctx doctor run {}", self.target), Role::Text);
        let mut keys = Vec::new();
        match &self.result {
            Some(Ok(report)) => {
                if let Some(error) = &report.problem {
                    line(&format!("{:?} · {}", report.stage, crate::problem::said(words, error)), Role::Wrong);
                } else {
                    line(&words.run_verified(self.target.as_str()), Role::Alive);
                }
                let version = report.server.as_deref().unwrap_or("—");
                line(&format!("Fastctx {version} · {} ms", report.elapsed_ms), Role::Muted);
            }
            Some(Err(why)) => line(why, Role::Wrong),
            None => line(words.kit_working(), Role::Muted),
        }
        if self.result.is_some() {
            keys.push(("Enter", words.run_check()));
        }
        keys.push(("Esc", words.kit_back()));
        self.scroll.draw(ctx, buffer, parts.body, &rows);
        paint::footer(buffer, parts.footer, &ctx.look, &keys);
    }
}
