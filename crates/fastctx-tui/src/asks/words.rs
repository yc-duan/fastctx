//! The words of what a host asks the user, as the graphical interface says
//! them.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn ask_waiting(&self) -> &'static str {
        self.pick("等待确认", "Needs your approval")
    }

    pub(crate) fn ask_command(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("请求在 {machine} 上运行命令"),
            Lang::En => format!("Run a command on {machine}"),
        }
    }

    pub(crate) fn ask_stdin(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("请求向 {machine} 上运行中的程序发送输入"),
            Lang::En => format!("Send input to a program on {machine}"),
        }
    }

    pub(crate) fn ask_network(&self, host: &str, protocol: &str) -> String {
        match (self.lang, protocol.is_empty()) {
            (Lang::Zh, true) => format!("请求连接 {host}"),
            (Lang::Zh, false) => format!("请求连接 {host}（{protocol}）"),
            (Lang::En, true) => format!("Connect to {host}"),
            (Lang::En, false) => format!("Connect to {host} ({protocol})"),
        }
    }

    pub(crate) fn ask_files(&self, count: usize) -> String {
        match (self.lang, count) {
            (Lang::Zh, 0) => "请求修改文件".to_string(),
            (Lang::Zh, count) => format!("请求修改 {count} 个文件"),
            (Lang::En, 0) => "Edit files".to_string(),
            (Lang::En, 1) => "Edit 1 file".to_string(),
            (Lang::En, count) => format!("Edit {count} files"),
        }
    }

    pub(crate) fn ask_grant_root(&self, root: &str) -> String {
        match self.lang {
            Lang::Zh => format!("并请求在本次对话中写入 {root}"),
            Lang::En => format!("and write to {root} for this conversation"),
        }
    }

    pub(crate) fn ask_tool(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("请求使用 {name}"),
            Lang::En => format!("Use {name}"),
        }
    }

    pub(crate) fn ask_plan(&self) -> &'static str {
        self.pick("计划待批准", "Plan ready for approval")
    }

    pub(crate) fn ask_form(&self, server: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{server} 请求填写表单"),
            Lang::En => format!("{server} requests a form"),
        }
    }

    pub(crate) fn ask_link(&self, server: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{server} 请求打开链接"),
            Lang::En => format!("{server} requests to open a link"),
        }
    }

    pub(crate) fn ask_cannot(&self, request: &str) -> String {
        match self.lang {
            Lang::Zh => format!("暂不支持的请求：{request}"),
            Lang::En => format!("Unsupported request: {request}"),
        }
    }

    pub(crate) fn ask_permissions(&self) -> &'static str {
        self.pick("请求更多权限（暂不支持）", "Requests more permissions (not supported)")
    }

    pub(crate) fn ask_verification(&self) -> &'static str {
        self.pick("请求身份验证（暂不支持）", "Requests verification (not supported)")
    }

    pub(crate) fn ask_accept(&self) -> &'static str {
        self.pick("允许", "Allow")
    }

    pub(crate) fn ask_accept_session(&self) -> &'static str {
        self.pick("本次对话都允许", "Allow for this conversation")
    }

    pub(crate) fn ask_accept_prefix(&self, prefix: &str) -> String {
        match self.lang {
            Lang::Zh => format!("始终允许 {prefix}"),
            Lang::En => format!("Always allow {prefix}"),
        }
    }

    pub(crate) fn ask_network_rule(&self, allow: bool, host: &str) -> String {
        match (self.lang, allow) {
            (Lang::Zh, true) => format!("始终允许连接 {host}"),
            (Lang::Zh, false) => format!("始终禁止连接 {host}"),
            (Lang::En, true) => format!("Always allow {host}"),
            (Lang::En, false) => format!("Always block {host}"),
        }
    }

    pub(crate) fn ask_decline(&self) -> &'static str {
        self.pick("拒绝，继续", "Deny and continue")
    }

    pub(crate) fn ask_cancel(&self) -> &'static str {
        self.pick("拒绝并停止", "Deny and stop")
    }

    pub(crate) fn ask_fill(&self) -> &'static str {
        self.pick("提交", "Submit")
    }

    pub(crate) fn ask_open_link(&self) -> &'static str {
        self.pick("在浏览器中打开并继续", "Open in the browser and go on")
    }

    /// The link was opened elsewhere, as on the computer the user sits at
    /// while this interface runs on another.
    pub(crate) fn ask_opened_elsewhere(&self) -> &'static str {
        self.pick("已在别处打开，继续", "Opened elsewhere: go on")
    }

    pub(crate) fn ask_copy_link(&self) -> &'static str {
        self.pick("复制链接", "Copy the link")
    }

    pub(crate) fn ask_refuse(&self) -> &'static str {
        self.pick("拒绝", "Decline")
    }

    pub(crate) fn ask_dismiss(&self) -> &'static str {
        self.pick("忽略", "Ignore")
    }

    pub(crate) fn ask_required_of(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("必填：{name}"),
            Lang::En => format!("Required: {name}"),
        }
    }

    pub(crate) fn ask_not_number(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{name} 要填一个数"),
            Lang::En => format!("{name} takes a number"),
        }
    }

    pub(crate) fn ask_form_unreadable(&self) -> &'static str {
        self.pick("无法显示此表单", "This form cannot be displayed")
    }

    pub(crate) fn ask_sending(&self) -> &'static str {
        self.pick("提交中…", "Submitting…")
    }

    pub(crate) fn ask_failed(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("提交失败：{why}"),
            Lang::En => format!("Could not submit: {why}"),
        }
    }

    pub(crate) fn ask_plan_go(&self) -> &'static str {
        self.pick("批准并执行", "Approve and run")
    }

    pub(crate) fn ask_plan_go_with(&self, kept: &str) -> String {
        match self.lang {
            Lang::Zh => format!("批准，{kept}"),
            Lang::En => format!("Approve, {kept}"),
        }
    }

    pub(crate) fn ask_plan_keep(&self) -> &'static str {
        self.pick("继续规划", "Keep planning")
    }

    pub(crate) fn ask_plan_note(&self) -> &'static str {
        self.pick("修改意见", "Changes to the plan")
    }

    pub(crate) fn ask_plan_note_hint(&self) -> &'static str {
        self.pick("可不写", "May be left empty")
    }

    pub(crate) fn ask_plan_read(&self) -> &'static str {
        self.pick("阅读计划全文", "Read the whole plan")
    }

    pub(crate) fn ask_rule(&self, behavior: &str, rules: &str, place: &str) -> String {
        let does = match (self.lang, behavior) {
            (Lang::Zh, "allow") => "始终允许",
            (Lang::Zh, "deny") => "始终禁止",
            (Lang::Zh, _) => "始终询问",
            (Lang::En, "allow") => "Always allow",
            (Lang::En, "deny") => "Always block",
            (Lang::En, _) => "Always ask for",
        };
        match self.lang {
            Lang::Zh => format!("{does} {rules}（{place}）"),
            Lang::En => format!("{does} {rules} ({place})"),
        }
    }

    pub(crate) fn ask_unrule(&self, rules: &str, place: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除规则 {rules}（{place}）"),
            Lang::En => format!("Remove rule {rules} ({place})"),
        }
    }

    pub(crate) fn ask_mode(&self, mode: &str, place: &str) -> String {
        match self.lang {
            Lang::Zh => format!("切换到 {mode} 模式（{place}）"),
            Lang::En => format!("Switch to {mode} mode ({place})"),
        }
    }

    pub(crate) fn ask_directories(&self, add: bool, directories: &str, place: &str) -> String {
        match (self.lang, add) {
            (Lang::Zh, true) => format!("允许访问 {directories}（{place}）"),
            (Lang::Zh, false) => format!("取消访问 {directories}（{place}）"),
            (Lang::En, true) => format!("Allow access to {directories} ({place})"),
            (Lang::En, false) => format!("Remove access to {directories} ({place})"),
        }
    }

    /// Where a permission Claude proposes would be kept; none for a place
    /// this interface has no name for.
    pub(crate) fn ask_kept(&self, destination: &str) -> Option<&'static str> {
        Some(match destination {
            "session" => self.pick("本次对话", "this conversation"),
            "localSettings" => self.pick("项目本地设置", "local project settings"),
            "projectSettings" => self.pick("项目设置", "project settings"),
            "userSettings" => self.pick("用户设置", "user settings"),
            "cliArg" => self.pick("本次启动", "this launch"),
            _ => return None,
        })
    }

    pub(crate) fn ask_gone(&self) -> &'static str {
        self.pick("已在别处处理", "Handled elsewhere")
    }

    pub(crate) fn ask_settled_accept(&self) -> &'static str {
        self.pick("已允许", "Allowed")
    }

    pub(crate) fn ask_settled_session(&self) -> &'static str {
        self.pick("本次对话已允许", "Allowed for this conversation")
    }

    pub(crate) fn ask_settled_rule(&self) -> &'static str {
        self.pick("已添加规则", "Rule added")
    }

    pub(crate) fn ask_settled_decline(&self) -> &'static str {
        self.pick("已拒绝", "Denied")
    }

    pub(crate) fn ask_settled_cancel(&self) -> &'static str {
        self.pick("已拒绝并停止", "Denied and stopped")
    }

    pub(crate) fn ask_settled_submitted(&self) -> &'static str {
        self.pick("已提交", "Submitted")
    }

    pub(crate) fn ask_settled_refused(&self) -> &'static str {
        self.pick("已拒绝", "Declined")
    }

    pub(crate) fn ask_settled_dismissed(&self) -> &'static str {
        self.pick("已忽略", "Ignored")
    }

    pub(crate) fn ask_settled_opened(&self) -> &'static str {
        self.pick("已打开链接", "Link opened")
    }

    pub(crate) fn ask_settled_plan_go(&self) -> &'static str {
        self.pick("已批准", "Approved")
    }

    /// Beside a request shown over the place to type: how it is answered.
    pub(crate) fn ask_key_answer(&self) -> &'static str {
        self.pick("回答", "answer")
    }

    /// How many more requests wait behind the one shown.
    pub(crate) fn ask_more(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("另有 {count} 个请求"),
            Lang::En => format!("{count} more waiting"),
        }
    }
}
