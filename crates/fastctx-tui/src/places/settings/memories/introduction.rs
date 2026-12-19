//! Show the account's current choice and the effect of starting memory
//! before any model is selected. The archive is available after migration.

use super::{Memories, Overview};
use crate::{
    app::Ctx,
    design::Role,
    paint::{self, Row},
    text,
};
use ratatui::layout::Rect;

impl Memories {
    pub(super) fn introduction(&self, ctx: &Ctx, area: Rect, view: &Overview) -> Vec<Row> {
        let w = &ctx.words;
        let width = paint::frame(area).body.width as usize;
        let mut rows = Vec::new();
        let paragraph = |rows: &mut Vec<Row>, message: &str, ink| {
            rows.extend(text::wrap_plain(message, ctx.look.text(ink), width).into_iter().map(Row::new));
        };
        let classic = view.intake.as_ref().filter(|i| i.used_classic);
        if let Some(intake) = classic {
            let state = if self.classic(ctx) { w.kit_on() } else { w.kit_off() };
            paint::open_section(&mut rows, paint::section(w.pick("当前", "Now"), &ctx.look));
            let line = w.pick("经典笔记", "Classic notes");
            paragraph(&mut rows, &format!("{line} · {state}"), Role::Text);
            if intake.notes > 0 {
                let counts = format!(
                    "{} {} · {} {} · {} {}",
                    intake.notes,
                    w.pick("篇笔记", "notes"),
                    intake.projects,
                    w.pick("个项目", "projects"),
                    intake.plans,
                    w.pick("份计划", "plans")
                );
                paragraph(&mut rows, &counts, Role::Muted);
            }
        }
        let migrating = classic.is_some_and(|c| c.notes > 0);
        let heading = if migrating { w.pick("迁移", "Migrate") } else { w.pick("记忆", "Memory") };
        paint::open_section(&mut rows, paint::section(heading, &ctx.look));
        let text = if migrating {
            w.pick(
                "Codex 会先整理已有笔记和计划，完成后再整理新对话。可以暂停，原件仍可导出。",
                "Codex processes existing notes and plans before new chats. You can pause and export the originals.",
            )
        } else {
            w.pick(
                "让 Codex 整理对话和计划。智能体可按需查阅个人及项目记忆，你可以核对出处、修订或删除。",
                "Codex organizes chats and plans. Your agents can look up personal and project memories. You can check sources, edit or delete any topic.",
            )
        };
        paragraph(&mut rows, text, Role::Text);
        rows.push(Row::blank());
        paragraph(
            &mut rows,
            w.pick(
                "选择自有电脑上已开启工作台的 Codex 登录。整理会使用该登录的额度。",
                "Choose a Codex workbench login on your own computer. This uses its allowance.",
            ),
            Role::Muted,
        );
        if classic.is_some() {
            rows.push(Row::blank());
            let warning = if migrating {
                w.pick("开始迁移后无法切回经典笔记。", "Starting migration permanently replaces classic notes.")
            } else {
                w.pick("开启记忆后无法切回经典笔记。", "Enabling memory permanently replaces classic notes.")
            };
            paragraph(&mut rows, warning, Role::Text);
        }
        rows
    }
}
