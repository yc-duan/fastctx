//! The terminal edits the same wall-clock schedule as the GUI.
use super::{Ctx, Form, Overview};
use crate::{kit::fields::Field, pages, paint::Row};
use fastctx_types::memories::dream::{Calendar, End, Schedule};

fn time(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}
pub(super) fn fields(ctx: &Ctx, schedule: Option<&Schedule>) -> Vec<Field> {
    let w = &ctx.words;
    let c = schedule.map(|s| &s.calendar);
    let local = jiff::tz::TimeZone::system();
    vec![
        Field::text("days", w.pick("间隔天数", "Every (days)"), &c.map_or(7, |c| c.every_days).to_string()).needed(),
        Field::text("time", w.pick("执行时间", "Time"), &time(c.map_or(180, |c| c.minute))).needed(),
        Field::text(
            "zone",
            w.pick("时区", "Time zone"),
            c.map(|c| c.zone.as_str()).or_else(|| local.iana_name()).unwrap_or("UTC"),
        )
        .needed(),
    ]
}
pub(super) fn calendar(ctx: &Ctx, form: &mut Form) -> Option<Calendar> {
    let Some(days) = form.text("days").parse::<u16>().ok().filter(|n| *n > 0) else {
        form.wrong("days", ctx.words.pick("填写正整数", "Enter a positive number"));
        return None;
    };
    let Some(minute) = form.text("time").split_once(':').and_then(|(h, m)| {
        let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
        if h < 24 && m < 60 { Some(h * 60 + m) } else { None }
    }) else {
        form.wrong("time", "00:00 – 23:59");
        return None;
    };
    let calendar = Calendar { every_days: days, minute, zone: form.text("zone") };
    if calendar.first(jiff::Timestamp::now()).is_err() {
        form.wrong("zone", ctx.words.pick("请选择有效时区", "Choose a time zone"));
        return None;
    }
    Some(calendar)
}
pub(super) fn rows(ctx: &Ctx, view: &Overview, width: usize) -> Vec<Row> {
    let w = &ctx.words;
    let mut lines = vec![
        "Dream".to_string(),
        w.pick(
            "空闲时整理全部记忆档案。整理期间新消息会等待。",
            "Consolidate all archives while idle. New messages wait for completion.",
        )
        .into(),
    ];
    if let Some(dream) = &view.dream {
        if let Some(s) = &dream.schedule {
            let status = if !s.on {
                w.kit_off()
            } else if s.active.is_some() {
                w.pick("正在整理", "Working")
            } else if s.due(jiff::Timestamp::now()) {
                w.pick("等待空闲", "Waiting for idle agents")
            } else {
                w.kit_on()
            };
            lines.push(format!(
                "{}    {}   {}   {}",
                status,
                s.calendar.every_days,
                w.pick("天", "days"),
                time(s.calendar.minute)
            ));
            lines.push(s.calendar.zone.clone());
            lines.push(format!(
                "{}    {}    {}",
                s.runner.host.label(),
                crate::places::task_login::source(w, &s.runner),
                s.runner.model.as_deref().unwrap_or(w.pick("自动", "Auto"))
            ));
            lines.push(crate::places::task_login::hint(w, &s.runner));
            if s.on {
                lines.push(format!("{}    {}", w.pick("下次", "Next"), s.next));
            }
            if let Some(last) = &s.last {
                let state = match last.end {
                    End::Completed => w.pick("完成", "Completed"),
                    End::Interrupted => w.pick("中断", "Interrupted"),
                    End::Cancelled => w.pick("取消", "Cancelled"),
                    End::Failed => w.pick("失败", "Failed"),
                };
                lines.push(format!(
                    "{}   {}   {} {}   {} {}",
                    state,
                    last.at,
                    w.pick("修订", "Revised"),
                    last.revised,
                    w.pick("移除", "Removed"),
                    last.removed
                ));
            }
        } else {
            lines.push(w.pick("按 c 选择登录和执行时间", "Press c to select a login and time").into());
        }
    } else {
        lines.push(w.pick("请更新中枢", "Update the hub").into());
    }
    let mut rows = vec![Row::new(pages::title(ctx, lines.remove(0)))];
    for line in lines {
        rows.extend(
            crate::text::wrap_plain(&line, ctx.look.text(crate::design::Role::Text), width).into_iter().map(Row::new),
        );
    }
    rows
}
