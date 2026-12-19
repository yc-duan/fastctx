//! Old jobs are local to the original installation. Reading or exporting
//! a log cannot launch the recorded command.

use crate::{
    app::{Act, Ctx},
    design::Role,
    kit::{
        fields::{Form, Formed},
        save,
    },
    pages::{List, Page, Sheet, quiet, sheet_beside, sheet_width, width_beside, wrong},
    paint::Row,
    text,
    view::{Ask, Got, View},
};
use crossterm::event::{KeyCode, KeyEvent};
use fastctx_install::upgrade::history::{self, Inventory, Preview, State};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
};

enum ResultOf {
    List(Result<Inventory, String>),
    Read(String, Result<Preview, String>),
    Saved(Result<bool, String>),
}

#[derive(Default)]
struct Jobs {
    crumbs: Vec<String>,
    list: List,
    first: usize,
    items: Option<Inventory>,
    opening: Option<(String, Preview)>,
    form: Option<Form>,
    busy: bool,
    message: Option<(bool, String)>,
}

pub(super) fn open(ctx: &Ctx, mut crumbs: Vec<String>) -> Act {
    crumbs.push(ctx.words.pick("旧版作业", "0.x jobs").to_owned());
    Act::Push(Page::View(Box::new(Jobs { crumbs, ..Default::default() })))
}

fn read() -> Ask {
    Ask::new(|_| async {
        let result = tokio::task::spawn_blocking(history::local_list).await;
        ResultOf::List(result.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())))
    })
}

impl Jobs {
    fn load(&mut self) -> Ask {
        self.busy = true;
        self.message = None;
        self.opening = None;
        read()
    }

    fn selected(&self) -> Option<&history::Job> {
        self.items.as_ref()?.jobs.get(self.list.selected)
    }

    fn accept(&mut self, ctx: &Ctx, result: ResultOf) -> Result<(), String> {
        self.busy = false;
        match result {
            ResultOf::List(result) => {
                let items = result?;
                self.list.selected = self.list.selected.min(items.jobs.len().saturating_sub(1));
                self.items = Some(items);
            }
            ResultOf::Read(selector, result) => {
                self.opening = Some((selector, result?));
            }
            ResultOf::Saved(result) => {
                let partial = result?;
                self.form = None;
                self.message = Some((
                    false,
                    if partial {
                        ctx.words.pick("已导出留存部分", "Saved the available portion")
                    } else {
                        ctx.words.pick("已导出输出", "Output saved")
                    }
                    .into(),
                ));
            }
        }
        Ok(())
    }
}

impl View for Jobs {
    fn start(&mut self, _: &Ctx) -> Vec<Ask> {
        vec![self.load()]
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        if let Ok(result) = got.downcast::<ResultOf>()
            && let Err(error) = self.accept(ctx, *result)
        {
            if let Some(form) = &mut self.form { form.failed(error) } else { self.message = Some((true, error)) }
        }
        Act::Stay
    }

    fn typing(&self) -> bool {
        self.form.is_some()
    }

