//! The words of a conversation's page that the first pages did not need.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn key_unfold_tool(&self) -> &'static str {
        self.pick("展开", "unfold")
    }

    pub(crate) fn key_fold_tool(&self) -> &'static str {
        self.pick("收起", "fold")
    }

    /// From one turn to the next, and back.
    pub(crate) fn key_turns(&self) -> &'static str {
        self.pick("上一轮 下一轮", "turn before, turn after")
    }

    pub(crate) fn key_read_back(&self) -> &'static str {
        self.pick("读记录", "read back")
    }

    /// Over the notes a conversation wrote of its own, under its project's.
    pub(crate) fn talk_notes_own(&self) -> &'static str {
        self.pick("这段对话自己的", "This conversation's own")
    }

    pub(crate) fn key_more(&self) -> &'static str {
        self.pick("更多", "more")
    }

    pub(crate) fn key_commands(&self) -> &'static str {
        self.pick("命令", "commands")
    }

    pub(crate) fn key_menu(&self) -> &'static str {
        self.pick("菜单", "menu")
    }

    pub(crate) fn talk_rename(&self) -> &'static str {
        self.pick("重命名", "Rename")
    }

    pub(crate) fn talk_name(&self) -> &'static str {
        self.pick("名字", "Name")
    }

    pub(crate) fn talk_renamed(&self) -> &'static str {
        self.pick("已重命名", "Renamed")
    }

    pub(crate) fn talk_view_said(&self) -> &'static str {
        self.pick("只看对话", "Show only what was said")
    }

    pub(crate) fn talk_view_steps(&self) -> &'static str {
        self.pick("显示每一步", "Show every step")
    }

    pub(crate) fn talk_move(&self) -> &'static str {
        self.pick("移入项目", "Move to project")
    }

    pub(crate) fn talk_no_project(&self) -> &'static str {
        self.pick("不属于项目", "No project")
    }

    pub(crate) fn talk_moved(&self, project: Option<&str>) -> String {
        match (self.lang, project) {
            (Lang::Zh, Some(project)) => format!("已移入 {project}"),
            (Lang::Zh, None) => "已移出项目".to_string(),
            (Lang::En, Some(project)) => format!("Moved to {project}"),
            (Lang::En, None) => "Taken out of its project".to_string(),
        }
    }

    pub(crate) fn talk_archive(&self) -> &'static str {
        self.pick("归档", "Archive")
    }

    pub(crate) fn talk_archive_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("归档「{name}」？"),
            Lang::En => format!("Archive “{name}”?"),
        }
    }

    pub(crate) fn talk_archive_working(&self) -> &'static str {
        self.pick(
            "对话正在运行，将先停止。归档后可以恢复。",
            "It is working, and will be stopped first. An archived conversation can be restored.",
        )
    }

    pub(crate) fn talk_archived(&self) -> &'static str {
        self.pick("已归档", "Archived")
    }

    /// Said where words would be typed to an archived conversation.
    pub(crate) fn talk_archived_note(&self) -> &'static str {
        self.pick("已归档，恢复后才能继续对话", "Archived: restore it to go on talking")
    }

    pub(crate) fn talk_restore(&self) -> &'static str {
        self.pick("恢复", "Restore")
    }

    pub(crate) fn talk_restored(&self) -> &'static str {
        self.pick("已恢复", "Restored")
    }

    pub(crate) fn talk_delete(&self) -> &'static str {
        self.pick("删除", "Delete")
    }

    pub(crate) fn talk_delete_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("删除「{name}」？"),
            Lang::En => format!("Delete “{name}”?"),
        }
    }

    /// What deleting takes with it: `agent` is its host, `colleagues` how
    /// many colleagues it asked.
    pub(crate) fn talk_delete_what(&self, agent: &str, colleagues: usize) -> String {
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

    pub(crate) fn talk_delete_working(&self) -> &'static str {
        self.pick("对话正在运行，将先停止。", "It is working, and will be stopped first.")
    }

    pub(crate) fn talk_deleted(&self) -> &'static str {
        self.pick("对话已删除", "This conversation was deleted")
    }

    pub(crate) fn talk_delete_queued(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{machine} 离线，恢复连接后删除"),
            Lang::En => format!("{machine} is offline; it is deleted there when it is back"),
        }
    }

    pub(crate) fn talk_export(&self) -> &'static str {
        self.pick("导出为 Markdown", "Export as Markdown")
    }

    pub(crate) fn talk_export_to(&self) -> &'static str {
        self.pick("文件", "File")
    }

    pub(crate) fn talk_export_go(&self) -> &'static str {
        self.pick("导出", "export")
    }

    pub(crate) fn talk_export_what(&self) -> &'static str {
        self.pick(
            "写在运行本界面的这台电脑上。包含每句话、每段回答与计划；工具一步一行，不含思考与工具输出。",
            "Written on the computer this interface runs on: every message, answer and plan; a line for each tool, without thinking or tool output.",
        )
    }

    pub(crate) fn talk_exporting(&self) -> &'static str {
        self.pick("正在导出…", "Exporting…")
    }

    pub(crate) fn talk_exported(&self, path: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已导出到 {path}"),
            Lang::En => format!("Exported to {path}"),
        }
    }

    pub(crate) fn talk_export_exists(&self) -> &'static str {
        self.pick("这个位置已有文件，请换一个名字", "A file is there already: give another name")
    }

    pub(crate) fn talk_copy_markdown(&self) -> &'static str {
        self.pick("复制为 Markdown", "Copy as Markdown")
    }

    pub(crate) fn talk_copy_id(&self) -> &'static str {
        self.pick("复制对话编号", "Copy its id")
    }

    pub(crate) fn talk_open_own(&self, agent: &str) -> String {
        match self.lang {
            Lang::Zh => format!("在 {agent} 中打开"),
            Lang::En => format!("Open in {agent}"),
        }
    }

    pub(crate) fn talk_idle(&self) -> &'static str {
        self.pick("闲置自动压缩", "Compact when idle")
    }

    pub(crate) fn talk_idle_follow(&self) -> &'static str {
        self.pick("跟随智能体设置", "As the agent's setting")
    }

    pub(crate) fn talk_idle_custom(&self) -> &'static str {
        self.pick("自定义", "Custom")
    }

    pub(crate) fn talk_idle_what(&self) -> &'static str {
        self.pick(
            "只对这段对话生效；没单独设的项跟随智能体设置。",
            "For this conversation alone; what is not set here follows the agent's setting.",
        )
    }

    pub(crate) fn talk_idle_after(&self) -> &'static str {
        self.pick("闲置多少分钟后", "Minutes idle")
    }

    pub(crate) fn talk_idle_min(&self) -> &'static str {
        self.pick("上下文至少多少 token", "Least context, in tokens")
    }

    pub(crate) fn talk_idle_range(&self, least: u64, most: u64) -> String {
        match self.lang {
            Lang::Zh => format!("填 {least} 到 {most} 之间的数，留空则跟随"),
            Lang::En => format!("A number from {least} to {most}, or empty to follow"),
        }
    }

    pub(crate) fn talk_idle_not_within(&self) -> &'static str {
        self.pick("这一栏填的不是范围内的数", "This is not a number within its range")
    }

    pub(crate) fn talk_saved(&self) -> &'static str {
        self.pick("已保存", "Saved")
    }

    /// Something asked of the conversation was not done, and why.
    pub(crate) fn stop_unconfirmed(&self) -> &'static str {
        self.pick("尚未确认本轮是否已停止", "No confirmation that this turn stopped")
    }

    pub(crate) fn talk_not_done(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("未能完成：{why}"),
            Lang::En => format!("Not done: {why}"),
        }
    }

    /// A command while it is being done.
    pub(crate) fn command_running(&self, name: &str) -> String {
        let known = match (self.lang, name) {
            (Lang::Zh, "compact") => "正在压缩…",
            (Lang::Zh, "review") => "正在审查…",
            (Lang::Zh, "fork") => "正在分叉…",
            (Lang::Zh, "rewind") => "正在回退…",
            (Lang::Zh, "rename") => "正在改名…",
            (Lang::Zh, "model") => "正在换模型…",
            (Lang::Zh, "goal") => "正在设目标…",
            (Lang::En, "compact") => "Compacting…",
            (Lang::En, "review") => "Reviewing…",
            (Lang::En, "fork") => "Forking…",
            (Lang::En, "rewind") => "Rewinding…",
            (Lang::En, "rename") => "Renaming…",
            (Lang::En, "model") => "Changing model…",
            (Lang::En, "goal") => "Setting the goal…",
            (Lang::Zh, _) => return format!("正在运行 /{name}…"),
            (Lang::En, _) => return format!("Running /{name}…"),
        };
        known.to_string()
    }

    pub(crate) fn command_failed(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("/{name} 未成功"),
            Lang::En => format!("/{name} did not go through"),
        }
    }

    pub(crate) fn command_unsure(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("/{name} 结果未知"),
            Lang::En => format!("Not sure whether /{name} went through"),
        }
    }

    pub(crate) fn command_ran(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("/{name} 已执行"),
            Lang::En => format!("/{name} ran"),
        }
    }

    pub(crate) fn command_rewound(&self, files: bool) -> &'static str {
        if files {
            self.pick("已回退到本轮之前", "Back to before this turn")
        } else {
            self.pick("已回退到本轮之前，改动的文件未还原", "Back to before this turn; changed files were not restored")
        }
    }

    pub(crate) fn command_fork_partial(&self) -> &'static str {
        self.pick("已分叉，部分内容未带入", "Forked; part of it did not come over")
    }

    pub(crate) fn command_goal_set(&self, goal: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已设目标：{goal}"),
            Lang::En => format!("Goal set: {goal}"),
        }
    }

    pub(crate) fn slash_compact(&self) -> &'static str {
        self.pick("压缩上下文", "Compact the context")
    }

    pub(crate) fn slash_rename(&self) -> &'static str {
        self.pick("重命名对话", "Rename the conversation")
    }

    pub(crate) fn slash_rename_args(&self) -> &'static str {
        self.pick("<名称>", "<name>")
    }

    pub(crate) fn slash_fork(&self) -> &'static str {
        self.pick("分叉出新对话", "Fork into a new conversation")
    }

    pub(crate) fn slash_stop(&self) -> &'static str {
        self.pick("停止这一轮", "Stop this turn")
    }

    pub(crate) fn slash_goal(&self) -> &'static str {
        self.pick("设定目标", "Set its goal")
    }

    pub(crate) fn slash_goal_args(&self) -> &'static str {
        self.pick("<目标>", "<goal>")
    }

    pub(crate) fn slash_skill(&self) -> &'static str {
        self.pick("技能", "skill")
    }

    pub(crate) fn slash_none(&self) -> &'static str {
        self.pick("无匹配命令", "No matching commands")
    }

    pub(crate) fn slash_reading(&self) -> &'static str {
        self.pick("正在读取本对话可用的命令…", "Reading what this conversation offers…")
    }

    /// The commands could not be read, and the words were not sent.
    pub(crate) fn slash_unread(&self) -> &'static str {
        self.pick("无法读取本对话可用的命令，未发送", "Its commands could not be read: not sent")
    }

    pub(crate) fn slash_unknown(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("未知命令 /{name}，未发送"),
            Lang::En => format!("No command /{name}: not sent"),
        }
    }

    pub(crate) fn slash_needs(&self, usage: &str) -> String {
        match self.lang {
            Lang::Zh => format!("需要参数：{usage}"),
            Lang::En => format!("Needs arguments: {usage}"),
        }
    }

    /// A command taken to be done once the turn at work ends.
    pub(crate) fn slash_queued(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("/{name} 已排队，这一轮结束后执行"),
            Lang::En => format!("/{name} waits for this turn to end"),
        }
    }

    pub(crate) fn model_title(&self) -> &'static str {
        self.pick("模型", "Model")
    }

    pub(crate) fn model_effort(&self) -> &'static str {
        self.pick("推理强度", "Reasoning effort")
    }

    pub(crate) fn model_speed(&self) -> &'static str {
        self.pick("速度", "Speed")
    }

    pub(crate) fn model_default(&self) -> &'static str {
        self.pick("默认", "default")
    }

    pub(crate) fn model_standard(&self) -> &'static str {
        self.pick("标准", "Standard")
    }

    pub(crate) fn model_compaction(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("手动压缩用 {name}，闲置压缩暂停"),
            Lang::En => format!("Manual compaction uses {name}, idle compaction paused"),
        }
    }

    pub(crate) fn model_too_long(&self) -> &'static str {
        self.pick("此对话已超出该模型的上下文", "This conversation is longer than its context")
    }

    pub(crate) fn model_none_listed(&self) -> &'static str {
        self.pick("这段对话的智能体没有列出可选的模型", "Its agent lists no models to choose from")
    }

    pub(crate) fn model_no_efforts(&self) -> &'static str {
        self.pick("当前模型没有可选的推理强度", "The model chosen takes no reasoning efforts")
    }

    pub(crate) fn model_no_speeds(&self) -> &'static str {
        self.pick("当前模型没有可选的速度", "The model chosen offers no other speed")
    }

    pub(crate) fn model_next_turn(&self, model: &str) -> String {
        match self.lang {
            Lang::Zh => format!("下一轮起使用 {model}"),
            Lang::En => format!("Using {model} from the next turn"),
        }
    }

    /// A reasoning effort, in the host's own word where there is no other.
    pub(crate) fn effort(&self, effort: &str) -> String {
        let known = match (self.lang, effort) {
            (Lang::Zh, "none") => "无",
            (Lang::Zh, "minimal") => "最低",
            (Lang::Zh, "low") => "低",
            (Lang::Zh, "medium") => "中",
            (Lang::Zh, "high") => "高",
            (Lang::Zh, "xhigh") => "很高",
            (Lang::Zh, "max") => "最高",
            (Lang::En, "xhigh") => "extra high",
            _ => effort,
        };
        known.to_string()
    }

    pub(crate) fn rewind_ask(&self) -> &'static str {
        self.pick(
            "从这条消息重新开始？之后的对话将被移除，文件改动不会撤销。",
            "Restart from this message? Later messages will be removed; file changes stay.",
        )
    }

    pub(crate) fn rewind_go(&self) -> &'static str {
        self.pick("重新开始", "Restart")
    }

    pub(crate) fn rewind_again_ask(&self) -> &'static str {
        self.pick(
            "重新回答这一轮？这一轮及之后的对话将被移除，文件改动不会撤销。",
            "Answer this turn again? It and later messages will be removed; file changes stay.",
        )
    }

    pub(crate) fn rewind_again_go(&self) -> &'static str {
        self.pick("重新回答", "Answer again")
    }

    pub(crate) fn key_say_again(&self) -> &'static str {
        self.pick("编辑并重发", "edit and resend")
    }

    pub(crate) fn key_answer_again(&self) -> &'static str {
        self.pick("重新回答", "answer again")
    }

    pub(crate) fn key_fork_here(&self) -> &'static str {
        self.pick("从这里分叉", "fork from here")
    }

    pub(crate) fn queue_returned(&self, returned: Option<fastctx_types::composer::Returned>) -> &'static str {
        match returned {
            Some(fastctx_types::composer::Returned::NotRecorded) => self.pick("未送达", "Not delivered"),
            _ => self.queue_unobserved(),
        }
    }

    pub(crate) fn queue_review(&self) -> &'static str {
        self.pick(
            "核对退回的消息，按 Enter 重新发送，按 e 编辑",
            "Review the returned message. Enter resends it, e edits it.",
        )
    }

    pub(crate) fn queue_waits(&self) -> &'static str {
        self.pick("排队中", "waiting")
    }

    pub(crate) fn queue_going(&self) -> &'static str {
        self.pick("发送中", "going")
    }

    /// Another device is changing a queued message.
    pub(crate) fn queue_editing(&self) -> &'static str {
        self.pick("编辑中", "being edited")
    }

    pub(crate) fn queue_unobserved(&self) -> &'static str {
        self.pick("送达状态未知", "outcome unknown")
    }

    pub(crate) fn queue_attached(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("（{count} 个附件）"),
            Lang::En if count == 1 => "(1 attachment)".to_string(),
            Lang::En => format!("({count} attachments)"),
        }
    }

    /// The words that wait no longer go by themselves.
    pub(crate) fn queue_held(&self) -> &'static str {
        self.pick("排队已停下，等你放行：", "The line stands still until you let it go:")
    }

    /// A queued message is being changed in the place to type.
    pub(crate) fn queue_editing_here(&self) -> &'static str {
        self.pick("正在修改排队的话：Enter 保存，Esc 放弃", "Changing a queued message: Enter saves, Esc leaves it")
    }

    pub(crate) fn queue_key_steer(&self) -> &'static str {
        self.pick("引导（立即发）", "steer in now")
    }

    pub(crate) fn queue_key_remove(&self) -> &'static str {
        self.pick("移除", "remove")
    }

    pub(crate) fn queue_key_withdraw(&self) -> &'static str {
        self.pick("撤回", "withdraw")
    }

    pub(crate) fn queue_key_move(&self) -> &'static str {
        self.pick("上移 下移", "move up, down")
    }

    pub(crate) fn attach_title(&self) -> &'static str {
        self.pick("附件", "Attached")
    }

    pub(crate) fn attach_add(&self) -> &'static str {
        self.pick("添加附件", "Attach a file")
    }

    pub(crate) fn attach_remove(&self) -> &'static str {
        self.pick("移除附件", "Take an attachment off")
    }

    pub(crate) fn attach_go(&self) -> &'static str {
        self.pick("附上", "attach")
    }

    pub(crate) fn attach_path(&self) -> &'static str {
        self.pick("文件", "File")
    }

    pub(crate) fn attach_path_hint(&self) -> &'static str {
        self.pick(
            "运行本界面的这台电脑上的路径，~ 表示主目录；也可以把路径直接粘贴到输入框。",
            "A path on the computer this interface runs on, ~ for your own directory; a path can also be pasted into the place to type.",
        )
    }

    pub(crate) fn attach_no_file(&self) -> &'static str {
        self.pick("这个路径上没有文件（要写完整路径）", "No file is at this path (give it whole)")
    }

    pub(crate) fn attach_arriving(&self) -> &'static str {
        self.pick("上传中", "arriving")
    }

    pub(crate) fn attach_sending(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("正在上传 {name}…"),
            Lang::En => format!("Sending {name}…"),
        }
    }

    pub(crate) fn attach_done(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已附上 {name}，随下一句话发出"),
            Lang::En => format!("{name} is attached, and goes with the next words"),
        }
    }

    pub(crate) fn attach_removed(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已移除 {name}"),
            Lang::En => format!("{name} is taken off"),
        }
    }

    pub(crate) fn attach_none(&self) -> &'static str {
        self.pick("没有附件", "Nothing is attached")
    }

    /// Attachments go through the shared input, which this conversation's
    /// node does not keep.
    pub(crate) fn attach_not_here(&self) -> &'static str {
        self.pick("这段对话不能在这里附文件", "Files cannot be attached to this conversation from here")
    }

    pub(crate) fn attach_pasted_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("把 {name} 作为附件？"),
            Lang::En => format!("Attach {name}?"),
        }
    }

    pub(crate) fn clip_picture(&self) -> &'static str {
        self.pick("剪贴板里的图", "Picture on the clipboard")
    }

    pub(crate) fn clip_no_picture(&self) -> &'static str {
        self.pick("剪贴板里没有图", "There is no picture on the clipboard")
    }

    pub(crate) fn clip_remote(&self) -> &'static str {
        self.pick(
            "通过 SSH 连接时读不到你那台电脑的剪贴板：请把图存成文件，再按路径添加",
            "Over SSH the clipboard is on your own computer, out of reach: save the picture as a file and attach it by its path",
        )
    }

    pub(crate) fn clip_not(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("读不到剪贴板：{why}"),
            Lang::En => format!("The clipboard could not be read: {why}"),
        }
    }

    pub(crate) fn mention_hint(&self) -> &'static str {
        self.pick("输入文件名的一部分", "Type part of a file's name")
    }

    pub(crate) fn mention_searching(&self) -> &'static str {
        self.pick("正在查找文件…", "Looking for files…")
    }

    pub(crate) fn mention_none(&self) -> &'static str {
        self.pick("没有匹配的文件", "No file answers it")
    }

    pub(crate) fn mention_unsearched(&self) -> &'static str {
        self.pick("这段对话的文件无法查找", "This conversation's files cannot be searched")
    }

    /// Which of the items that hold the words looked for the caret is on.
    pub(crate) fn find_found(&self, at: usize, of: usize) -> String {
        match self.lang {
            Lang::Zh => format!("第 {at} 处，共 {of} 处"),
            Lang::En => format!("{at} of {of}"),
        }
    }

    pub(crate) fn find_key_next(&self) -> &'static str {
        self.pick("下一处、上一处", "next, previous")
    }

    // What a turn took.

    /// A count of tokens, short: `812`, `52.2k`, `1.3M`.
    pub(crate) fn tokens(&self, count: u64) -> String {
        match count {
            0..1_000 => count.to_string(),
            1_000..1_000_000 => format!("{:.1}k", count as f64 / 1_000.0),
            _ => format!("{:.1}M", count as f64 / 1_000_000.0),
        }
    }

    /// An amount in millionths of a dollar.
    pub(crate) fn cost(&self, micro: u64) -> String {
        if micro < 10_000 {
            self.pick("不到 $0.01", "under $0.01").to_string()
        } else {
            format!("${:.2}", micro as f64 / 1_000_000.0)
        }
    }

    pub(crate) fn turn_took(&self, lasted: &str) -> String {
        match self.lang {
            Lang::Zh => format!("用时 {lasted}"),
            Lang::En => format!("took {lasted}"),
        }
    }

    /// The tokens a turn took in and gave out, in its closing line.
    pub(crate) fn turn_tokens(&self, input: u64, output: u64) -> String {
        match self.lang {
            Lang::Zh => format!("输入 {} · 输出 {}", self.tokens(input), self.tokens(output)),
            Lang::En => format!("in {} · out {}", self.tokens(input), self.tokens(output)),
        }
    }

    /// Over everything a turn's host reported of it.
    pub(crate) fn turn_info(&self) -> &'static str {
        self.pick("这一轮", "This turn")
    }

    pub(crate) fn turn_key_info(&self) -> &'static str {
        self.pick("这一轮的用量", "what it took")
    }

    pub(crate) fn turn_model(&self) -> &'static str {
        self.pick("模型", "Model")
    }

    /// An effort its host was asked for, which its engine may have changed.
    pub(crate) fn turn_requested(&self, effort: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{effort}（请求）"),
            Lang::En => format!("{effort} (requested)"),
        }
    }

    pub(crate) fn turn_took_label(&self) -> &'static str {
        self.pick("用时", "Took")
    }

    pub(crate) fn turn_usage(&self) -> &'static str {
        self.pick("用量", "Tokens")
    }

    pub(crate) fn turn_spent(&self, input: u64, cached: u64, output: u64, reasoning: u64) -> String {
        let count = |count: u64| {
            let digits = count.to_string();
            let mut out = String::new();
            for (index, digit) in digits.chars().enumerate() {
                if index > 0 && (digits.len() - index).is_multiple_of(3) {
                    out.push(',');
                }
                out.push(digit);
            }
            out
        };
        let mut parts = Vec::new();
        match self.lang {
            Lang::Zh => {
                parts.push(format!("输入 {}", count(input)));
                if cached > 0 {
                    parts.push(format!("缓存命中 {}", count(cached)));
                }
                parts.push(format!("输出 {}", count(output)));
                if reasoning > 0 {
                    parts.push(format!("其中推理 {}", count(reasoning)));
                }
                parts.join("，")
            }
            Lang::En => {
                parts.push(format!("in {}", count(input)));
                if cached > 0 {
                    parts.push(format!("{} from cache", count(cached)));
                }
                parts.push(format!("out {}", count(output)));
                if reasoning > 0 {
                    parts.push(format!("{} of it reasoning", count(reasoning)));
                }
                parts.join(", ")
            }
        }
    }

    pub(crate) fn turn_cost(&self) -> &'static str {
        self.pick("花费", "Cost")
    }

    pub(crate) fn turn_limits(&self) -> &'static str {
        self.pick("额度", "Limits")
    }

    // What the World told the session, said again.

    pub(crate) fn told_goal(&self, fact: crate::transcript::told::GoalFact, category: &str) -> String {
        use crate::transcript::told::GoalFact;
        let said = match fact {
            GoalFact::Opened => self.pick("目标已开始", "The goal is on"),
            GoalFact::UserStopped => {
                self.pick("你停下了这一轮，目标已暂停", "You stopped this turn; the goal is paused")
            }
            GoalFact::RequesterPaused => {
                self.pick("请它来的对话暂停了目标", "The conversation that asked for it paused the goal")
            }
            GoalFact::UsePaused => self.pick(
                "这段对话所用的登录已暂停使用，目标随之暂停",
                "The login this conversation uses is paused, and the goal with it",
            ),
            GoalFact::Compacted => self.pick(
                "上一轮放不下上下文，已压缩后继续",
                "The last turn's context did not fit; compacted, and going on",
            ),
            GoalFact::ContextAgain => self
                .pick("压缩后的第一轮仍放不下上下文", "The first turn after compaction still did not fit its context"),
            GoalFact::StandingRemind => self
                .pick("目标仍开着，这次停下没有留下唤醒条件", "The goal stands, and this stop left nothing to wake it"),
            GoalFact::StandingUnwoken => self.pick(
                "持续目标连续两次停下且未留下唤醒条件，已暂停",
                "The standing goal stopped twice with nothing to wake it, and is paused",
            ),
            GoalFact::WaitingChanged => self.pick(
                "同事的目标变了，这段对话等待的事随之改变",
                "The colleague's goal changed what this conversation waits for",
            ),
            GoalFact::ReviewExhausted => {
                self.pick("已连续给出两次复核建议，保留此次停止", "This stop stands after two consecutive suggestions")
            }
            GoalFact::ReviewFailed => self.pick("目标复核连续三次未完成", "Goal review failed three times"),
            GoalFact::Unreviewed => self.pick("此次停止未经独立复核", "This stop stands without an independent review"),
            GoalFact::RetryLimit => self.pick(
                "目标在这台电脑在线时连续出错六小时，已设为阻碍",
                "The goal failed for six hours while this computer was online, and is blocked",
            ),
            GoalFact::QuotaRecovered => {
                self.pick("额度暂停已结束，目标继续", "The usage pause is over; the goal goes on")
            }
            GoalFact::QuotaUnknown => {
                self.pick("宿主尚未确认可以正常使用额度", "The host has not confirmed that ordinary usage is allowed")
            }
            GoalFact::Advice => self.pick("复核智能体给出了建议", "The reviewer suggested a next step"),
            GoalFact::Stopped => {
                return match self.lang {
                    Lang::Zh => format!("上一轮出错停下（{category}），重新开始"),
                    Lang::En => format!("The last turn stopped on an error ({category}); starting again"),
                };
            }
        };
        said.to_string()
    }

    pub(crate) fn told_moved_to(&self, town: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已移到项目 {town}"),
            Lang::En => format!("Moved to project {town}"),
        }
    }

    pub(crate) fn told_moved_out(&self) -> &'static str {
        self.pick("已移出项目", "Removed from project")
    }

    pub(crate) fn told_desk_free(&self, who: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{who} 本轮结束，屏幕已空闲"),
            Lang::En => format!("{who}'s turn ended; the screen is free"),
        }
    }

    pub(crate) fn told_desk_taken(&self, who: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{who} 正在使用屏幕，结束后通知"),
            Lang::En => format!("{who} is using the screen; it is told when the screen is free"),
        }
    }

    pub(crate) fn told_desk_outside(&self) -> &'static str {
        self.pick("屏幕正被 Fastctx 之外的会话占用", "Computer Use is held by a session outside Fastctx")
    }

    pub(crate) fn told_job_ended(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("后台命令在 {machine} 上结束"),
            Lang::En => format!("Background command on {machine} ended"),
        }
    }

    /// How a command or a colleague's turn ended, from the words the World
    /// writes of it: `exited 0, 3m`, `stopped`, `turn completed`.
    pub(crate) fn told_how(&self, how: &str) -> String {
        // What follows the last comma is how long it took, where it is one.
        let (what, took) = match how.rsplit_once(", ") {
            Some((what, took)) if took.chars().next().is_some_and(|c| c.is_ascii_digit()) => (what, Some(took)),
            _ => (how, None),
        };
        let zh = self.lang == Lang::Zh;
        let said = if let Some(code) = what.strip_prefix("exited ") {
            if zh { format!("退出 {code}") } else { format!("exit {code}") }
        } else if let Some(signal) = what.strip_prefix("ended by signal ") {
            if zh { format!("被信号 {signal} 结束") } else { format!("ended by signal {signal}") }
        } else if let Some(turn) = what.strip_prefix("turn ") {
            let (turned, reason) =
                turn.split_once(": ").map_or((turn, None), |(turned, reason)| (turned, Some(reason)));
            let turned = match (turned, zh) {
                ("completed", true) => "本轮完成".to_string(),
                ("failed", true) => "本轮失败".to_string(),
                ("interrupted", true) => "本轮中断".to_string(),
                (other, true) => format!("本轮 {other}"),
                (other, false) => format!("turn {other}"),
            };
            match reason {
                Some(reason) => format!("{turned}{}{reason}", self.colon()),
                None => turned,
            }
        } else {
            let head = what.split(": ").next().unwrap_or(what);
            match head {
                "stopped" | "stopped by the user" => self.pick("已停止", "stopped"),
                "finished" => self.pick("已完成", "finished"),
                "interrupted" => self.pick("中断", "interrupted"),
                "failed" => self.pick("出错", "failed"),
                "could not run" => self.pick("未能运行", "could not run"),
                "in its turn" => self.pick("本轮进行中", "in its turn"),
                _ => self.pick("已结束", "ended"),
            }
            .to_string()
        };
        match took {
            Some(took) => format!("{said}  {took}"),
            None => said,
        }
    }
}
