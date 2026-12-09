//! The words of a conversation's page that the first pages did not need.

use crate::words::{Lang, Words};

impl Words {
    pub fn key_unfold_tool(&self) -> &'static str {
        self.pick("展开", "unfold")
    }

    pub fn key_fold_tool(&self) -> &'static str {
        self.pick("收起", "fold")
    }

    /// From one turn to the next, and back.
    pub fn key_turns(&self) -> &'static str {
        self.pick("上一轮 下一轮", "turn before, turn after")
    }

    pub fn key_read_back(&self) -> &'static str {
        self.pick("读记录", "read back")
    }

    pub fn key_more(&self) -> &'static str {
        self.pick("更多", "more")
    }

    pub fn key_menu(&self) -> &'static str {
        self.pick("菜单", "menu")
    }

    pub fn talk_rename(&self) -> &'static str {
        self.pick("重命名", "Rename")
    }

    pub fn talk_name(&self) -> &'static str {
        self.pick("名字", "Name")
    }

    pub fn talk_renamed(&self) -> &'static str {
        self.pick("已重命名", "Renamed")
    }

    pub fn talk_view_said(&self) -> &'static str {
        self.pick("只看对话", "Show only what was said")
    }

    pub fn talk_view_steps(&self) -> &'static str {
        self.pick("显示每一步", "Show every step")
    }

    pub fn talk_move(&self) -> &'static str {
        self.pick("移入项目", "Move to project")
    }

    pub fn talk_no_project(&self) -> &'static str {
        self.pick("不属于项目", "No project")
    }

    pub fn talk_moved(&self, project: Option<&str>) -> String {
        match (self.lang, project) {
            (Lang::Zh, Some(project)) => format!("已移入 {project}"),
            (Lang::Zh, None) => "已移出项目".to_string(),
            (Lang::En, Some(project)) => format!("Moved to {project}"),
            (Lang::En, None) => "Taken out of its project".to_string(),
        }
    }

    pub fn talk_archive(&self) -> &'static str {
        self.pick("归档", "Archive")
    }

    pub fn talk_archive_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("归档「{name}」？"),
            Lang::En => format!("Archive “{name}”?"),
        }
    }

    pub fn talk_archive_working(&self) -> &'static str {
        self.pick(
            "对话正在运行，将先停止。归档后可以恢复。",
            "It is working, and will be stopped first. An archived conversation can be restored.",
        )
    }

    pub fn talk_archived(&self) -> &'static str {
        self.pick("已归档", "Archived")
    }

    /// Said where words would be typed to an archived conversation.
    pub fn talk_archived_note(&self) -> &'static str {
        self.pick("已归档，恢复后才能继续对话", "Archived: restore it to go on talking")
    }

    pub fn talk_restore(&self) -> &'static str {
        self.pick("恢复", "Restore")
    }

    pub fn talk_restored(&self) -> &'static str {
        self.pick("已恢复", "Restored")
    }

    pub fn talk_delete(&self) -> &'static str {
        self.pick("删除", "Delete")
    }

    pub fn talk_delete_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("删除「{name}」？"),
            Lang::En => format!("Delete “{name}”?"),
        }
    }

    /// What deleting takes with it: `agent` is its host, `colleagues` how
    /// many colleagues it asked.
    pub fn talk_delete_what(&self, agent: &str, colleagues: usize) -> String {
        let record = match (self.lang, agent) {
            (Lang::Zh, "codex") => "Codex 的线程记录",
            (Lang::Zh, "claude") => "Claude Code 的会话记录",
            (Lang::Zh, _) => "智能体自己的记录",
            (Lang::En, "codex") => "Codex's thread",
            (Lang::En, "claude") => "Claude Code's session",
            (Lang::En, _) => "the agent's own record",
        };
        match self.lang {
            Lang::Zh => {
                let asked = if colleagues > 0 {
                    format!("、它派出的 {colleagues} 段同事会话")
                } else {
                    String::new()
                };
                format!(
                    "将从所有机器与设备中删除，无法恢复：对话与附件、各台机器上的命令与输出、{record}、各设备上的副本{asked}。"
                )
            }
            Lang::En => {
                let asked = match colleagues {
                    0 => String::new(),
                    1 => ", the conversation of the colleague it asked".to_string(),
                    count => format!(", the conversations of the {count} colleagues it asked"),
                };
                format!(
                    "It goes from every machine and device, for good: its messages and attachments, its commands and their output on every machine, {record}, the copies on devices{asked}."
                )
            }
        }
    }

    pub fn talk_delete_working(&self) -> &'static str {
        self.pick("对话正在运行，将先停止。", "It is working, and will be stopped first.")
    }

    pub fn talk_deleted(&self) -> &'static str {
        self.pick("对话已删除", "This conversation was deleted")
    }

    pub fn talk_delete_queued(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{machine} 离线，恢复连接后删除"),
            Lang::En => format!("{machine} is offline; it is deleted there when it is back"),
        }
    }

    pub fn talk_export(&self) -> &'static str {
        self.pick("导出为 Markdown", "Export as Markdown")
    }

    pub fn talk_export_to(&self) -> &'static str {
        self.pick("文件", "File")
    }

    pub fn talk_export_go(&self) -> &'static str {
        self.pick("导出", "export")
    }

    pub fn talk_export_what(&self) -> &'static str {
        self.pick(
            "写在运行本界面的这台电脑上。包含每句话、每段回答与计划；工具一步一行，不含思考与工具输出。",
            "Written on the computer this interface runs on: every message, answer and plan; a line for each tool, without thinking or tool output.",
        )
    }

    pub fn talk_exporting(&self) -> &'static str {
        self.pick("正在导出…", "Exporting…")
    }

    pub fn talk_exported(&self, path: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已导出到 {path}"),
            Lang::En => format!("Exported to {path}"),
        }
    }

    pub fn talk_export_exists(&self) -> &'static str {
        self.pick("这个位置已有文件，请换一个名字", "A file is there already: give another name")
    }

    pub fn talk_copy_markdown(&self) -> &'static str {
        self.pick("复制为 Markdown", "Copy as Markdown")
    }

    pub fn talk_copy_id(&self) -> &'static str {
        self.pick("复制对话编号", "Copy its id")
    }

    pub fn talk_open_own(&self, agent: &str) -> String {
        match self.lang {
            Lang::Zh => format!("在 {agent} 中打开"),
            Lang::En => format!("Open in {agent}"),
        }
    }

    pub fn talk_idle(&self) -> &'static str {
        self.pick("闲置自动压缩", "Compact when idle")
    }

    pub fn talk_idle_follow(&self) -> &'static str {
        self.pick("跟随智能体设置", "As the agent's setting")
    }

    pub fn talk_idle_custom(&self) -> &'static str {
        self.pick("自定义", "Custom")
    }

    pub fn talk_idle_what(&self) -> &'static str {
        self.pick(
            "只对这段对话生效；没单独设的项跟随智能体设置。",
            "For this conversation alone; what is not set here follows the agent's setting.",
        )
    }

    pub fn talk_idle_after(&self) -> &'static str {
        self.pick("闲置多少分钟后", "Minutes idle")
    }

    pub fn talk_idle_min(&self) -> &'static str {
        self.pick("上下文至少多少 token", "Least context, in tokens")
    }

    pub fn talk_idle_range(&self, least: u64, most: u64) -> String {
        match self.lang {
            Lang::Zh => format!("填 {least} 到 {most} 之间的数，留空则跟随"),
            Lang::En => format!("A number from {least} to {most}, or empty to follow"),
        }
    }

    pub fn talk_idle_not_within(&self) -> &'static str {
        self.pick("这一栏填的不是范围内的数", "This is not a number within its range")
    }

    pub fn talk_saved(&self) -> &'static str {
        self.pick("已保存", "Saved")
    }

    /// Something asked of the conversation was not done, and why.
    pub fn talk_not_done(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("未能完成：{why}"),
            Lang::En => format!("Not done: {why}"),
        }
    }
}
