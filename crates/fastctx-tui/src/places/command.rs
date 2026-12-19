//! Inspect a command without leaving the transcript's place. The command,
//! captured reply and retained log are independent, read-only views.

use super::lines::LinesPage;
use crate::{
    app::{Act, Ctx},
    design::Role,
    kit::{copy, viewer::Viewer},
    pages, paint, text,
    view::{Ask, Got, Sub, View},
};
use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::{
    Address,
    run::{EndedHow, ExitStatus, RunState},
    session::{Content, Does, Tool, ToolStatus},
};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Script,
    Output,
    Capture,
}

struct Running {
    owner: Address,
    job: fastctx_types::JobId,
    at: fastctx_types::access::Written,
    path: String,
}

struct Finished(Option<(EndedHow, Option<ExitStatus>, bool)>);

impl Running {
    fn finish(self) -> Ask {
        Ask::new(move |world| async move {
            // The log can close just before its supervisor publishes the end.
            for delay in [0, 250, 1000] {
                if delay > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                }
                let Ok((_, record)) = world.job(&self.job, Some(&self.at)).await else { break };
                if record.owner.resident() != Some(&self.owner) || record.output != self.path {
                    break;
                }
                if let Some(end) = record.end {
                    return Finished(Some((
                        end.how,
                        record.exit.map(|exit| exit.status),
                        record.output_lost.is_some(),
                    )));
                }
            }
            Finished(None)
        })
    }
}

pub(crate) struct Command {
    machine: String,
    status: String,
    bad: bool,
    running: Option<Running>,
    mode: Mode,
    input: Viewer,
    captured: Viewer,
    output: Option<LinesPage>,
    note: Option<String>,
}

