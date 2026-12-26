//! Two independent account choices. The conversation pages open the
//! same editors with an optional preview of the current plan.
use super::{Act, Ask, Ctx, Got, KeyCode, KeyEvent, List, Role, Row, Sheet, View, Who};
use crate::{pages, places::side::background, text};
use fastctx_types::background::{Action, Answer, Role as Task, View as Selection};
use ratatui::{Frame, layout::Rect, text::Span};

const TASKS: [Task; 2] = [Task::Goal, Task::Plan];
struct Loaded(usize, Result<Selection, String>);
pub(super) struct Tasks {
    who: Who,
    crumbs: Vec<String>,
    list: List,
    state: [Option<Result<Selection, String>>; 2],
}

impl Tasks {
    pub fn new(mut crumbs: Vec<String>, who: Who, ctx: &Ctx) -> Self {
        crumbs.push(ctx.words.pick("目标与计划", "Goals and plans").into());
        Self { who, crumbs, list: List::default(), state: [None, None] }
    }
    fn load(&self) -> Vec<Ask> {
        TASKS
            .into_iter()
            .enumerate()
            .map(|(i, role)| {
                let who = self.who.clone();
                Ask::new(move |world| async move {
                    let result =
                        fastctx_client::background::request(&world, &who.hub, &who.account, Action::View { role })
                            .await;
                    Loaded(
                        i,
                        match result {
                            Ok(Answer::View { view }) => Ok(view),
                            Ok(_) => Err("expected background preferences".into()),
                            Err(e) => Err(e.to_string()),
                        },
                    )
                })
            })
            .collect()
    }
}

impl View for Tasks {
    fn start(&mut self, _: &Ctx) -> Vec<Ask> {
        self.load()
    }
    fn shown(&mut self, _: &Ctx) -> Vec<Ask> {
        self.load()
    }
    fn got(&mut self, _: &Ctx, got: Got) -> Act {
        if let Ok(data) = got.downcast::<Loaded>() {
            let Loaded(index, read) = *data;
            self.state[index] = Some(read);
        }
        Act::Stay
    }
    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.list.key(&key, 2) {
            return Act::Stay;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => Act::Back,
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => background::assignment(
                ctx,
                self.who.hub.clone(),
                self.who.account.clone(),
                TASKS[self.list.selected],
                self.crumbs.clone(),
                None,
            ),
            KeyCode::Char('r') => Act::All(self.load().into_iter().map(Act::Ask).collect()),
            _ => Act::Stay,
        }
    }
    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let w = &ctx.words;
        let mut rows = Vec::new();
        let mut detail = Vec::new();
        let wide = pages::sheet_width(area);
        let width = wide.unwrap_or_else(|| pages::width_beside(area));
        let selected = self.list.selected;
        for (i, task) in TASKS.iter().enumerate() {
            let (name,what,more)=match task{
                Task::Goal=>(w.pick("目标复核","Goal review"),
                    w.pick("在对话中设定目标，智能体会持续工作，直到完成、遇到阻碍或目标暂停。","Set a goal in a conversation to keep work going until it is complete, blocked or paused."),
                    w.pick("开启复核后，意外停下或报告阻碍时，复核智能体会检查还有什么可做。暂停立即生效。","With review on, the reviewer checks for unfinished work after an unexpected stop or a blocker. Pauses take effect immediately.")),
                Task::Plan=>(w.pick("计划概览","Plan summary"),
                    w.pick("每次写完概览，都会在对话中的相应位置显示一张卡片。","Each finished plan summary appears in the conversation at its publication time."),
                    w.pick("保存新版计划时提炼步骤。可选插图，终端只显示步骤。","Saving a new plan refreshes the steps. Illustrations are optional. The terminal shows text.")),
            };
            let setting = self.state[i].as_ref().and_then(|v| v.as_ref().ok()).and_then(|v| v.settings.as_ref());
            let on = setting.is_some_and(|s| s.on);
            let state = match self.state[i].as_ref() {
                None => w.lines_reading(),
                Some(Err(_)) => w.pick("读取失败", "Unavailable"),
                _ if on => w.kit_on(),
                _ => w.kit_off(),
            };
            if i > 0 {
                rows.push(Row::blank());
            }
            rows.push(
                Row::new(pages::title(ctx, name))
                    .right(Span::styled(state, ctx.look.text(if on { Role::Alive } else { Role::Muted })))
                    .item(i),
            );
            if let Some(s) = setting {
                rows.push(
                    Row::new(pages::quiet(
                        ctx,
                        format!(
                            "{} · {}",
                            crate::places::task_login::place(w, &s.runner),
                            s.runner.model.as_deref().unwrap_or(w.pick("自动选择", "Automatic"))
                        ),
                    ))
                    .item(i),
                );
            }
            if i != selected {
                continue;
            }
            if wide.is_some() {
                detail.push(Row::new(pages::title(ctx, name)));
                detail.push(Row::blank());
            }
            for paragraph in [what, more] {
                detail.extend(text::wrap_plain(paragraph, ctx.look.text(Role::Text), width).into_iter().map(Row::new));
                detail.push(Row::blank());
            }
            if let Some(Err(why)) = &self.state[i] {
                detail.push(Row::new(pages::wrong(ctx, crate::problem::said(w, why))));
            }
            if *task == Task::Plan
                && let Some(s) = setting
            {
                detail.push(Row::new(pages::quiet(
                    ctx,
                    if s.illustrated() {
                        w.pick("文字和插图", "Text and illustrations")
                    } else {
                        w.pick("仅文字", "Text only")
                    },
                )));
            }
            if wide.is_none() {
                rows.append(&mut detail);
            }
        }
        let sheet = Sheet {
            place: None,
            crumbs: self.crumbs.clone(),
            rows,
            right: pages::quiet(ctx, self.who.account.to_string()),
            keys: vec![("Enter", w.pick("设置", "Set up")), ("r", w.pick("刷新", "Refresh")), ("Esc", w.kit_back())],
            note: None,
        };
        pages::sheet_beside(ctx, frame, area, &sheet, &mut self.list, &detail);
    }
}
