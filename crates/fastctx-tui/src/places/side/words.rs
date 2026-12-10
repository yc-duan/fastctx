//! The words of the pages beside a conversation.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn plan_title(&self) -> &'static str {
        self.pick("计划", "Plan")
    }

    /// Written by a conversation on a machine this reader does not see.
    pub(crate) fn plan_by_elsewhere(&self) -> &'static str {
        self.pick("别处的对话", "a conversation elsewhere")
    }

    pub(crate) fn plan_none(&self) -> &'static str {
        self.pick("这段对话还没有计划", "This conversation has no plan yet")
    }

    pub(crate) fn plan_reading(&self) -> &'static str {
        self.pick("正在读取计划…", "Reading the plan…")
    }

    pub(crate) fn plan_unreadable(&self) -> &'static str {
        self.pick("未能读取计划", "The plan could not be read")
    }

    pub(crate) fn plan_saving(&self) -> &'static str {
        self.pick("正在保存…", "Saving…")
    }

    pub(crate) fn plan_saved(&self) -> &'static str {
        self.pick("已保存为新的一版", "Saved as its next version")
    }

    pub(crate) fn plan_conflict(&self) -> &'static str {
        self.pick(
            "计划在别处已有新的一版；再保存一次将以这里的文字覆盖它",
            "The plan has a newer version from elsewhere; saving again writes this text over it",
        )
    }

    pub(crate) fn plan_key_write(&self) -> &'static str {
        self.pick("写计划", "write one")
    }

    pub(crate) fn plan_key_answer(&self) -> &'static str {
        self.pick("回答提问", "answer")
    }

    /// Over the questions a plan asks, where there are several.
    pub(crate) fn plan_asks(&self) -> &'static str {
        self.pick("计划里的提问", "The plan's questions")
    }

    pub(crate) fn plan_suggested(&self) -> &'static str {
        self.pick("建议", "suggested")
    }

    /// An answer to a question of the plan, as the user's words.
    pub(crate) fn plan_reply(&self, question: &str, option: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{question}：{option}"),
            Lang::En => format!("{question}: {option}"),
        }
    }

    pub(crate) fn plan_answering(&self) -> &'static str {
        self.pick("正在告诉对话…", "Telling the conversation…")
    }

    pub(crate) fn plan_answered(&self) -> &'static str {
        self.pick("已作为你的话发给对话", "Sent to the conversation as your words")
    }

    // The goal.

    pub(crate) fn goal_title(&self) -> &'static str {
        self.pick("目标", "Goal")
    }

    pub(crate) fn goal_ask(&self) -> &'static str {
        self.pick("描述目标", "Describe the goal")
    }

    pub(crate) fn goal_rewrite(&self) -> &'static str {
        self.pick("改写目标", "Rewrite the goal")
    }

    pub(crate) fn goal_set(&self) -> &'static str {
        self.pick("设为目标", "Set as goal")
    }

    pub(crate) fn goal_standing(&self) -> &'static str {
        self.pick("持续", "Standing")
    }

    pub(crate) fn goal_standing_tip(&self) -> &'static str {
        self.pick(
            "无完成条件：每次停止时留下唤醒条件，继续执行",
            "No end condition: each stop leaves a wake-up condition and work resumes",
        )
    }

    pub(crate) fn goal_standing_goal(&self) -> &'static str {
        self.pick("持续目标", "Standing goal")
    }

    /// Who set a goal the conversation set for itself.
    pub(crate) fn goal_by_itself(&self) -> &'static str {
        self.pick("对话自行设定", "set by the conversation")
    }

    pub(crate) fn goal_state(&self, status: fastctx_types::goals::Status) -> &'static str {
        use fastctx_types::goals::Status;
        match status {
            Status::Active => self.pick("进行中", "Under way"),
            Status::Paused => self.pick("已暂停", "Paused"),
            Status::Blocked => self.pick("阻碍", "Blocked"),
            Status::Complete => self.pick("已完成", "Done"),
        }
    }

    pub(crate) fn goal_paused_asked(&self) -> &'static str {
        self.pick("按指示暂停", "Paused on request")
    }

    pub(crate) fn goal_paused_by_hand(&self) -> &'static str {
        self.pick("手动暂停", "Paused manually")
    }

    pub(crate) fn goal_paused_world(&self) -> &'static str {
        self.pick("已停止，待决定", "Stopped; needs a decision")
    }

    pub(crate) fn goal_paused_unwoken(&self) -> &'static str {
        self.pick("连续两次停止且未留下唤醒条件", "Stopped twice in a row with no wake-up condition")
    }

    /// Paused for want of quota; `until`, when it goes on by itself.
    pub(crate) fn goal_paused_quota(&self, until: Option<&str>) -> String {
        match (self.lang, until) {
            (Lang::Zh, Some(until)) => format!("额度用完，{until} 继续"),
            (Lang::Zh, None) => "额度用完".to_string(),
            (Lang::En, Some(until)) => format!("Out of quota, goes on at {until}"),
            (Lang::En, None) => "Out of quota".to_string(),
        }
    }

    pub(crate) fn goal_done_said(&self) -> &'static str {
        self.pick("完成说明", "How it was done")
    }

    pub(crate) fn goal_blocked_said(&self) -> &'static str {
        self.pick("阻碍说明", "What blocks it")
    }

    /// Over what the goal's sentinel made of a stop.
    pub(crate) fn goal_sentinel(&self) -> &'static str {
        self.pick("观测", "Watcher")
    }

    pub(crate) fn goal_looked_at(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{at} 查看"),
            Lang::En => format!("Looked at {at}"),
        }
    }

    pub(crate) fn goal_looked(&self) -> &'static str {
        self.pick("查看", "Looked at")
    }

    pub(crate) fn goal_saw(&self) -> &'static str {
        self.pick("发现", "Saw")
    }

    pub(crate) fn goal_thinks(&self) -> &'static str {
        self.pick("认为", "Thinks")
    }

    pub(crate) fn goal_none(&self) -> &'static str {
        self.pick("这段对话没有目标", "This conversation has no goal")
    }

    pub(crate) fn goal_reading(&self) -> &'static str {
        self.pick("正在读取目标…", "Reading the goal…")
    }

    pub(crate) fn goal_unreadable(&self) -> &'static str {
        self.pick("未能读取目标", "The goal could not be read")
    }

    pub(crate) fn goal_earlier(&self) -> &'static str {
        self.pick("历史目标", "Earlier goals")
    }

    pub(crate) fn goal_dropped(&self) -> &'static str {
        self.pick("已放弃", "Put down")
    }

    pub(crate) fn goal_span(&self, from: &str, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{from} 到 {to}"),
            Lang::En => format!("{from} to {to}"),
        }
    }

    pub(crate) fn goal_saved(&self) -> &'static str {
        self.pick("目标已保存", "Goal saved")
    }

    pub(crate) fn goal_paused_said(&self) -> &'static str {
        self.pick("目标已暂停", "Goal paused")
    }

    pub(crate) fn goal_resumed_said(&self) -> &'static str {
        self.pick("目标已继续", "Goal resumed")
    }

    pub(crate) fn goal_cleared(&self) -> &'static str {
        self.pick("目标已清除", "Goal cleared")
    }

    pub(crate) fn goal_changed_elsewhere(&self) -> &'static str {
        self.pick("目标已在别处修改，请确认后再改", "Changed elsewhere; review before changing")
    }

    pub(crate) fn goal_failed(&self) -> &'static str {
        self.pick("目标修改失败", "Could not change the goal")
    }

    pub(crate) fn goal_pause(&self) -> &'static str {
        self.pick("暂停", "Pause")
    }

    pub(crate) fn goal_resume(&self) -> &'static str {
        self.pick("继续", "Resume")
    }

    pub(crate) fn goal_clear(&self) -> &'static str {
        self.pick("清除", "Clear")
    }

    pub(crate) fn goal_clear_title(&self) -> &'static str {
        self.pick("清除目标？", "Clear the goal?")
    }

    pub(crate) fn goal_clear_what(&self) -> &'static str {
        self.pick(
            "对话不再由这个目标推动继续；目标移入历史目标。",
            "The conversation is no longer kept going by it; it moves among the earlier goals.",
        )
    }

    pub(crate) fn goal_off(&self) -> &'static str {
        self.pick("此账号未开启目标功能", "Goals are off for this account")
    }

    pub(crate) fn goal_off_what(&self) -> &'static str {
        self.pick(
            "开启后，对话由目标推动持续工作，直到完成或确实无法继续。此开关属于账号，也可在对话设置的「观测」中更改。",
            "Once on, a goal keeps a conversation working until it is done or truly cannot go on. The switch is the account's, and is also under Watchers in the conversation settings.",
        )
    }

    pub(crate) fn goal_turn_on(&self) -> &'static str {
        self.pick("开启目标功能", "turn goals on")
    }

    pub(crate) fn goal_turned_on(&self) -> &'static str {
        self.pick("目标功能已开启", "Goals are on")
    }

    // What still runs.

    pub(crate) fn running_title(&self) -> &'static str {
        self.pick("运行中", "Running")
    }

    pub(crate) fn running_jobs(&self) -> &'static str {
        self.pick("后台命令", "Background commands")
    }

    pub(crate) fn running_watches(&self) -> &'static str {
        self.pick("观测", "Watchers")
    }

    pub(crate) fn running_none(&self) -> &'static str {
        self.pick("没有运行中的后台命令或观测", "No background command or watcher is running")
    }

    /// A command whose shell exited while `count` processes it started
    /// still run.
    pub(crate) fn running_shell_gone(&self, count: u32) -> String {
        match self.lang {
            Lang::Zh => format!("命令的 shell 已退出，仍有 {count} 个进程在运行"),
            Lang::En => format!("its shell exited; {count} of its processes still run"),
        }
    }

    pub(crate) fn running_key_output(&self) -> &'static str {
        self.pick("查看输出", "output")
    }

    pub(crate) fn running_key_record(&self) -> &'static str {
        self.pick("查看记录", "record")
    }

    pub(crate) fn running_stop(&self) -> &'static str {
        self.pick("停止", "Stop")
    }

    pub(crate) fn running_stop_title(&self) -> &'static str {
        self.pick("停止此命令？", "Stop this command?")
    }

    pub(crate) fn running_stop_what(&self) -> &'static str {
        self.pick("智能体将收到手动停止的通知。", "The agent is told it was stopped by hand.")
    }

    pub(crate) fn running_stop_asked(&self) -> &'static str {
        self.pick("已停止", "Stopped")
    }

    pub(crate) fn running_withdraw(&self) -> &'static str {
        self.pick("撤销", "Withdraw")
    }

    pub(crate) fn running_withdraw_title(&self) -> &'static str {
        self.pick("撤销这项观测？", "Withdraw this watcher?")
    }

    pub(crate) fn running_withdraw_what(&self) -> &'static str {
        self.pick(
            "撤销后停止巡检，不再唤醒对话；已有记录保留。",
            "It stops looking and no longer wakes the conversation; what it recorded is kept.",
        )
    }

    pub(crate) fn running_withdrawn(&self) -> &'static str {
        self.pick("已撤销", "Withdrawn")
    }

    pub(crate) fn watch_phase(&self, phase: &fastctx_types::sentinel_control::Phase) -> &'static str {
        use fastctx_types::sentinel_control::Phase;
        match phase {
            Phase::Starting => self.pick("启动中", "Starting"),
            Phase::Watching => self.pick("观测中", "Watching"),
            Phase::Satisfied => self.pick("已成立", "Met"),
            Phase::Unable => self.pick("无法观测", "Cannot watch"),
            Phase::Withdrawn => self.pick("已撤销", "Withdrawn"),
            Phase::Unavailable => self.pick("暂不可达", "Unreachable for now"),
        }
    }

    /// When a sentinel wakes its conversation at a time set for it.
    pub(crate) fn watch_wakes_at(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("定时唤醒对话：{at}"),
            Lang::En => format!("wakes the conversation at {at}"),
        }
    }

    /// When a sentinel next looks or is woken.
    pub(crate) fn watch_next(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("下次 {at}"),
            Lang::En => format!("next at {at}"),
        }
    }

    pub(crate) fn watch_nothing(&self) -> &'static str {
        self.pick("尚无记录", "Nothing recorded yet")
    }

    pub(crate) fn watch_unreadable(&self) -> &'static str {
        self.pick("无法读取记录", "The record could not be read")
    }

    pub(crate) fn watch_older(&self) -> &'static str {
        self.pick("更早的记录", "earlier")
    }

    /// A sentinel that only wakes its conversation at set times, with the
    /// line it tells then.
    pub(crate) fn watch_alarm(&self, tell: &str) -> String {
        match (self.lang, tell.is_empty()) {
            (Lang::Zh, true) => "闹钟".to_string(),
            (Lang::Zh, false) => format!("闹钟：{tell}"),
            (Lang::En, true) => "Alarm".to_string(),
            (Lang::En, false) => format!("Alarm: {tell}"),
        }
    }

    // Those it works with.

    pub(crate) fn team_title(&self) -> &'static str {
        self.pick("协作", "Team")
    }

    pub(crate) fn team_colleagues(&self) -> &'static str {
        self.pick("模型协作", "Colleagues")
    }

    pub(crate) fn team_agents(&self) -> &'static str {
        self.pick("子代理", "Subagents")
    }

    pub(crate) fn team_none(&self) -> &'static str {
        self.pick("暂无模型协作或子代理", "No colleagues or subagents yet")
    }

    pub(crate) fn team_unreadable(&self) -> &'static str {
        self.pick("无法读取协作", "The team could not be read")
    }

    pub(crate) fn team_agent_unreadable(&self) -> &'static str {
        self.pick("无法读取子代理的记录", "The subagent's record could not be read")
    }

    pub(super) fn team_standing(&self, standing: super::team::Standing) -> &'static str {
        use super::team::Standing;
        match standing {
            Standing::Working => self.pick("工作中", "Working"),
            Standing::Waiting => self.pick("等待回复", "Awaiting reply"),
            Standing::Done => self.pick("已交回", "Handed back"),
            Standing::Failed => self.pick("失败", "Failed"),
            Standing::Stopped => self.pick("已停止", "Stopped"),
            Standing::Unknown => self.pick("状态未知", "State unknown"),
        }
    }

    pub(crate) fn team_at_work(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个工作中"),
            Lang::En => format!("{count} at work"),
        }
    }

    pub(crate) fn team_key_did(&self) -> &'static str {
        self.pick("查看记录", "what it did")
    }

    // The files it changed.

    pub(crate) fn files_title(&self) -> &'static str {
        self.pick("文件", "Files")
    }

    pub(crate) fn files_none(&self) -> &'static str {
        self.pick("这段对话没有改过文件", "This conversation changed no file")
    }

    pub(crate) fn files_unkept(&self) -> &'static str {
        self.pick(
            "对话所在的电脑没有保留它的文件改动记录",
            "The computer the conversation lives on keeps no record of the files it changed",
        )
    }

    pub(crate) fn files_unreadable(&self) -> &'static str {
        self.pick("无法读取文件改动", "The changes could not be read")
    }

    pub(crate) fn files_count(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个文件"),
            Lang::En if count == 1 => "1 file".to_string(),
            Lang::En => format!("{count} files"),
        }
    }

    /// How many times a file was changed.
    pub(crate) fn files_times(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 次"),
            Lang::En => format!("{count} changes"),
        }
    }

    pub(crate) fn files_key_changes(&self) -> &'static str {
        self.pick("查看改动", "changes")
    }

    pub(crate) fn files_key_content(&self) -> &'static str {
        self.pick("查看内容", "content")
    }

    pub(crate) fn files_key_copy_path(&self) -> &'static str {
        self.pick("复制路径", "copy path")
    }

    pub(crate) fn changes_added(&self) -> &'static str {
        self.pick("新建", "Added")
    }

    pub(crate) fn changes_changed(&self) -> &'static str {
        self.pick("修改", "Changed")
    }

    pub(crate) fn changes_removed(&self) -> &'static str {
        self.pick("删除", "Removed")
    }

    pub(crate) fn changes_nothing(&self) -> &'static str {
        self.pick("没有可显示的行", "No lines to show")
    }

    pub(crate) fn changes_unkept(&self) -> &'static str {
        self.pick("这次改动的正文未随记录保留", "The lines of this change were not kept with its record")
    }

    pub(crate) fn changes_unreadable(&self) -> &'static str {
        self.pick("无法读取这次改动", "This change could not be read")
    }

    // Where it is pointed, and its MCP servers.

    pub(crate) fn where_title(&self) -> &'static str {
        self.pick("所在与 MCP", "Where and MCP")
    }

    pub(crate) fn where_places(&self) -> &'static str {
        self.pick("所在的电脑与文件夹", "Computers and folders")
    }

    pub(crate) fn where_none(&self) -> &'static str {
        self.pick("没有指向任何电脑或文件夹", "Pointed at no computer or folder")
    }

    /// Beside a machine pointed at with no folder named.
    pub(crate) fn where_whole(&self) -> &'static str {
        self.pick("整台电脑", "the whole computer")
    }

    /// The machine the conversation lives on.
    pub(crate) fn where_lives(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("对话在 {machine}"),
            Lang::En => format!("lives on {machine}"),
        }
    }

    pub(crate) fn where_pick_machine(&self) -> &'static str {
        self.pick("选择电脑", "Choose a computer")
    }

    pub(crate) fn where_pick_folder(&self) -> &'static str {
        self.pick("选择文件夹", "Choose a folder")
    }

    pub(crate) fn where_key_add(&self) -> &'static str {
        self.pick("添加", "add")
    }

    pub(crate) fn where_key_remove(&self) -> &'static str {
        self.pick("移除", "remove")
    }

    pub(crate) fn where_key_switch(&self) -> &'static str {
        self.pick("开关", "switch")
    }

    pub(crate) fn where_failed(&self) -> &'static str {
        self.pick("未能更改", "It could not be changed")
    }

    pub(crate) fn where_mcp_next(&self) -> &'static str {
        self.pick("开关在对话下次启动时生效", "A switch takes effect when the conversation next starts")
    }

    pub(crate) fn where_mcp_none(&self) -> &'static str {
        self.pick("此账号没有 MCP 服务器", "The account has no MCP servers")
    }

    pub(crate) fn where_mcp_remote(&self) -> &'static str {
        self.pick("网址型", "by address")
    }

    pub(crate) fn where_mcp_command(&self) -> &'static str {
        self.pick("命令型", "by command")
    }

    pub(crate) fn where_mcp_unknown(&self) -> &'static str {
        self.pick("未知类型", "of an unknown kind")
    }

    // What it uses.

    pub(crate) fn usage_title(&self) -> &'static str {
        self.pick("用量", "Usage")
    }

    pub(crate) fn usage_context(&self) -> &'static str {
        self.pick("上下文", "Context")
    }

    pub(crate) fn usage_limits(&self) -> &'static str {
        self.pick("额度", "Limits")
    }

    /// When the limits were last read.
    pub(crate) fn usage_read(&self, ago: &str) -> String {
        match self.lang {
            Lang::Zh => format!("读于{ago}"),
            Lang::En => format!("read {ago}"),
        }
    }

    pub(crate) fn usage_resets(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{at} 重置"),
            Lang::En => format!("resets {at}"),
        }
    }

    pub(crate) fn usage_cost(&self) -> &'static str {
        self.pick("本对话花费", "Cost of this conversation")
    }

    pub(crate) fn usage_steps(&self) -> &'static str {
        self.pick("每一步的上下文", "Context at each step")
    }

    pub(crate) fn usage_steps_none(&self) -> &'static str {
        self.pick("宿主尚未报告任何一次请求的用量", "Its host has reported no request yet")
    }

    pub(crate) fn usage_col_time(&self) -> &'static str {
        self.pick("时间", "Time")
    }

    pub(crate) fn usage_col_context(&self) -> &'static str {
        self.pick("上下文", "Context")
    }

    pub(crate) fn usage_col_change(&self) -> &'static str {
        self.pick("增减", "Change")
    }

    pub(crate) fn usage_col_hit(&self) -> &'static str {
        self.pick("缓存命中", "Cached")
    }

    pub(crate) fn usage_col_output(&self) -> &'static str {
        self.pick("输出", "Output")
    }

    pub(crate) fn usage_col_tools(&self) -> &'static str {
        self.pick("此前完成的工具", "Tools finished before it")
    }

    pub(crate) fn usage_compacted(&self) -> &'static str {
        self.pick("已压缩", "compacted")
    }
}
