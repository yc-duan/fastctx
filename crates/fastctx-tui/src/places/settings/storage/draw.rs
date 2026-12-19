//! Keep the filtered list and its selected detail in the terminal's shared reading column.

use super::{Action, Area, Storage, disk};
use crate::{
    app::Ctx,
    design::Role,
    kit::bar::bar,
    pages::{self, Sheet, quiet, wrong},
    paint::{self, Row},
    text,
};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
};

impl Storage {
    pub(super) fn render(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let w = &ctx.words;
        let look = &ctx.look;
        let width = pages::width_beside(area);
        let room = pages::sheet_width(area);
        let mut rows = self.narrow.rows(ctx);
        if self.area == Area::Disk
            && !self.narrow.is_on()
            && let Some(space) = &self.content.space
        {
            let bytes = space.root_bytes.saturating_add(space.kinds.host_records);
            let total = format!("{}  {}", w.pick("本机占用", "Used here"), text::size(bytes));
            rows.push(Row::new(pages::title(ctx, total)));
            let parts = disk::sizes(w, space);
            let max = parts.iter().map(|(s, _)| text::width(s)).max().unwrap_or(1);
            let cells = width.saturating_sub(max + 13).clamp(4, 28);
            for (name, n) in parts {
                let mut line = vec![Span::styled(
                    format!("{}{}", name, " ".repeat(max + 2 - text::width(name))),
                    look.text(Role::Text),
                )];
                line.extend(bar(ctx, n as f64 / bytes.max(1) as f64, cells));
                line.push(Span::styled(format!("  {}", text::size(n)), look.text(Role::Muted)));
                rows.push(Row::new(Line::from(line)));
            }
            if let Some(unread) = &space.unread {
                rows.push(Row::new(quiet(ctx, format!("{}  {}", w.pick("未计入", "Not counted"), unread.entries))));
            }
            if let Some(local) = &space.local {
                for issue in &local.issues {
                    rows.push(Row::new(quiet(ctx, issue)))
                }
                if let Some(free) = local.available {
                    rows.push(Row::new(quiet(
                        ctx,
                        format!("{}  {}", w.pick("磁盘可用", "Free on disk"), text::size(free)),
                    )));
                }
            }
            rows.push(Row::blank());
        }
        let entries = self.entries(ctx);
        self.list.clamp(entries.len());
        let mut beside = Vec::new();
        let mut records = false;
        for (i, entry) in entries.iter().enumerate() {
            let mut prefix = "";
            if let Action::Item(at) = entry.action {
                if !records && self.area == Area::Disk {
                    paint::open_section(&mut rows, paint::section(w.pick("对话占用明细", "Conversation sizes"), look));
                }
                records = true;
                if !self.marked.is_empty() {
                    prefix = if self.marked.contains(&at) { "• " } else { "◦ " };
                }
            }
            let tail = text::fit(&entry.tail, width / 2);
            let left = width.saturating_sub(text::width(&tail) + text::width(prefix) + 2);
            let label =
                if self.area == Area::Files { text::fit_tail(&entry.name, left) } else { text::fit(&entry.name, left) };
            let line = Line::from(vec![
                Span::styled(prefix, look.text(Role::Accent)),
                Span::styled(label, look.text(Role::Text)),
            ]);
            rows.push(Row::new(line).right(Line::from(Span::styled(tail, look.text(Role::Muted)))).item(i));
            if self.list.selected == i {
                let count = room.unwrap_or(width).saturating_sub(2).max(1);
                for (j, s) in std::iter::once(&entry.name).chain(&entry.detail).enumerate() {
                    let style = look.text(if j == 0 { Role::Accent } else { Role::Text });
                    let lines = text::wrap_plain(s, style, count);
                    if room.is_some() {
                        beside.extend(lines.into_iter().map(Row::new));
                        beside.push(Row::blank());
                    } else if j > 0 {
                        for line in text::wrap_plain(s, look.text(Role::Muted), count).into_iter().take(3) {
                            rows.push(Row::new(line));
                        }
                        if j >= 3 {
                            break;
                        }
                    }
                }
            }
        }
        if self.reading {
            rows.push(Row::new(quiet(ctx, w.lines_reading())))
        } else if entries.is_empty() {
            rows.push(Row::new(quiet(ctx, w.pick("没有匹配的内容", "No matches"))))
        }
        let mut keys = vec![("Enter", w.key_open()), ("/", w.key_narrow())];
        if records {
            keys.push(("Space", w.key_tick()));
            keys.push(("a", w.pick("全选", "All")));
        }
        keys.push(("r", w.pick("刷新", "Refresh")));
        keys.push(("Esc", w.kit_back()));
        let note = if self.saving {
            Some(quiet(ctx, w.pick("正在处理…", "Working…")))
        } else {
            self.notice.as_ref().map(|(s, bad)| if *bad { wrong(ctx, s) } else { quiet(ctx, s) })
        };
        let context = if !self.marked.is_empty() {
            format!("{} {}", w.pick("已选", "Selected"), self.marked.len())
        } else if let Some(ac) = &self.account {
            format!("{} · {}", ac.account, ac.hub)
        } else {
            String::new()
        };
        let right = Line::from(Span::styled(context, look.text(Role::Muted)));
        let sheet = Sheet { place: None, crumbs: self.crumbs(ctx), right, rows, keys, note };
        pages::sheet_beside(ctx, frame, area, &sheet, &mut self.list, &beside);
        self.narrow.caret(ctx, frame, area);
    }
}
