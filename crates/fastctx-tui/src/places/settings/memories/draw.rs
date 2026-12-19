//! Reading a memory keeps the list next to its text and the original
//! quotation on wide terminals. The same material follows the narrow list.

use super::*;
use crate::{
    design::Role,
    pages::{Sheet, quiet, sheet_beside, sheet_width, width_beside, wrong},
    paint::{self, Row},
    text,
};
use fastctx_types::memories::{Stage, problems};
use ratatui::text::{Line, Span};

impl Memories {
    pub(super) fn paint(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let w = &ctx.words;
        let look = &ctx.look;
        let muted = look.text(Role::Muted);
        let normal = look.text(Role::Text);
        let mut rows = Vec::new();
        let mut detail = Vec::new();
        let mut count = 0;
        let room = sheet_width(area).unwrap_or_else(|| width_beside(area));
        let visible = self.visible();
        let mut migration = false;
        let mut journal = false;
        let mut settings_page = false;
        let first_use = self.current.as_ref().filter(|reading| reading.view.settings.is_none());
        if let Some(reading) = first_use {
            rows = self.introduction(ctx, area, &reading.view);
        } else if let Some(reading) = &self.current {
            let view = &reading.view;
            let settings = view.settings.as_ref();
            let on = settings.is_some_and(|s| s.on);
            migration = settings.is_some_and(|s| s.import.is_some());
            let chapter = if migration && self.chapter == Chapter::Archive { Chapter::Setup } else { self.chapter };
            journal = chapter == Chapter::Activity;
            settings_page = chapter == Chapter::Setup;
            rows.push(journal::chapters(ctx, chapter, width_beside(area)));
            rows.push(Row::blank());
            let label = if migration && !on {
                w.pick("迁移已暂停", "Migration paused")
            } else if view.status.as_ref().is_some_and(|s| s.waiting_source && Some(s.settings) == view.version) {
                w.pick("等待来源电脑上线", "Waiting for source computer")
            } else if !on {
                w.kit_off()
            } else {
                match view.status.as_ref().filter(|s| Some(s.settings) == view.version).map(|s| &s.stage) {
                    Some(Stage::Ready) => w.kit_on(),
                    Some(Stage::Limited) => w.pick("已达今日上限", "Daily limit reached"),
                    Some(Stage::Failed) => w.pick("上次未完成", "Last run failed"),
                    Some(Stage::Running) => w.pick("正在整理", "Organizing"),
                    Some(Stage::Waiting) if view.status.as_ref().is_some_and(|s| s.problem.is_none()) => {
                        w.pick("正在重新读取", "Reading again")
                    }
                    Some(Stage::Waiting) => w.pick("等待登录", "Waiting for login"),
                    None => w.pick("等待电脑确认", "Waiting for computer"),
                }
            };
            if settings_page {
                rows.push(Row::new(Span::styled(label, normal)));
                if let Some(settings) = settings {
                    let model = settings.runner.model.as_deref().unwrap_or("GPT");
                    let effort = settings.runner.effort.as_deref().unwrap_or_else(|| w.pick("自动", "Auto"));
                    let login = settings.runner.dir.file_name().and_then(|s| s.to_str()).unwrap_or("Codex");
                    rows.push(Row::new(quiet(
                        ctx,
                        format!("{} · {login} · {model} · {effort}", settings.runner.machine),
                    )));
                    if let Some(status) = &view.status {
                        let total = status.input.saturating_add(status.output);
                        rows.push(Row::new(quiet(
                            ctx,
                            format!("{} UTC · {} / {} · {total} tokens", status.day, status.runs, settings.daily),
                        )));
                        let requests = w.pick("已报告请求", "Reported calls");
                        let cached = w.pick("缓存输入", "Cached input");
                        rows.push(Row::new(quiet(
                            ctx,
                            format!("{requests} {} · {cached} {}", status.requests, status.cached),
                        )));
                        if settings.import.is_some() || status.import_complete {
                            let details = if status.import == settings.import || status.import_complete {
                                format!(
                                    "{} {} · {} {} · {} {}",
                                    w.pick("已处理", "Processed"),
                                    status.imported,
                                    w.pick("待处理", "Pending"),
                                    status.remaining,
                                    w.pick("已跳过", "Skipped"),
                                    status.skipped
                                )
                            } else {
                                w.pick("已提交导入", "Import requested").to_string()
                            };
                            rows.push(Row::new(quiet(ctx, details)));
                        }
                        if status.unreported > 0 {
                            rows.push(Row::new(quiet(
                                ctx,
                                format!("{} · {}", w.pick("用量未返回", "Usage not reported"), status.unreported),
                            )));
                        }
                        if on
                            && Some(status.settings) == view.version
                            && let Some(issue) = status.problem.as_deref()
                        {
                            let reason = match issue {
                                problems::WORKBENCH => w.pick("请检查 Codex 登录和工作台开关。", problems::WORKBENCH),
                                problems::UNCONFIRMED => {
                                    w.pick("模型未确认读完整批资料，本轮未提交的改动已丢弃。", problems::UNCONFIRMED)
                                }
                                problems::UNFINISHED => {
                                    w.pick("整理未完成，请检查 Codex 登录、型号和来源电脑。", problems::UNFINISHED)
                                }
                                problems::LOGIN => w.pick("请确认所选 Codex 账号仍在登录。", problems::LOGIN),
                                problems::MODEL => w.pick("请重新选择可用的 GPT 型号和推理强度。", problems::MODEL),
                                problems::LIMIT => w.pick("所选 Codex 登录已达用量上限。", problems::LIMIT),
                                problems::FULL => w.pick("记忆已满。请先导出，再移除过期内容。", problems::FULL),
                                _ => issue,
                            };
                            if status.failed_turns >= problems::MAX_FAILED_TURNS {
                                rows.push(Row::new(quiet(
                                    ctx,
                                    w.pick("已停自动重试，按 o 继续", "Retries stopped. Press o to retry."),
                                )));
                            }
                            rows.extend(
                                text::wrap_plain(reason, look.text(Role::Wrong), width_beside(area))
                                    .into_iter()
                                    .map(Row::new),
                            );
                        }
                    }
                }
                if migration {
                    let message = w.pick(
                        "原件已保留。迁移结束前，新对话不会交给记忆智能体整理。",
                        "Originals are kept. New chats wait until migration finishes.",
                    );
                    rows.push(Row::blank());
                    rows.extend(text::wrap_plain(message, muted, width_beside(area)).into_iter().map(Row::new));
                }
                let note = w.pick("记忆由所选的 Codex 登录整理。项目各自保存，无项目对话共用个人记忆。关闭后保留档案，停止自动整理和引用。","Your chosen Codex login organizes each project separately. Conversations outside projects share personal memories. Switching off keeps the archive and stops organization and recall.");
                detail.push(Row::new(crate::pages::title(ctx, w.pick("整理范围", "What gets organized"))));
                detail.push(Row::blank());
                detail.extend(text::wrap_plain(note, muted, room).into_iter().map(Row::new));
                if sheet_width(area).is_none() {
                    rows.push(Row::blank());
                    rows.append(&mut detail);
                }
            } else if journal {
                let (events, about) = self.journal.rows(ctx, reading, room, sheet_width(area).is_some());
                rows.extend(events);
                detail = about;
            } else {
                let section = reading
                    .book
                    .project
                    .as_ref()
                    .map(|p| p.name.as_str())
                    .unwrap_or_else(|| w.pick("个人", "Personal"));
                paint::open_section(&mut rows, paint::section(section, look));
                if !self.query.is_empty() {
                    rows.push(Row::new(quiet(ctx, format!("/ {}", self.query))));
                }
                for (index, entry) in visible.iter().enumerate() {
                    let mark = if entry.pinned { w.pick("已固定", "Pinned") } else { "" };
                    rows.push(
                        Row::new(Span::styled(entry.title.clone(), normal))
                            .right(Line::from(Span::styled(mark, muted)))
                            .item(index),
                    );
                }
                count = visible.len();
                if let Some(entry) = visible.get(self.list.selected.min(count.saturating_sub(1))) {
                    detail.push(Row::new(Line::from(crate::pages::title(ctx, entry.title.clone()))));
                    if entry.reference.is_some() {
                        detail.extend(text::wrap_plain(&entry.description, muted, room).into_iter().map(Row::new));
                        let state = if self.loading {
                            w.pick("正在读取正文…", "Loading topic…")
                        } else {
                            w.pick("按 r 重新读取", "Press r to reload")
                        };
                        detail.push(Row::new(quiet(ctx, state)));
                    } else {
                        let end = entry.text.floor_char_boundary(2400);
                        detail.extend(text::wrap_plain(&entry.text[..end], normal, room).into_iter().map(Row::new));
                        if end < entry.text.len() || entry.evidence.len() > 2 {
                            detail.insert(
                                1,
                                Row::new(quiet(
                                    ctx,
                                    w.pick("空格键  阅读全文和所有引文", "Space  Full text and all quotes"),
                                )),
                            );
                        }
                    }
                    if let Some(expires) = entry.expires {
                        detail.push(Row::new(quiet(
                            ctx,
                            format!("{} · {}", w.pick("有效至", "Expires"), expires.strftime("%Y-%m-%d")),
                        )));
                    }
                    for proof in entry.evidence.iter().take(2) {
                        detail.push(Row::blank());
                        detail.push(Row::new(quiet(
                            ctx,
                            format!("{} · {}", proof.source(), proof.at.strftime("%Y-%m-%d")),
                        )));
                        detail.extend(text::wrap_plain(&proof.quote, muted, room).into_iter().map(Row::new));
                    }
                } else {
                    rows.push(Row::new(quiet(ctx, w.pick("没有记忆", "No memories"))));
                }
                if sheet_width(area).is_none() && !detail.is_empty() {
                    let under = rows
                        .len()
                        .saturating_sub(count)
                        .saturating_add(self.list.selected.min(count.saturating_sub(1)))
                        + 1;
                    rows.splice(under..under, detail.drain(..));
                }
                rows.push(Row::blank());
                for text in [
                    w.pick("p 切换范围   / 搜索   v 原对话", "p Scope   / Search   v Source"),
                    w.pick(
                        "a 添加   Enter 修订   x 忘记   X 清空   e 导出",
                        "a Add   Enter Edit   x Forget   X Clear   e Export",
                    ),
                ] {
                    rows.extend(crate::text::wrap_plain(text, muted, width_beside(area)).into_iter().map(Row::new));
                }
            }
        } else if self.reading {
            rows.push(Row::new(quiet(ctx, w.lines_reading())));
        }
        if !settings_page && !journal {
            self.list.clamp(count);
        }
        let right = Line::from(Span::styled(format!("{} · {}", self.who.account, self.who.hub), muted));
        let note = if self.busy {
            Some(quiet(ctx, w.pick("正在处理…", "Working…")))
        } else {
            self.said.as_ref().map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) })
        };
        let mut keys = Vec::new();
        if let Some(reading) = first_use {
            let intake = reading.view.intake.as_ref();
            let start = if intake.is_some_and(|i| i.notes > 0) {
                w.pick("迁移到记忆", "Migrate to memory")
            } else {
                w.pick("设置记忆", "Set up memory")
            };
            keys.push(("c", start));
            if intake.is_some_and(|i| i.used_classic) {
                keys.push(("b", w.pick("经典笔记开关", "Toggle classic notes")));
            }
        } else if let Some(reading) = &self.current {
            keys.push(("← →", w.pick("切换页签", "Sections")));
            if journal {
                keys.push(("Enter", w.pick("查看", "Open")));
                keys.push(("[ ]", w.pick("换天", "Day")));
            } else if migration || settings_page {
                let on = reading.view.settings.as_ref().is_some_and(|s| s.on);
                keys.push(("t", if on { w.pick("暂停", "Pause") } else { w.pick("继续", "Resume") }));
                if on {
                    keys.push(("o", w.pick("重试", "Retry")));
                }
            } else {
                if count > 0 {
                    keys.push(("Space", w.pick("全文", "Read")));
                }
                keys.push(("p", w.pick("范围", "Scope")));
                keys.push(("/", w.pick("搜索", "Search")));
            }
            if !journal {
                keys.push(("c", w.pick("设置", "Configure")));
            }
        }
        keys.extend([("r", w.pick("刷新", "Refresh")), ("Esc", w.kit_back())]);
        let sheet =
            Sheet { place: Some(crate::places::Place::Memories), crumbs: self.crumbs.clone(), right, rows, keys, note };
        if first_use.is_some() {
            crate::pages::sheet(ctx, frame, area, &sheet, &mut self.list);
        } else if journal {
            sheet_beside(ctx, frame, area, &sheet, &mut self.journal.list, &detail);
        } else if settings_page {
            sheet_beside(ctx, frame, area, &sheet, &mut self.journal.settings, &detail);
        } else {
            sheet_beside(ctx, frame, area, &sheet, &mut self.list, &detail);
        }
        match &mut self.form {
            Some(Over::Projects(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Sources(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Login(menu)) => menu.draw(ctx, frame, area),
            Some(Over::Form(_, form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Confirm(_, confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
