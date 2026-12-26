//! The words of the places at the top of the interface.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn talks_side_origin(&self) -> &'static str {
        self.pick("来由", "Opened")
    }

    pub(crate) fn talks_side_born(&self) -> &'static str {
        self.pick("开始", "Began")
    }

    pub(crate) fn talks_side_forked(&self) -> &'static str {
        self.pick("分叉自", "Forked from")
    }

    pub(crate) fn talks_side_id(&self) -> &'static str {
        self.pick("编号", "Id")
    }

    pub(crate) fn talks_side_state(&self) -> &'static str {
        self.pick("状态", "State")
    }

    pub(crate) fn talks_side_last(&self) -> &'static str {
        self.pick("上一步", "Last step")
    }

    pub(crate) fn talks(&self) -> &'static str {
        self.pick("对话", "Conversations")
    }

    pub(crate) fn talks_count(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 段对话"),
            Lang::En if count == 1 => "1 conversation".to_string(),
            Lang::En => format!("{count} conversations"),
        }
    }

    pub(crate) fn talks_archived(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("已归档 {count} 段"),
            Lang::En => format!("{count} archived"),
        }
    }

    pub(crate) fn talks_reading(&self) -> &'static str {
        self.pick("正在读取对话…", "Reading the conversations…")
    }

    pub(crate) fn talks_none(&self) -> &'static str {
        self.pick("还没有对话：在「世界」页按 n 开一段", "No conversations yet: n on the World page opens one")
    }

    pub(crate) fn talks_none_archived(&self) -> &'static str {
        self.pick("没有已归档的对话", "No conversation is archived")
    }

    pub(crate) fn talks_key_archived(&self) -> &'static str {
        self.pick("看已归档", "the archived")
    }

    pub(crate) fn talks_key_going(&self) -> &'static str {
        self.pick("看全部对话", "those that go on")
    }

    pub(crate) fn talks_key_delete_all(&self) -> &'static str {
        self.pick("全部删除", "delete all")
    }

    pub(crate) fn talks_delete_all_title(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("删除列出的 {count} 段已归档对话？"),
            Lang::En => format!("Delete the {count} archived conversations listed?"),
        }
    }

    pub(crate) fn talks_delete_all_what(&self) -> &'static str {
        self.pick(
            "将从所有设备永久删除这些对话和对应的派生代理会话（包括未归档的会话），以及附件、命令与输出、智能体自己的记录和各设备上的副本。",
            "This permanently deletes the listed conversations and their delegated agents, including unarchived agents. It includes messages, attachments, commands and output, agent records and copies on all devices.",
        )
    }

    pub(crate) fn talks_deleted(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("已删除 {count} 段对话"),
            Lang::En if count == 1 => "1 conversation deleted".to_string(),
            Lang::En => format!("{count} conversations deleted"),
        }
    }

    // A text read by its lines where it is.

    pub(crate) fn lines_reading(&self) -> &'static str {
        self.pick("正在读取…", "Reading…")
    }

    pub(crate) fn lines_unreadable(&self) -> &'static str {
        self.pick("无法读取", "It could not be read")
    }

    /// A command's output while the command still runs.
    pub(crate) fn lines_running(&self) -> &'static str {
        self.pick("运行中", "running")
    }

    pub(crate) fn lines_over(&self) -> &'static str {
        self.pick("已结束", "ended")
    }

    pub(crate) fn lines_count(&self, lines: u64) -> String {
        match self.lang {
            Lang::Zh => format!("{lines} 行"),
            Lang::En if lines == 1 => "1 line".to_string(),
            Lang::En => format!("{lines} lines"),
        }
    }

    pub(crate) fn lines_earlier(&self) -> &'static str {
        self.pick("更早的行", "earlier lines")
    }

    // A conversation begun.

    pub(crate) fn new_title(&self) -> &'static str {
        self.pick("新对话", "New conversation")
    }

    pub(crate) fn new_agent(&self) -> &'static str {
        self.pick("智能体", "Agent")
    }

    pub(crate) fn new_account(&self) -> &'static str {
        self.pick("账号", "Account")
    }

    pub(crate) fn new_project(&self) -> &'static str {
        self.pick("项目", "Project")
    }

    pub(crate) fn new_places(&self) -> &'static str {
        self.pick("电脑与文件夹", "Computers and folders")
    }

    pub(crate) fn new_places_none(&self) -> &'static str {
        self.pick("未指定", "none")
    }

    pub(crate) fn new_place_add(&self) -> &'static str {
        self.pick("添加电脑或文件夹…", "Add a computer or a folder…")
    }

    /// The line that takes `what` away.
    pub(crate) fn new_place_remove(&self, what: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除 {what}"),
            Lang::En => format!("Remove {what}"),
        }
    }

    /// Beside the model a login uses where none is chosen.
    pub(crate) fn new_usual(&self) -> &'static str {
        self.pick("默认", "its usual")
    }

    pub(crate) fn new_mcp(&self) -> &'static str {
        self.pick("此对话启用的 MCP 服务器", "The MCP servers this conversation runs with")
    }

    pub(crate) fn new_mcp_on(&self, on: usize, all: usize) -> String {
        match self.lang {
            Lang::Zh if on == all => format!("全部启用（{all}）"),
            Lang::Zh => format!("启用 {on} / {all}"),
            Lang::En if on == all => format!("all {all} on"),
            Lang::En => format!("{on} of {all} on"),
        }
    }

    pub(crate) fn new_files(&self) -> &'static str {
        self.pick("附件", "Files")
    }

    pub(crate) fn new_files_none(&self) -> &'static str {
        self.pick("无", "none")
    }

    pub(crate) fn new_no_agent(&self) -> &'static str {
        self.pick("没有可开启对话的智能体登录", "No agent login a conversation can be opened on")
    }

    /// Why no conversation opens on a login the World is not applied to.
    pub(crate) fn new_not_applied(&self) -> &'static str {
        self.pick("未接入", "not applied")
    }

    pub(crate) fn new_workbench_off(&self) -> &'static str {
        self.pick("工作台未开启", "workbench off")
    }

    pub(crate) fn new_words_long(&self) -> &'static str {
        self.pick(
            "第一句话过长：带附件时不超过三万字，请缩短或将其存为文件后作为附件",
            "The first words are too long to go with files: shorten them, or attach them as a file",
        )
    }

    pub(crate) fn new_consent_title(&self) -> &'static str {
        self.pick("需要授权", "Leave is needed")
    }

    pub(crate) fn new_consent_what(&self) -> &'static str {
        self.pick(
            "Claude 将直接运行命令、修改文件、访问网络，不再逐项确认，等同于 Claude Code 的「Bypass permissions」。可随时在智能体页撤销。",
            "Claude will run commands, change files and reach the network without asking each time, as Claude Code's \"Bypass permissions\" does. It can be withdrawn at any time on the agent's page.",
        )
    }

    pub(crate) fn new_consent(&self) -> &'static str {
        self.pick("授权并开始", "Give leave and begin")
    }

    pub(crate) fn new_starting(&self) -> &'static str {
        self.pick("正在开启对话…", "Opening the conversation…")
    }

    pub(crate) fn new_unconfirmed(&self) -> &'static str {
        self.pick(
            "新对话可能已经创建。请先查看最近的对话，再决定是否重发。",
            "The conversation may have opened. Check recent conversations before sending again.",
        )
    }

    pub(crate) fn new_failed(&self) -> &'static str {
        self.pick("未能开启对话", "The conversation could not be opened")
    }

    pub(crate) fn new_first_words(&self) -> &'static str {
        self.pick("第一句话…", "The first words…")
    }

    pub(crate) fn new_agents_reading(&self) -> &'static str {
        self.pick("正在读取各台电脑上的智能体登录…", "Reading the agent logins on each computer…")
    }

    pub(crate) fn new_agents_unread(&self) -> &'static str {
        self.pick("未能读取智能体登录", "The agent logins could not be read")
    }

    pub(crate) fn new_key_begin(&self) -> &'static str {
        self.pick("开始", "begin")
    }

    pub(crate) fn new_key_settings(&self) -> &'static str {
        self.pick("设置", "settings")
    }

    // The World as it is now.

    pub(crate) fn now_waiting(&self) -> &'static str {
        self.pick("待处理", "Waiting for you")
    }

    pub(crate) fn now_working(&self) -> &'static str {
        self.pick("工作中", "At work")
    }

    pub(crate) fn now_nobody(&self) -> &'static str {
        self.pick("没有对话在工作", "No conversation is at work")
    }

    pub(crate) fn now_lately(&self) -> &'static str {
        self.pick("近况", "Lately")
    }

    /// How far back what happened is told.
    pub(crate) fn now_span(&self, hours: u64) -> String {
        match (self.lang, hours) {
            (Lang::Zh, 0..48) => format!("最近 {hours} 小时"),
            (Lang::Zh, _) => format!("最近 {} 天", hours / 24),
            (Lang::En, 1) => "the last hour".to_string(),
            (Lang::En, 0..48) => format!("the last {hours} hours"),
            (Lang::En, _) => format!("the last {} days", hours / 24),
        }
    }

    pub(crate) fn now_key_span(&self) -> &'static str {
        self.pick("近况的时间范围", "how far back")
    }

    pub(crate) fn now_key_across(&self) -> &'static str {
        self.pick("到近况 / 回来", "to what happened / back")
    }

    pub(crate) fn now_nothing(&self) -> &'static str {
        self.pick("没有新动态", "Nothing new")
    }

    /// The machines that could not tell what happened on them.
    pub(crate) fn now_untold(&self, machines: &str) -> String {
        match self.lang {
            Lang::Zh => format!("未获取：{machines}"),
            Lang::En => format!("Not told by: {machines}"),
        }
    }

    pub(crate) fn now_turn_done(&self, who: &str, said: Option<&str>) -> String {
        match (self.lang, said) {
            (Lang::Zh, Some(said)) => format!("{who} 一轮完成：{said}"),
            (Lang::Zh, None) => format!("{who} 一轮完成"),
            (Lang::En, Some(said)) => format!("{who} finished a turn: {said}"),
            (Lang::En, None) => format!("{who} finished a turn"),
        }
    }

    pub(crate) fn now_turn_failed(&self, who: &str, reason: Option<&str>) -> String {
        match (self.lang, reason) {
            (Lang::Zh, Some(reason)) => format!("{who} 一轮失败：{reason}"),
            (Lang::Zh, None) => format!("{who} 一轮失败"),
            (Lang::En, Some(reason)) => format!("{who}: a turn failed: {reason}"),
            (Lang::En, None) => format!("{who}: a turn failed"),
        }
    }

    pub(crate) fn now_turn_stopped(&self, who: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{who} 一轮已中断"),
            Lang::En => format!("{who}: a turn was stopped"),
        }
    }

    pub(crate) fn now_job_ended(&self, machine: &str, how: &str, script: &str) -> String {
        match self.lang {
            Lang::Zh => format!("后台命令在 {machine} 上结束（{how}）：{script}"),
            Lang::En => format!("Background command on {machine} ended ({how}): {script}"),
        }
    }

    pub(crate) fn now_asked(&self, who: &str, label: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{who} 创建了派生代理「{label}」"),
            Lang::En => format!("{who} delegated a task: \"{label}\""),
        }
    }

    pub(crate) fn now_begun(&self, who: &str) -> String {
        match self.lang {
            Lang::Zh => format!("新对话：{who}"),
            Lang::En => format!("New conversation: {who}"),
        }
    }

    pub(crate) fn now_moved(&self, who: &str, town: Option<&str>) -> String {
        match (self.lang, town) {
            (Lang::Zh, Some(town)) => format!("{who} 移到项目 {town}"),
            (Lang::Zh, None) => format!("{who} 移出项目"),
            (Lang::En, Some(town)) => format!("{who} moved to project {town}"),
            (Lang::En, None) => format!("{who} removed from its project"),
        }
    }

    pub(crate) fn now_project(&self, name: &str, version: u32) -> String {
        match self.lang {
            Lang::Zh => format!("项目 {name} 更新为第 {version} 版"),
            Lang::En => format!("Project {name} is at version {version}"),
        }
    }

    pub(crate) fn now_uncertain(&self, who: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{who}：送达状态未知"),
            Lang::En => format!("{who}: not known whether the words arrived"),
        }
    }

    pub(crate) fn now_undelivered(&self, colleague: &str, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{colleague} 的答复未能交给 {to}"),
            Lang::En => format!("{colleague}'s answer could not be handed to {to}"),
        }
    }

    pub(crate) fn now_machine(&self, machine: &str, online: bool) -> String {
        match (self.lang, online) {
            (Lang::Zh, true) => format!("{machine} 上线"),
            (Lang::Zh, false) => format!("{machine} 离线"),
            (Lang::En, true) => format!("{machine} came online"),
            (Lang::En, false) => format!("{machine} went offline"),
        }
    }

    pub(crate) fn projects_side_talks(&self) -> &'static str {
        self.pick("对话", "Conversations")
    }

    pub(crate) fn projects_side_rules(&self) -> &'static str {
        self.pick("须知", "Instructions")
    }

    pub(crate) fn projects_count(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个项目"),
            Lang::En if count == 1 => "1 project".to_string(),
            Lang::En => format!("{count} projects"),
        }
    }

    // What its owner does to a project.

    pub(crate) fn project_share(&self) -> &'static str {
        self.pick("共享…", "Share…")
    }

    pub(crate) fn project_transfer(&self) -> &'static str {
        self.pick("转交…", "Hand over…")
    }

    pub(crate) fn project_delete(&self) -> &'static str {
        self.pick("删除项目…", "Delete the project…")
    }

    pub(crate) fn project_share_title(&self, project: &str) -> String {
        match self.lang {
            Lang::Zh => format!("共享「{project}」"),
            Lang::En => format!("Share \"{project}\""),
        }
    }

    pub(crate) fn project_share_what(&self) -> &'static str {
        self.pick(
            "对方可读写此项目的记录，并可在其中新建对话。选中一个账号即共享给它，再选一次撤回。",
            "They can read and write the project's records and start conversations in it. Choosing an account shares it; choosing it again takes that back.",
        )
    }

    /// Beside an account a project is shared with.
    pub(crate) fn project_shared(&self) -> &'static str {
        self.pick("已共享", "shared")
    }

    pub(crate) fn project_share_done(&self) -> &'static str {
        self.pick("共享已更改", "Sharing changed")
    }

    pub(crate) fn project_shared_by(&self, owner: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{owner} 共享给你"),
            Lang::En => format!("shared with you by {owner}"),
        }
    }

    pub(crate) fn project_transfer_title(&self, project: &str) -> String {
        match self.lang {
            Lang::Zh => format!("转交「{project}」"),
            Lang::En => format!("Hand over \"{project}\""),
        }
    }

    pub(crate) fn project_transfer_what(&self, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("项目及其记录将归 {to} 所有。"),
            Lang::En => format!("The project and its records will be {to}'s."),
        }
    }

    pub(crate) fn project_transfer_go(&self) -> &'static str {
        self.pick("转交", "Hand over")
    }

    pub(crate) fn project_transfer_done(&self) -> &'static str {
        self.pick("已转交", "Handed over")
    }

    pub(crate) fn project_delete_title(&self, project: &str) -> String {
        match self.lang {
            Lang::Zh => format!("删除「{project}」"),
            Lang::En => format!("Delete \"{project}\""),
        }
    }

    pub(crate) fn project_delete_what(&self, conversations: usize) -> String {
        match (self.lang, conversations) {
            (Lang::Zh, 0) => "将删除项目及其记录，无法恢复。".to_string(),
            (Lang::Zh, count) => format!("将删除项目、其记录及其中的 {count} 段对话，无法恢复。"),
            (Lang::En, 0) => "The project and its records are deleted, for good.".to_string(),
            (Lang::En, count) => {
                format!("The project, its records and the {count} conversations in it are deleted, for good.")
            }
        }
    }

    pub(crate) fn project_delete_shared(&self) -> &'static str {
        self.pick(
            "被共享者在其中的对话将移出项目。",
            "The conversations of those it is shared with are moved out of it.",
        )
    }

    // What agents changed on the machines.

    pub(crate) fn activity(&self) -> &'static str {
        self.pick("活动", "Activity")
    }

    pub(crate) fn activity_span(&self, days: u64) -> String {
        match (self.lang, days) {
            (Lang::Zh, 1) => "最近 24 小时".to_string(),
            (Lang::Zh, days) => format!("最近 {days} 天"),
            (Lang::En, 1) => "the last day".to_string(),
            (Lang::En, days) => format!("the last {days} days"),
        }
    }

    pub(crate) fn activity_key_span(&self) -> &'static str {
        self.pick("时间范围", "span")
    }

    pub(crate) fn activity_by_talk(&self) -> &'static str {
        self.pick("按对话", "by conversation")
    }

    pub(crate) fn activity_by_machine(&self) -> &'static str {
        self.pick("按电脑", "by computer")
    }

    pub(crate) fn activity_more(&self) -> &'static str {
        self.pick("更早改动", "Earlier changes")
    }

    pub(crate) fn activity_retry(&self) -> &'static str {
        self.pick("重试", "Retry")
    }

    pub(crate) fn activity_partial(&self) -> &'static str {
        self.pick("仅统计已读取的改动", "Only loaded changes are included")
    }

    pub(crate) fn activity_quiet(&self) -> &'static str {
        self.pick("此时段没有文件改动", "No file was changed in this span")
    }

    /// Beside a session the World does not hold.
    pub(crate) fn activity_not_held(&self) -> &'static str {
        self.pick("未接入", "not held")
    }

    pub(crate) fn activity_bring_in(&self) -> &'static str {
        self.pick("接进来", "bring in")
    }

    pub(crate) fn activity_brought(&self) -> &'static str {
        self.pick("已接成这里的对话，历史保留", "Brought in as a conversation here, its history kept")
    }

    pub(crate) fn activity_copied(&self) -> &'static str {
        self.pick("复制", "Copied")
    }

    pub(crate) fn activity_side_how(&self) -> &'static str {
        self.pick("改动", "Change")
    }

    pub(crate) fn activity_side_lines(&self) -> &'static str {
        self.pick("行数", "Lines")
    }

    pub(crate) fn activity_side_last(&self) -> &'static str {
        self.pick("最近", "Last")
    }

    pub(crate) fn activity_side_files(&self) -> &'static str {
        self.pick("文件", "Files")
    }

    pub(crate) fn activity_side_deeds(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("相关命令 · 共 {count} 条"),
            Lang::En if count == 1 => "1 command".to_string(),
            Lang::En => format!("{count} commands"),
        }
    }

    pub(crate) fn activity_browse(&self) -> &'static str {
        self.pick("浏览文件", "Browse files")
    }

    pub(crate) fn activity_open_file(&self) -> &'static str {
        self.pick("按路径打开文件", "open a file by its path")
    }

    pub(crate) fn activity_path_hint(&self) -> &'static str {
        self.pick("那台电脑上的绝对路径", "An absolute path on that computer")
    }
}
