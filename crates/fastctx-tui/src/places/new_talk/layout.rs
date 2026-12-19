//! The opening sheet keeps the first message in view while the user
//! changes logins, scope, model or attachments.
use super::{NewTalkPage, Setting, picker};
use crate::{
    app::Ctx,
    design::Role,
    pages,
    paint::{self, Row},
    text,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
};

impl NewTalkPage {
    pub(super) fn setup_sheet(&self, ctx: &Ctx, buffer: &mut Buffer, area: Rect, bottom: u16) {
        let (parts, side) = paint::frame_beside(area);
        let body = Rect { height: bottom.saturating_sub(parts.body.y), ..parts.body };
        if body.height == 0 {
            return;
        }
        let look = &ctx.look;
        let words = &ctx.words;
        let fields = self.settings(ctx);
        let at = self.at.map(|i| i.min(fields.len() - 1));
        let choice = at.map_or(Setting::Agent, |i| fields[i]);
        let label = fields.iter().map(|&field| text::width(self.label(ctx, field))).max().unwrap_or(0) + 3;
        let mut entries = Vec::new();
        let spaced = body.height as usize >= fields.len() + 5;
        let headings = spaced && parts.margin.is_some();
        let mut top = 0;
        for (idx, &field) in fields.iter().enumerate() {
            let section = match field {
                Setting::Agent => Some(words.pick("登录", "Login")),
                Setting::Project => Some(words.pick("范围", "Scope")),
                Setting::Model => Some(words.pick("推理", "Model")),
                Setting::Files => Some(words.pick("材料", "Files")),
                _ => None,
            };
            if spaced && idx > 0 && section.is_some() {
                entries.push(Row::blank());
            }
            let (value, about) = self.value(ctx, field);
            let title = self.label(ctx, field);
            let ink = if at == Some(idx) { Role::Text } else { Role::Muted };
            let value_ink = if matches!(field, Setting::Agent | Setting::Model) { Role::Link } else { Role::Text };
            let label_ink = look.text(ink);
            let line = Line::from(vec![
                Span::styled(format!("{title}{}", " ".repeat(label - text::width(title))), label_ink),
                Span::styled(value, look.text(value_ink)),
            ]);
            if at == Some(idx) {
                top = entries.len().saturating_sub((body.height as usize) / 2);
            }
            let mut row = Row::new(line).item(idx);
            if headings {
                row.head = section.map(|s| {
                    Line::from(Span::styled(text::spread(s, 8), look.text(Role::Accent).add_modifier(Modifier::BOLD)))
                });
            }
            if field != Setting::Agent && !about.is_empty() {
                row.right = Line::from(Span::styled(about.clone(), look.text(Role::Faint)));
            } else if at == Some(idx) {
                row.right = Line::from(Span::styled("›", look.cursor(Role::Text)));
            }
            entries.push(row);
            if field == Setting::Agent && side.is_none() && !about.is_empty() && body.height as usize > fields.len() {
                let lead = if label + 12 < body.width as usize { label } else { 0 };
                entries.push(
                    Row::new(Span::styled(format!("{}{about}", " ".repeat(lead)), look.text(Role::Faint))).item(idx),
                );
            }
        }
        let top = top.min(entries.len().saturating_sub(body.height as usize));
        paint::rows(buffer, body, &entries, top, at, look);
        if let Some(margin) = parts.margin {
            paint::heads(buffer, Rect { height: body.height, ..margin }, &entries, top, look);
        }
        let Some(side) = side.filter(|_| body.height >= 5) else { return };
        let side = Rect { height: body.height, ..side };
        let inside = Rect::new(side.x + 3, side.y + 1, side.width.saturating_sub(6), side.height.saturating_sub(2));
        let mut rows = self.preview(ctx, choice, inside.width as usize, inside.height as usize);
        if rows.is_empty() {
            return;
        }
        if rows.len() > inside.height as usize {
            let left = rows.len() + 1 - inside.height as usize;
            rows.truncate(inside.height.saturating_sub(1) as usize);
            rows.push(Row::new(pages::quiet(ctx, format!("…  +{left}"))));
        }
        let side = Rect { height: side.height.min(rows.len() as u16 + 2), ..side };
        paint::fill(buffer, side, look.on(Role::Text, Role::Sheet));
        paint::rows(buffer, inside, &rows, 0, None, look);
        paint::reground(buffer, side, look, Role::Sheet);
        paint::lift_rules(buffer, side, look);
    }

    fn preview(&self, ctx: &Ctx, field: Setting, width: usize, height: usize) -> Vec<Row> {
        let mut rows = vec![Row::new(pages::title(ctx, self.label(ctx, field))), Row::blank()];
        let line = |value: String| Row::new(Span::styled(value, ctx.look.text(Role::Text)));
        match field {
            Setting::Files => {
                rows.extend(self.files.iter().take(height).map(|p| line(p.display().to_string())));
                rows.extend(self.stored.iter().take(height).map(|x| line(x.name().into())));
            }
            Setting::Places => {
                for machine in self.focus.machines.iter().take(height) {
                    rows.push(Row::new(pages::title(ctx, machine.machine.to_string())));
                    rows.extend(machine.folders.iter().take(height).map(|p| line(format!("  {p}"))));
                    if rows.len() >= height {
                        break;
                    }
                }
            }
            Setting::Project => {
                if let Some(project) = ctx
                    .world
                    .as_ref()
                    .and_then(|world| world.towns.iter().find(|t| Some(&t.town) == self.town.as_ref()))
                {
                    rows[0] = Row::new(pages::title(ctx, project.record.name.clone()));
                    rows.extend(project.record.machines.iter().take(height).map(|m| line(m.to_string())));
                }
            }
            Setting::Privacy => {
                rows.push(line(ctx.words.pick("本次对话不交给记忆智能体。", "Exclude this chat from memory.").into()));
                rows.push(line(ctx.words.pick("仍可查阅已有记忆。", "Existing memories stay available.").into()));
            }
            Setting::Mcp => {
                for server in &self.servers {
                    let state = if self.mcp_off.contains(&server.name) { "◦" } else { "•" };
                    rows.push(line(format!("{state}  {}", server.name)));
                }
            }
            _ => {
                return self.login.as_ref().map_or_else(Vec::new, |login| picker::details(ctx, login, width));
            }
        }
        if rows.len() == 2 {
            rows.push(Row::new(pages::quiet(ctx, self.value(ctx, field).0)));
        }
        rows
    }
}
