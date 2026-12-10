//! The words of a login's pauses, and of what Claude's safety classifier
//! left on it.

use fastctx_types::risk::ArchiveShort;

use crate::words::{Lang, Words};

/// What stands between a name and the Chinese words after it: a space, but
/// none after a full-width bracket.
fn gap(name: &str) -> &'static str {
    if name.ends_with('）') { "" } else { " " }
}

impl Words {
    pub(crate) fn risk_title(&self) -> &'static str {
        self.pick("风控", "Pauses")
    }

    /// The machine's own use of a login, by whoever uses the machine.
    pub(crate) fn risk_here(&self) -> &'static str {
        self.pick("本机直接使用", "the computer's own use")
    }

    /// An account that is one of this computer's.
    pub(crate) fn risk_me(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{account}（我）"),
            Lang::En => format!("{account} (me)"),
        }
    }

    pub(crate) fn risk_by_holder(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("由 {account} 暂停"),
            Lang::En => format!("paused by {account}"),
        }
    }

    pub(crate) fn risk_by_event(&self) -> &'static str {
        self.pick("安全分类器触发", "Claude's safety classifier")
    }

    pub(crate) fn risk_paused_mark(&self) -> &'static str {
        self.pick("已暂停", "paused")
    }

    pub(crate) fn risk_paused_already(&self) -> &'static str {
        self.pick("已暂停", "already paused")
    }

    /// Why a pause stands, to the one it holds.
    pub(crate) fn risk_paused_said(&self, by_checks: bool, at: &str) -> String {
        match (self.lang, by_checks) {
            (Lang::Zh, true) => format!("已暂停：因触发 Claude 的安全分类器，于 {at} 暂停，待机器持有者解除"),
            (Lang::Zh, false) => format!("已暂停：由机器持有者于 {at} 暂停，待其解除"),
            (Lang::En, true) => format!(
                "Paused {at}: Claude's safety classifier was triggered. A holder of the machine lets the pause go."
            ),
            (Lang::En, false) => format!("Paused {at} by a holder of the machine, who lets the pause go."),
        }
    }

    pub(crate) fn risk_auto(&self) -> &'static str {
        self.pick("风控自动暂停", "Pause automatically")
    }

    pub(crate) fn risk_auto_on_about(&self) -> &'static str {
        self.pick(
            "触发 Claude 的安全分类器时，自动暂停该账号在此登录上的使用，并封存触发的对话",
            "When Claude's safety classifier is triggered, the account's use of this login is paused and the conversation that triggered it is sealed.",
        )
    }

    pub(crate) fn risk_auto_off_about(&self) -> &'static str {
        self.pick(
            "已关闭：触发 Claude 的安全分类器时，不自动暂停账号，不封存对话",
            "Off: when Claude's safety classifier is triggered, no account is paused and no conversation is sealed.",
        )
    }

    pub(crate) fn risk_auto_off_title(&self) -> &'static str {
        self.pick("关闭风控自动暂停", "Turn automatic pausing off")
    }

    pub(crate) fn risk_auto_off_what(&self) -> &'static str {
        self.pick(
            "关闭后，此登录上触发 Claude 的安全分类器时，不再自动暂停账号，也不封存对话；已有的暂停与封存不受影响，仍可在本页手动暂停。",
            "Once off, triggering Claude's safety classifier on this login no longer pauses an account or seals a conversation. Pauses and seals that stand are not changed, and a use can still be paused by hand on this page.",
        )
    }

    pub(crate) fn risk_turn_off(&self) -> &'static str {
        self.pick("关闭", "turn off")
    }

    pub(crate) fn risk_paused(&self) -> &'static str {
        self.pick("暂停中", "Paused now")
    }

    pub(crate) fn risk_none_paused(&self) -> &'static str {
        self.pick("没有暂停中的使用", "No use of this login is paused.")
    }

    pub(crate) fn risk_key_pause(&self) -> &'static str {
        self.pick("暂停使用", "pause a use")
    }

    pub(crate) fn risk_pause_whose(&self) -> &'static str {
        self.pick("暂停谁的使用", "Whose use to pause")
    }

    pub(crate) fn risk_pause_title(&self) -> &'static str {
        self.pick("暂停使用", "Pause this use")
    }

    /// What pausing a use does; `who` is none for the machine's own use.
    pub(crate) fn risk_pause_what(&self, who: Option<&str>) -> String {
        match (self.lang, who) {
            (Lang::Zh, Some(who)) => format!(
                "{who}{}在此登录上的对话将停止向模型发出请求，进行中的轮次随即停止；消息保留至解除暂停。",
                gap(who)
            ),
            (Lang::Zh, None) => {
                "在这台机器上直接启动、不属于任何账号的对话，将停止经此登录向模型发出请求，进行中的轮次随即停止；消息保留至解除暂停。"
                    .to_string()
            }
            (Lang::En, Some(who)) => format!(
                "Conversations of {who} on this login stop sending requests to the model, and turns under way stop at once. Messages are kept until the pause is let go."
            ),
            (Lang::En, None) => "Conversations started on this machine itself, for no account, stop sending requests to the model through this login, and turns under way stop at once. Messages are kept until the pause is let go."
                .to_string(),
        }
    }

    pub(crate) fn risk_let_go(&self) -> &'static str {
        self.pick("解除", "let go")
    }

    pub(crate) fn risk_let_go_title(&self) -> &'static str {
        self.pick("解除暂停", "Let the pause go")
    }

    /// What letting a pause go does; `who` is none for the machine's own
    /// use.
    pub(crate) fn risk_let_go_what(&self, who: Option<&str>) -> String {
        match (self.lang, who) {
            (Lang::Zh, Some(who)) => {
                format!("{who}{}在此登录上的使用将恢复，保留的消息随后发送；已封存的对话保持封存。", gap(who))
            }
            (Lang::Zh, None) => {
                "在这台机器上直接启动的对话恢复使用此登录，保留的消息随后发送；已封存的对话保持封存。".to_string()
            }
            (Lang::En, Some(who)) => format!(
                "The use of this login by {who} resumes, and the messages kept are then sent. Sealed conversations stay sealed."
            ),
            (Lang::En, None) => "Conversations started on this machine itself use this login again, and the messages kept are then sent. Sealed conversations stay sealed."
                .to_string(),
        }
    }

    pub(crate) fn risk_events(&self) -> &'static str {
        self.pick("安全分类器的暂停事件", "Pauses set by Claude's safety classifier")
    }

    pub(crate) fn risk_no_events(&self) -> &'static str {
        self.pick("暂无暂停事件", "None so far.")
    }

    pub(crate) fn risk_stands(&self) -> &'static str {
        self.pick("暂停中", "stands")
    }

    pub(crate) fn risk_let_go_at(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{at} 解除"),
            Lang::En => format!("let go {at}"),
        }
    }

    pub(crate) fn risk_sealed_count(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("封存 {count} 段对话"),
            Lang::En if count == 1 => "1 conversation sealed".to_string(),
            Lang::En => format!("{count} conversations sealed"),
        }
    }

    pub(crate) fn risk_sealed_gone(&self) -> &'static str {
        self.pick("原对话已删除", "original deleted")
    }

    pub(crate) fn risk_key_archive(&self) -> &'static str {
        self.pick("查看留档", "read the archive")
    }

    pub(crate) fn risk_archive_short(&self) -> &'static str {
        self.pick("留档制作中", "archive being made")
    }

    pub(crate) fn risk_archive_making(&self) -> &'static str {
        self.pick("留档制作中，完成后可查看", "The archive is being made; it can be read once it is ready.")
    }

    pub(crate) fn risk_sealed_at(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("封存于 {at}"),
            Lang::En => format!("sealed {at}"),
        }
    }

    pub(crate) fn risk_archive_being_made(&self) -> &'static str {
        self.pick(
            "留档正在生成，生成后将在此处显示。",
            "The archive is being made. It will be shown here once it is ready.",
        )
    }

    /// What is shown of an archive: the turns about the event, and how many
    /// turns were left out before and after.
    pub(crate) fn risk_shown(&self, earlier: u32, later: u32) -> String {
        match self.lang {
            Lang::Zh => {
                let mut left = Vec::new();
                if earlier > 0 {
                    left.push(format!("之前省略 {earlier} 轮"));
                }
                if later > 0 {
                    left.push(format!("之后省略 {later} 轮"));
                }
                let left = if left.is_empty() { String::new() } else { format!("（{}）", left.join("，")) };
                format!("显示触发所在的一轮及其前后若干轮{left}，附件以占位符显示。")
            }
            Lang::En => {
                let mut left = Vec::new();
                if earlier > 0 {
                    left.push(format!("{earlier} earlier"));
                }
                if later > 0 {
                    left.push(format!("{later} later"));
                }
                let left =
                    if left.is_empty() { String::new() } else { format!(" ({} turns omitted)", left.join(" and ")) };
                format!(
                    "Showing the turn that triggered it and the turns around it{left}. Attachments are shown as placeholders."
                )
            }
        }
    }

    pub(crate) fn risk_not_found(&self) -> &'static str {
        self.pick(
            "留档中未找到触发记录，因此不显示内容。",
            "The triggering record was not found in the archive, so nothing is shown.",
        )
    }

    pub(crate) fn risk_cut(&self) -> &'static str {
        self.pick(
            "触发所在的一轮超出单次读取的上限，仅显示触发记录附近的部分。",
            "The turn that triggered it exceeds what one reading carries; only the part around the triggering record is shown.",
        )
    }

    /// Why an archive does not hold every record whole, each said once.
    pub(crate) fn risk_short(&self, short: &ArchiveShort) -> String {
        let some = |missing: u32, of: u32| of > 0 && missing < of;
        match (self.lang, short) {
            (Lang::Zh, ArchiveShort::Making) => "留档尚在生成".to_string(),
            (Lang::Zh, ArchiveShort::Deleting) => "封存时原件正在删除，留档只含删除后剩下的部分".to_string(),
            (Lang::Zh, ArchiveShort::Link { path }) => format!("{path} 是链接，未跟随"),
            (Lang::Zh, ArchiveShort::NoEvidence { missing, of }) if some(*missing, *of) => {
                format!("触发记录中有 {missing} 条（共 {of} 条）未在复制的记录中找到")
            }
            (Lang::Zh, ArchiveShort::NoEvidence { .. }) => "复制的记录中未找到触发记录".to_string(),
            (Lang::Zh, ArchiveShort::NoLogin) => "未找到这段对话所用的登录".to_string(),
            (Lang::Zh, ArchiveShort::Unread { path }) => format!("{path} 无法读取"),
            (Lang::Zh, ArchiveShort::Gone { path }) => format!("会话 {path} 的记录已不存在"),
            (Lang::Zh, ArchiveShort::NoSessions) => "未找到这段对话的会话记录".to_string(),
            (Lang::Zh, ArchiveShort::NotHeld { path }) => format!("触发记录所在的 {path} 不在留档中"),
            (Lang::Zh, ArchiveShort::Altered { path }) => format!("{path} 与生成留档时的内容不一致"),
            (Lang::En, ArchiveShort::Making) => "it is still being made".to_string(),
            (Lang::En, ArchiveShort::Deleting) => {
                "its originals were being deleted when it was sealed, so it holds only what remained".to_string()
            }
            (Lang::En, ArchiveShort::Link { path }) => format!("{path} is a link and was not followed"),
            (Lang::En, ArchiveShort::NoEvidence { missing, of }) if some(*missing, *of) => {
                format!("{missing} of the {of} triggering records were not found in what was copied")
            }
            (Lang::En, ArchiveShort::NoEvidence { .. }) => {
                "the triggering record was not found in what was copied".to_string()
            }
            (Lang::En, ArchiveShort::NoLogin) => "the login it worked in was not found".to_string(),
            (Lang::En, ArchiveShort::Unread { path }) => format!("{path} could not be read"),
            (Lang::En, ArchiveShort::Gone { path }) => format!("the record of session {path} no longer exists"),
            (Lang::En, ArchiveShort::NoSessions) => "no session records of the conversation were found".to_string(),
            (Lang::En, ArchiveShort::NotHeld { path }) => {
                format!("{path}, which holds the triggering record, is not in the archive")
            }
            (Lang::En, ArchiveShort::Altered { path }) => format!("{path} no longer matches what was archived"),
        }
    }

    pub(crate) fn risk_short_all(&self, reasons: &[String]) -> String {
        match self.lang {
            Lang::Zh => format!("留档不完整：{}。", reasons.join("；")),
            Lang::En => format!("The archive is incomplete: {}.", reasons.join("; ")),
        }
    }

    // A login's lines for its pauses.

    pub(crate) fn login_risk_count(&self, paused: usize) -> String {
        match (self.lang, paused) {
            (Lang::Zh, 0) => "无暂停".to_string(),
            (Lang::Zh, paused) => format!("{paused} 个暂停中"),
            (Lang::En, 0) => "none paused".to_string(),
            (Lang::En, paused) => format!("{paused} paused"),
        }
    }

    pub(crate) fn login_risk_auto_off(&self) -> &'static str {
        self.pick("自动暂停已关闭", "automatic pausing is off")
    }
}
