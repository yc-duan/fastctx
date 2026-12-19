//! Physical categories are disjoint. Individual record sizes exclude the shared databases.
use super::{
    Area, Storage,
    actions::Action,
    entries::{LineItem, days},
};
use crate::{text, words::Words};
use fastctx_types::data::{HostRecord, Space};

pub(super) fn sizes(w: &Words, space: &Space) -> Vec<(&'static str, u64)> {
    let k = &space.kinds;
    let local = space.local.as_ref();
    let files = local.map_or(0, |l| l.originals);
    let library = local.map_or(0, |l| l.library);
    let scratch = local.map_or(0, |l| l.scratch);
    let mut parts = vec![
        (Area::Files.name(w), files),
        (w.pick("资料与历史库", "Data and history"), library),
        (w.pick("对话目录", "Conversation folders"), k.conversations.saturating_sub(files).saturating_sub(library)),
        (w.pick("智能体记录", "Agent records"), k.host_records),
        (Area::Working.name(w), scratch),
        (w.pick("命令输出", "Command output"), k.command_output.saturating_sub(scratch)),
        (w.pick("浏览缓存", "Viewer cache"), k.cache),
        (w.pick("程序", "Software"), k.program),
        (w.pick("其他", "Other"), k.other),
    ];
    parts.retain(|(_, n)| *n != 0);
    parts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    parts
}

impl Storage {
    pub(super) fn disk(&self, w: &Words) -> Vec<LineItem> {
        let Some(space) = &self.content.space else { return Vec::new() };
        let mut result = vec![LineItem::new(
            Action::Viewer,
            w.pick("清理浏览缓存", "Clear viewer cache"),
            text::size(space.kinds.cache),
            w.pick(
                "本机暂存的内容及预览，再次打开时可能需要联网。",
                "Cached content and previews. Viewing again may require a connection.",
            ),
        )];
        if space.output_days > 0 && space.output_retention.as_deref() != Some("unlimited") {
            result.push(LineItem::new(
                Action::Period(false),
                w.pick("完整命令输出", "Full command output"),
                days(w, space.output_days),
                w.pick("从智能体收到命令结果开始计算。", "Time starts when the agent receives the command result."),
            ));
        }
        if let Some(local) = &space.local {
            result.push(LineItem::new(
                Action::Go(Area::Working),
                Area::Working.name(w),
                text::size(local.scratch),
                w.pick("按对话或任务查看，勾选后清理。", "Review and select local working folders."),
            ));
            if let Some(n) = local.guest_days {
                result.push(LineItem::new(
                    Action::Period(true),
                    w.pick("跨机任务临时文件", "Remote working files"),
                    days(w, n),
                    w.pick(
                        "任务不再活动后，临时文件在这台电脑上保留的期限。",
                        "How long this computer keeps files after a remote task becomes inactive.",
                    ),
                ));
            }
        }
        for (i, c) in space.conversations.iter().enumerate() {
            let name = c.title.as_deref().filter(|n| !n.is_empty()).unwrap_or(&c.name);
            let host = match &c.parts.host {
                HostRecord::Missing { bytes: 0 } => w.pick("未找到", "Not found").into(),
                r => text::size(r.bytes()),
            };
            let mut item =
                LineItem::new(Action::Item(i), name, text::size(c.bytes), format!("{}  {}", c.agent, c.name))
                    .extra(format!("{}  {host}", w.pick("智能体记录", "Agent records")))
                    .extra(format!("{}  {}", w.pick("对话目录", "Conversation folder"), text::size(c.parts.records)))
                    .extra(format!(
                        "{}  {}",
                        w.pick("输出和临时文件", "Output and working files"),
                        text::size(c.parts.command_output)
                    ));
            if let Some(held) = &c.held {
                item = item.extra(held)
            }
            result.push(item)
        }
        result
    }

    pub(super) fn working(&self, w: &Words) -> Vec<LineItem> {
        let Some(local) = self.content.space.as_ref().and_then(|s| s.local.as_ref()) else { return vec![] };
        local
            .rooms
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let kind = if r.busy {
                    w.pick("使用中", "In use")
                } else if r.guest {
                    w.pick("跨机任务", "Remote task")
                } else {
                    w.pick("本机对话", "Local conversation")
                };
                LineItem::new(Action::Item(i), &r.title, text::size(r.bytes), kind).extra(&r.key.room)
            })
            .collect()
    }
}
