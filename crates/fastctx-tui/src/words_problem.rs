//! The words of `problem.rs`: failures the kernel is known to give, and an
//! assistance's allowance reached, as the graphical interface says them.

use crate::problem::{Allowance, Problem, Reached};
use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn problem(&self, problem: Problem) -> &'static str {
        match problem {
            Problem::Unanswered => self.pick("结果未知", "Not known whether it was done"),
            Problem::AlreadyGoing => self.pick("该消息正在发送", "This one is already being sent"),
            Problem::SentElsewhere => self.pick("草稿已在另一台设备上发出", "The draft was sent from another device"),
            Problem::ViewPending => {
                self.pick("等待中枢确认，请稍后再试", "Still waiting for the hub. Try again in a moment")
            }
            Problem::BusyNow => self.pick("正忙，稍后再试", "Busy right now. Try again in a moment"),
            Problem::AssistedOld => self.pick(
                "此协助对话创建于隔离之前，请新建对话",
                "This assisted conversation began before isolation. Start a new one",
            ),
            Problem::AssistedCommand => {
                self.pick("协助对话中不能使用此命令", "This command isn't available in an assisted conversation")
            }
            Problem::ClaudeVersionUnknown => {
                self.pick("无法识别该机器的 Claude Code 版本", "Can't tell which Claude Code this machine has")
            }
            Problem::AgentLogin => self.pick(
                "请在「智能体」里重新登录，再发送这条消息。",
                "Sign in again under Agents, then resend this message.",
            ),
            Problem::ClaudeMissing => {
                self.pick("该机器未安装 Claude Code", "This machine doesn't have Claude Code installed")
            }
            Problem::WorkbenchClosed => self.pick("此登录未打开工作台", "The workbench isn't open in this login"),
            Problem::CodexRate => self.pick(
                "这个型号暂无报价，请为有份额限制的协助选择其他型号。",
                "This model has no price. Choose a priced model for this limited grant.",
            ),
            Problem::CodexSubscription => self.pick(
                "需要在已更新的执行机上开启支持周额度的 ChatGPT 订阅工作台。",
                "Update the serving computer and open the workbench for a supported ChatGPT subscription.",
            ),
            Problem::CodexBudgetHub => self.pick(
                "请更新中枢和执行机，确认已连接后再设置 Codex 份额或共管。",
                "Update and connect the hub and serving computer to set Codex shares or managers.",
            ),
            Problem::CodexMissing => self.pick("该机器未安装 Codex", "This machine doesn't have Codex installed"),
            Problem::ForkIncomplete => self.pick(
                "分叉未完成，请从原对话重新分叉",
                "This fork didn't finish. Fork the original conversation again",
            ),
            Problem::ForkPreparing => self.pick("分叉准备中", "The fork is still being prepared"),
            Problem::NoRewind => self.pick(
                "此版本 Claude Code 不支持回退，可从本轮分叉",
                "This Claude Code can't rewind. Fork from this turn instead",
            ),
            Problem::WrongPassword => self.pick("账号或密码不正确", "Wrong account or password"),
            Problem::TooManyTries => self.pick("尝试次数过多，请稍后再试", "Too many attempts. Try again later"),
            Problem::Locked => {
                self.pick("该账号已被锁定，请联系管理员", "This account is locked. Contact the administrator")
            }
            Problem::NameTaken => self.pick("该名称已被使用", "That name is already in use"),
            Problem::FormerName => self.pick(
                "此为另一台机器的曾用名，仍指向该机器",
                "Another machine had that name and it still points there",
            ),
            Problem::RenameOlder => {
                self.pick("Fastctx 版本较旧，更新后才能改名", "Its Fastctx is older; update it to rename")
            }
            Problem::NotAllowed => self.pick("没有权限", "You don't have permission"),
            Problem::OlderDevices => self.pick(
                "网络中仍有设备使用旧版本，无法识别此名称",
                "Some devices in this network run an older version that can't read this name",
            ),
            Problem::AccountTaken => self.pick("该账号已存在", "That account already exists"),
            Problem::NoSelfRegistration => self.pick(
                "此中枢服务器未开放注册，请联系管理员",
                "This hub doesn't allow sign-up. Contact the administrator",
            ),
            // Codes are typed here, not scanned: an entry code, not a QR code.
            Problem::CodeUsed => self.pick("入网码已用完", "This code is used up"),
            Problem::CodeExpired => self.pick("入网码已过期", "This code has expired"),
            Problem::CodeRevoked => self.pick("入网码已作废", "This code was revoked"),
            Problem::CodeWrong => self.pick("入网码无效", "This code isn't valid"),
            Problem::OutputLimit => self.pick("Codex 的工具输出上限不足", "Codex's tool output limit is too low"),
            Problem::WeakPassword => self.pick("密码不符合要求", "The password doesn't meet the requirements"),
            Problem::Offline => self.pick("机器离线", "The machine is offline"),
            Problem::ServiceDown => self.pick("本机服务未运行", "The local service isn't running"),
            Problem::ServiceSwitching => {
                self.pick("本机服务正在切换，请稍后再试", "The local service is switching over. Try again in a moment")
            }
            Problem::LocalService => self.pick("本机服务无响应", "The local service didn't answer"),
            Problem::BadAddress => self.pick("中枢服务器地址有误", "That hub address isn't valid"),
            Problem::Unreachable => {
                self.pick("无法连接中枢服务器，请检查地址和网络", "Can't reach the hub. Check the address and network")
            }
        }
    }

    /// An assistance's allowance reached, until it has room again, at this
    /// computer's time.
    pub(crate) fn allowance_used(&self, reached: &Reached) -> String {
        let until = reached.until.to_zoned(jiff::tz::TimeZone::system());
        let clock = format!("{}:{:02}", until.hour(), until.minute());
        match (self.lang, &reached.kind) {
            (Lang::Zh, kind) => {
                let until = format!("{}月{}日 {clock}", until.month(), until.day());
                match kind {
                    Allowance::FiveHour(share) => format!("此登录的 5 小时额度已达 {share}%，协助暂停，{until} 后恢复"),
                    Allowance::Fable(amount) => {
                        format!("本周 Fable 额度（约 {amount}）已用完，其他型号仍可使用，{until} 后恢复")
                    }
                    Allowance::Daily(amount) => format!("今日协助额度（约 {amount}）已用完，{until} 后恢复"),
                    Allowance::Weekly(amount) => format!("本周协助额度（约 {amount}）已用完，{until} 后恢复"),
                }
            }
            (Lang::En, kind) => {
                let until = format!("{} {} {clock}", until.strftime("%b"), until.day());
                match kind {
                    Allowance::FiveHour(share) => {
                        format!("This login's 5-hour limit is {share}% used, so assisting pauses; it goes on {until}")
                    }
                    Allowance::Fable(amount) => format!(
                        "This week's Fable allowance (≈ {amount}) is used up; other models go on, and Fable comes back {until}"
                    ),
                    Allowance::Daily(amount) => {
                        format!("A day's assistance (≈ {amount}) is used up; it goes on {until}")
                    }
                    Allowance::Weekly(amount) => {
                        format!("This week's assistance (≈ {amount}) is used up; it goes on {until}")
                    }
                }
            }
        }
    }

    /// The machine's Claude Code is older than the oldest the World works
    /// with.
    pub(crate) fn claude_too_old(&self, oldest: &str) -> String {
        match self.lang {
            Lang::Zh => format!("该机器的 Claude Code 版本过旧，请升级到 {oldest} 或更高版本"),
            Lang::En => format!("This machine's Claude Code is too old. Update it to {oldest} or later"),
        }
    }

    /// Claude Code unloaded the World's plugin; the session starts again.
    pub(crate) fn plugin_unloaded(&self) -> &'static str {
        self.pick(
            "Claude Code 已卸载 Fastctx 插件，会话将重新打开",
            "Claude Code unloaded Fastctx's plugin; the session starts again",
        )
    }
}