impl Command {
    pub(crate) fn open(ctx: &Ctx, owner: &Address, tool: &Tool) -> Option<Self> {
        let Does::Command { command, exit, .. } = &tool.does else { return None };
        let w = &ctx.words;
        let run = tool.run.as_deref();
        let machine = run.map(|r| &r.machine).or(tool.machine.as_ref()).unwrap_or(&owner.machine);
        let output = run.and_then(|r| {
            let out = r.output.as_ref()?;
            let job = r.job.as_ref()?;
            let mut page = LinesPage::output(
                vec![job.to_string()],
                (&out.machine).into(),
                out.path.clone(),
                job.clone(),
                Some(owner),
            );
            if let Some(content) = &out.content
                && !matches!(r.state, RunState::Running | RunState::Exited { .. })
            {
                page.immutable(content.clone(), out.policy.clone());
            }
            Some(page)
        });
        let running = run.and_then(|r| {
            if !matches!(r.state, RunState::Running | RunState::Exited { .. }) {
                return None;
            }
            let out = r.output.as_ref()?;
            Some(Running {
                owner: owner.clone(),
                job: r.job.clone()?,
                at: (&out.machine).into(),
                path: out.path.clone(),
            })
        });
        let bad = matches!(tool.status, ToolStatus::Failed | ToolStatus::Cut | ToolStatus::Declined)
            || exit.is_some_and(|e| e != 0)
            || run.is_some_and(|r| match r.state {
                RunState::Ended { status } | RunState::Exited { status, .. } => status != ExitStatus::Code(0),
                RunState::Interrupted { .. } | RunState::Failed { .. } => true,
                _ => false,
            });
        let status = match run.map(|r| &r.state) {
            Some(RunState::Ended { status }) => w.told_how(&status.to_string()),
            Some(RunState::Exited { status, remaining }) => {
                format!("{} · {} {}", w.told_how(&status.to_string()), remaining, w.pick("个子进程", "children"))
            }
            Some(RunState::Stopped) => w.pick("已停止", "Stopped").into(),
            Some(RunState::Interrupted { .. }) => w.pick("中断", "Interrupted").into(),
            Some(RunState::Failed { .. }) => w.pick("启动失败", "Launch failed").into(),
            Some(RunState::Running) => String::new(),
            None => match exit {
                Some(code) => format!("{} {code}", w.pick("退出码", "Exit")),
                None if bad => w.pick("未完成", "Unfinished").into(),
                None => String::new(),
            },
        };
        let mut text = tool
            .output
            .iter()
            .filter_map(|part| match part {
                Content::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        if text.is_empty() {
            text = w.pick("未记录文字输出", "No captured text output").into();
        }
        let mode = if output.is_some() { Mode::Output } else { Mode::Capture };
        let captured = Viewer::plain(0, text.lines().map(str::to_owned).collect());
        Some(Self {
            machine: machine.to_string(),
            status,
            bad,
            running,
            mode,
            input: Viewer::new("command.sh", command),
            captured,
            output,
            note: None,
        })
    }

    fn viewer(&mut self) -> &mut Viewer {
        if self.mode == Mode::Script { &mut self.input } else { &mut self.captured }
    }
}

impl View for Command {
    fn subs(&self, ctx: &Ctx, top: bool) -> Vec<Sub> {
        self.output.as_ref().map_or_else(Vec::new, |log| log.subs(ctx, top))
    }
    fn left(&mut self, ctx: &Ctx) -> Vec<Ask> {
        self.output.as_mut().map_or_else(Vec::new, |log| log.left(ctx))
    }
    fn got(&mut self, ctx: &Ctx, data: Got) -> Act {
        let data = match data.downcast::<Finished>() {
            Ok(done) => {
                let w = &ctx.words;
                self.status = match done.0 {
                    Some((how, exit, lost)) => {
                        self.bad = lost
                            || exit.is_some_and(|status| status != ExitStatus::Code(0))
                            || matches!(how, EndedHow::Interrupted { .. } | EndedHow::Failed { .. });
                        let mut status = match how {
                            EndedHow::Finished => {
                                exit.map(|s| w.told_how(&s.to_string())).unwrap_or_else(|| w.told_how("finished"))
                            }
                            EndedHow::Stopped => w.told_how("stopped"),
                            EndedHow::Interrupted { .. } => w.told_how("interrupted"),
                            EndedHow::Failed { .. } => w.told_how("failed"),
                        };
                        if lost {
                            status.push_str(w.pick(" · 输出不完整", " · incomplete output"));
                        }
                        status
                    }
                    None => w.pick("退出状态未知", "Exit status unknown").into(),
                };
                return Act::Stay;
            }
            Err(data) => data,
        };
        let Some(log) = &mut self.output else { return Act::Stay };
        let action = log.got(ctx, data);
        if log.complete()
            && let Some(running) = self.running.take()
        {
            return Act::All(vec![action, Act::Ask(running.finish())]);
        }
        action
    }
    fn typing(&self) -> bool {
        match self.mode {
            Mode::Output => self.output.as_ref().is_some_and(View::typing),
            Mode::Script => self.input.typing(),
            Mode::Capture => self.captured.typing(),
        }
    }
    fn paste(&mut self, ctx: &Ctx, s: String) -> Act {
        if self.mode == Mode::Output
            && let Some(log) = &mut self.output
        {
            return log.paste(ctx, s);
        }
        self.viewer().paste(&s);
        Act::Stay
    }
    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        self.note = None;
        if !self.typing() {
            match key.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => return Act::Back,
                KeyCode::Tab | KeyCode::BackTab => {
                    self.mode = match (self.mode, key.code == KeyCode::BackTab, self.output.is_some()) {
                        (Mode::Script, true, _) | (Mode::Output, false, _) | (Mode::Script, _, false) => Mode::Capture,
                        (Mode::Script, false, true) | (Mode::Capture, true, true) => Mode::Output,
                        _ => Mode::Script,
                    };
                    return Act::Stay;
                }
                KeyCode::Char('i') => {
                    self.mode = Mode::Script;
                    return Act::Stay;
                }
                KeyCode::Char('o') => {
                    self.mode = if self.output.is_some() { Mode::Output } else { Mode::Capture };
                    return Act::Stay;
                }
                KeyCode::Char('y') if self.mode != Mode::Output => {
                    self.note = Some(match copy::copy(&self.viewer().text()) {
                        copy::Copied::Here => ctx.words.copied_here().to_string(),
                        copy::Copied::Terminal => ctx.words.copied_terminal().to_string(),
                        copy::Copied::Not(why) => why,
                    });
                    return Act::Stay;
                }
                _ => {}
            }
        }
        if self.mode == Mode::Output
            && let Some(log) = &mut self.output
        {
            return log.key(ctx, key);
        }
        self.viewer().key(ctx, &key);
        Act::Stay
    }
    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let w = &ctx.words;
        let look = &ctx.look;
        let mut tabs = vec![Span::styled("Tab  ", look.text(Role::Faint))];
        for (mode, name) in [
            (Mode::Script, w.pick("输入", "Input")),
            (Mode::Output, w.pick("完整输出", "Full log")),
            (Mode::Capture, w.pick("当时返回", "Captured")),
        ] {
            if mode == Mode::Output && self.output.is_none() {
                continue;
            }
            let ink = if self.mode == mode { look.raised(Role::Accent) } else { look.text(Role::Muted) };
            tabs.push(Span::styled(format!(" {name} "), ink));
        }
        let facts = [self.machine.as_str(), self.status.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        let right = Line::from(Span::styled(facts, look.text(if self.bad { Role::Wrong } else { Role::Muted })));
        paint::line(
            frame.buffer_mut(),
            area.x + 2,
            area.y,
            area.width.saturating_sub(4),
            &Line::from(tabs),
            &right,
            false,
            look,
        );
        let inner = Rect::new(area.x, area.y + 2, area.width, area.height.saturating_sub(2));
        if self.mode == Mode::Output
            && let Some(log) = &mut self.output
        {
            log.draw(ctx, frame, inner);
            return;
        }
        let body = Rect::new(inner.x + 2, inner.y, inner.width.saturating_sub(4), inner.height.saturating_sub(1));
        self.viewer().draw(ctx, frame, body);
        let footer = Rect::new(body.x, body.bottom(), body.width, 1);
        if let Some(note) = &self.note {
            text::Layout::default().write_line(frame.buffer_mut(), footer, &pages::quiet(ctx, note.clone()));
        } else {
            let mut keys = self.viewer().keys(ctx);
            keys.extend([("← →", w.pick("横移", "Pan")), ("y", w.key_copy()), ("Esc", w.kit_back())]);
            paint::footer(frame.buffer_mut(), footer, look, &keys);
        }
    }
}