    fn paste(&mut self, _: &Ctx, value: String) -> Act {
        if let Some(form) = &mut self.form {
            form.paste(&value)
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.busy {
            if self.form.is_none() && matches!(key.code, KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q')) {
                return Act::Back;
            }
            return Act::Stay;
        }
        if let Some(form) = &mut self.form {
            match form.key(ctx, &key) {
                Formed::Nothing => {}
                Formed::Left => self.form = None,
                Formed::Send => {
                    let path = save::whole_path(&form.text("path"));
                    form.working(ctx);
                    let Some(job) = self.selected() else { return Act::Stay };
                    let selector = job.selector.clone();
                    self.busy = true;
                    return Act::Ask(Ask::new(move |_| async move {
                        let result =
                            tokio::task::spawn_blocking(move || history::local_job(&selector)?.save(&path)).await;
                        ResultOf::Saved(result.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())))
                    }));
                }
            }
            return Act::Stay;
        }
        if matches!(key.code, KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q')) {
            return Act::Back;
        }
        if key.code == KeyCode::Char('r') {
            return Act::Ask(self.load());
        }
        if self.list.key(&key, self.items.as_ref().map_or(0, |v| v.jobs.len())) {
            return Act::Stay;
        }
        let Some(job) = self.selected() else { return Act::Stay };
        match key.code {
            KeyCode::Enter => {
                let selector = job.selector.clone();
                self.busy = true;
                self.message = None;
                return Act::Ask(Ask::new(move |_| async move {
                    let which = selector.clone();
                    let result = tokio::task::spawn_blocking(move || history::local_job(&which)?.preview()).await;
                    ResultOf::Read(
                        selector,
                        result.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())),
                    )
                }));
            }
            KeyCode::Char('e') => {
                self.form = Some(save::form(
                    ctx,
                    &format!("fastctx-{}", job.id),
                    "log",
                    ctx.words.pick("导出作业输出", "Export output"),
                    ctx.words.pick("保留原始字节，不覆盖已有文件。", "Original bytes. Choose a new filename."),
                ));
            }
            _ => {}
        }
        Act::Stay
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let w = &ctx.words;
        let style = ctx.look.text(Role::Text);
        let mut rows = Vec::new();
        let mut detail = Vec::new();
        let room = sheet_width(area).unwrap_or_else(|| width_beside(area));
        let jobs = self.items.as_ref();
        let count = jobs.map_or(0, |v| v.jobs.len());
        let margin = usize::from(area.height).max(1);
        let first = self.list.selected.saturating_sub(margin);
        let end = self.list.selected.saturating_add(margin + 1).min(count);
        self.list.shift_window(self.first, first);
        self.first = first;
        if let Some(items) = jobs {
            if !items.problems.is_empty() {
                rows.push(Row::new(wrong(
                    ctx,
                    format!("{} · {}", items.problems.len(), w.pick("无法读取", "unreadable")),
                )));
            }
            if count == 0 {
                rows.push(Row::new(quiet(ctx, w.pick("没有留存作业", "No jobs retained"))));
            }
            for (i, job) in items.jobs.iter().enumerate().take(end).skip(first) {
                let line = format!("{}   {}", job.id, text::first_line(&job.command));
                rows.push(Row::new(Span::styled(line, style)).item(i));
            }
        }
        if let Some(job) = self.selected() {
            let state = match job.status {
                State::Exited { code } => format!("{} {code}", w.pick("退出码", "Exit code")),
                State::Running => w.pick("运行中", "Running").into(),
                State::Interrupted => w.pick("中断", "Interrupted").into(),
                State::Killed => w.pick("已停止", "Stopped").into(),
                State::Unknown => w.pick("状态未知", "Unknown").into(),
            };
            detail.push(Row::new(quiet(ctx, format!("{} · {state}", job.started_at))));
            detail.push(Row::new(quiet(ctx, job.cwd.clone())));
            detail.extend(text::wrap_plain(&job.command, style, room).into_iter().map(Row::new));
            detail.push(Row::blank());
            if let Some((_, preview)) = self.opening.as_ref().filter(|(id, _)| id == &job.selector) {
                if preview.partial || preview.more || preview.lossy {
                    detail.push(Row::new(quiet(
                        ctx,
                        w.pick("部分预览，导出可取全部留存字节", "Preview. Export for all available bytes."),
                    )));
                }
                detail.extend(text::wrap_plain(&preview.text, style, room).into_iter().map(Row::new));
            } else {
                detail.push(Row::new(quiet(ctx, w.pick("按 Enter 预览输出", "Press Enter to read output"))));
            }
            if sheet_width(area).is_none() {
                let at = rows.len().saturating_sub(end - first) + (self.list.selected - first) + 1;
                rows.splice(at..at, detail.drain(..));
            }
        }
        let right = Line::from(count.to_string());
        let note = if self.busy {
            Some(quiet(ctx, w.pick("正在读取…", "Working…")))
        } else {
            self.message.as_ref().map(|(bad, s)| if *bad { wrong(ctx, s.clone()) } else { quiet(ctx, s.clone()) })
        };
        let keys = vec![
            ("Enter", w.pick("预览", "Read")),
            ("e", w.pick("导出", "Export")),
            ("r", w.pick("刷新", "Refresh")),
            ("Esc", w.kit_back()),
        ];
        let sheet = Sheet { place: None, crumbs: self.crumbs.clone(), right, rows, keys, note };
        sheet_beside(ctx, frame, area, &sheet, &mut self.list, &detail);
        if let Some(form) = &mut self.form {
            form.draw_panel(ctx, frame, area, None);
        }
    }
}
