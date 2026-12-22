//! The words of whom a login assists, of the plan shown for it, and of
//! signing an Antigravity login in.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn assist_title(&self) -> &'static str {
        self.pick("协助", "Assists")
    }

    pub(crate) fn login_assist_count(&self, count: usize) -> String {
        match (self.lang, count) {
            (Lang::Zh, 0) => "未协助任何人".to_string(),
            (Lang::Zh, count) => format!("协助 {count} 人"),
            (Lang::En, 0) => "assists no one".to_string(),
            (Lang::En, 1) => "assists 1 account".to_string(),
            (Lang::En, count) => format!("assists {count} accounts"),
        }
    }

    pub(crate) fn assist_nobody(&self) -> &'static str {
        self.pick("此登录未协助任何人", "This login assists no one.")
    }

    pub(crate) fn assist_who(&self) -> &'static str {
        self.pick("用户", "Account")
    }

    pub(crate) fn assist_whom(&self) -> &'static str {
        self.pick("协助谁", "Whom to assist")
    }

    pub(crate) fn assist_who_wrong(&self) -> &'static str {
        self.pick("账号名无效", "That is not an account's name.")
    }

    pub(crate) fn assist_taken(&self) -> &'static str {
        self.pick("此登录已在协助该账号", "This login assists that account already.")
    }

    pub(crate) fn assist_role(&self) -> &'static str {
        self.pick("身份", "Role")
    }

    /// One assisted who sees their own share and no more.
    pub(crate) fn assist_role_share(&self) -> &'static str {
        self.pick("普通", "Plain")
    }

    /// One assisted who manages the login with its owner.
    pub(crate) fn assist_role_manage(&self) -> &'static str {
        self.pick("共管", "Manages")
    }

    pub(crate) fn assist_role_hint(&self) -> &'static str {
        self.pick(
            "普通：对方只看到本人的额度与份额。共管：对方看到整个号的额度与推算，并可调整各人的份额。",
            "Plain: they see their own share and what they used of it. Manages: they see the whole login's limits and set each account's share.",
        )
    }

    pub(crate) fn assist_share(&self) -> &'static str {
        self.pick("份额", "Share")
    }

    pub(crate) fn assist_share_hint(&self) -> &'static str {
        self.pick(
            "本周额度的百分比，1 至 100，其中 Fable 至多一半，随周额度变动；共管可留空，表示与号主共用全部额度",
            "A part of the week in percent, 1 to 100, Fable at most half of it. One who manages may be given none, and shares the whole week with its owner.",
        )
    }

    pub(crate) fn assist_share_needed(&self) -> &'static str {
        self.pick("请填写 1 至 100 的份额", "A share from 1 to 100 is needed.")
    }

    pub(crate) fn assist_share_wrong(&self) -> &'static str {
        self.pick("份额应为 1 至 100 的整数", "A share is a whole number from 1 to 100.")
    }

    pub(crate) fn assist_codex_unlimited(&self) -> &'static str {
        self.pick("此登录没有可分配的订阅周额度。", "No shareable weekly subscription allowance for this login.")
    }

    pub(crate) fn assist_codex_share(&self) -> &'static str {
        self.pick(
            "填 1 到 100 的整数，按本周推算分配。新增共管默认不限。",
            "Enter 1 to 100 percent of the weekly estimate. New managers start without a limit.",
        )
    }

    pub(crate) fn assist_codex_rates(&self) -> &'static str {
        self.pick("按标准 API 价折算，6.3 Astra ×1，其他型号 ×3。另计加速倍率，仅用于分配订阅额度。", "Standard API rates ×1 for 6.3 Astra, ×3 for other models. Speed factors apply. For subscription allocation only.")
    }

    pub(crate) fn assist_codex_mine(&self, share: u8, used: &str, max: &str) -> String {
        self.pick("我的份额", "My share").to_owned() + &format!("  {share}%   {used} / {max}")
    }

    pub(crate) fn assist_until(&self) -> &'static str {
        self.pick("期限", "Until")
    }

    pub(crate) fn assist_until_hint(&self) -> &'static str {
        self.pick(
            "留空为不限期；或填日期 2026-12-31（当日 18:00），或 2026-12-31 09:00，按本机时间",
            "Nothing is no end; or a day, 2026-12-31 (18:00 that day), or 2026-12-31 09:00, by this computer's clock.",
        )
    }

    pub(crate) fn assist_until_wrong(&self) -> &'static str {
        self.pick(
            "期限应为将来的日期，如 2026-12-31 或 2026-12-31 18:00",
            "The end is a day ahead, as 2026-12-31 or 2026-12-31 18:00.",
        )
    }

    pub(crate) fn assist_until_at(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("至 {at}"),
            Lang::En => format!("until {at}"),
        }
    }

    pub(crate) fn assist_no_end(&self) -> &'static str {
        self.pick("不限期", "no end")
    }

    pub(crate) fn assist_direct(&self) -> &'static str {
        self.pick("直连", "Direct links")
    }

    pub(crate) fn assist_direct_hint(&self) -> &'static str {
        self.pick(
            "不允许时，对方的机器与这台机器之间只经中枢往来，对方不会得知这台机器的地址。",
            "Off, their machines and this one talk through the hub alone, and they are not told where this machine is.",
        )
    }

    pub(crate) fn assist_not_direct(&self) -> &'static str {
        self.pick("不直连", "no direct link")
    }

    pub(crate) fn assist_warn(&self) -> &'static str {
        self.pick(
            "协助使用此登录的订阅额度。任务在登录所在的机器上运行，可随时查看与停止。",
            "An assistance spends this login's subscription. The work runs on the login's machine, where it can be seen and stopped at any time.",
        )
    }

    pub(crate) fn assist_add(&self) -> &'static str {
        self.pick("添加协助", "Add an assistance")
    }

    pub(crate) fn assist_add_go(&self) -> &'static str {
        self.pick("添加", "add")
    }

    pub(crate) fn assist_edit(&self, who: &str) -> String {
        match self.lang {
            Lang::Zh => format!("对 {who} 的协助"),
            Lang::En => format!("Assisting {who}"),
        }
    }

    pub(crate) fn assist_gone(&self) -> &'static str {
        self.pick("这份协助已不存在", "That assistance is no more.")
    }

    pub(crate) fn assist_none(&self) -> &'static str {
        self.pick("不限", "no limit")
    }

    pub(crate) fn assist_used(&self, percent: u32) -> String {
        match self.lang {
            Lang::Zh => format!("已用 {percent}%"),
            Lang::En => format!("{percent}% used"),
        }
    }

    pub(crate) fn assist_lines(&self) -> &'static str {
        self.pick("通用限制", "Lines for all")
    }

    pub(crate) fn assist_five(&self) -> &'static str {
        self.pick("5 小时额度", "Five-hour line")
    }

    pub(crate) fn assist_five_hint(&self) -> &'static str {
        self.pick(
            "此登录的 5 小时额度达到该比例时，暂停全部协助。",
            "Once the login's five-hour window is used this far, it assists no one until the window turns.",
        )
    }

    pub(crate) fn assist_turns(&self) -> &'static str {
        self.pick("并发轮数", "Turns at once")
    }

    pub(crate) fn assist_turns_auto(&self) -> &'static str {
        self.pick("自动", "automatic")
    }

    pub(crate) fn assist_fable_line(&self) -> &'static str {
        self.pick(
            "全号 Fable 用量达到本周周额度的 50% 后，至下次重置前无法使用 Fable（含号主），其他型号不受影响。",
            "Once Fable has used half of the login's week, no one uses Fable on it until the week resets, its owner included. Other models are not held.",
        )
    }

    pub(crate) fn assist_key_end(&self) -> &'static str {
        self.pick("收回", "end")
    }

    pub(crate) fn assist_no_grants(&self) -> &'static str {
        self.pick(
            "这里看不到这份协助的凭据，请稍后再试",
            "What this assistance was granted by is not told here yet; try again in a moment.",
        )
    }

    pub(crate) fn assist_end_title(&self, who: &str) -> String {
        match self.lang {
            Lang::Zh => format!("结束对 {who} 的协助"),
            Lang::En => format!("End assisting {who}"),
        }
    }

    pub(crate) fn assist_end_what(&self, who: &str) -> String {
        match self.lang {
            Lang::Zh => format!(
                "结束后 {who} 不能再用这个登录。{who} 借这个登录开过的会话，会从这台机器和中枢上删除，无法撤销。同事会话、和别人共用的会话会保留。"
            ),
            Lang::En => format!(
                "Once ended, {who} can no longer use this login. The conversations {who} opened with it are deleted from its machine and from the hub, and that is not undone. Colleagues' conversations and those shared with others are kept."
            ),
        }
    }

    pub(crate) fn assist_end_go(&self) -> &'static str {
        self.pick("结束并删除", "end and delete")
    }

    pub(crate) fn assist_hub_old(&self) -> &'static str {
        self.pick(
            "中枢的 Fastctx 版本较旧，暂不支持共管",
            "The hub's Fastctx is older and keeps no one managing a login with its owner.",
        )
    }

    // The plan shown for a login that names none.

    pub(crate) fn login_plan(&self) -> &'static str {
        self.pick("套餐", "Plan")
    }

    pub(crate) fn login_plan_none(&self) -> &'static str {
        self.pick("未设置", "Not set")
    }

    pub(crate) fn login_plan_token(&self) -> &'static str {
        self.pick("长期令牌不提供套餐", "a long-lived token names no plan")
    }

    pub(crate) fn login_plan_by_admin(&self) -> &'static str {
        self.pick("由管理员设置", "set by the administrator")
    }

    pub(crate) fn login_plan_admin(&self) -> &'static str {
        self.pick(
            "长期令牌不提供套餐，显示的套餐由网络的超级管理员设置",
            "A long-lived token names no plan; the one shown is set by the network's super administrator.",
        )
    }

    // Signing an Antigravity login in.

    pub(crate) fn sign_in_title(&self) -> &'static str {
        self.pick("Google 账号", "Google account")
    }

    pub(crate) fn sign_in_what(&self) -> &'static str {
        self.pick("登录或更换账号", "sign in, or change the account")
    }

    pub(crate) fn sign_in_asking(&self) -> &'static str {
        self.pick("正在取得登录链接…", "Asking for the sign-in link…")
    }

    pub(crate) fn sign_in_lead(&self) -> &'static str {
        self.pick(
            "在任一设备的浏览器中打开下面的链接，选择 Google 账号。页面随后显示授权码；将授权码，或该页面的网址，粘贴到下方。",
            "Open the link below in a browser on any device and choose a Google account. The page then shows a code; paste the code, or that page's address, below.",
        )
    }

    pub(crate) fn sign_in_code(&self) -> &'static str {
        self.pick("授权码或网址", "The code, or the address")
    }

    pub(crate) fn sign_in_hint(&self, minutes: u32) -> String {
        match self.lang {
            Lang::Zh => format!("链接 {minutes} 分钟内有效。授权码只交给登录所在机器上的登录程序，不予保存。"),
            Lang::En => format!(
                "The link holds for {minutes} minutes. The code goes to the sign-in on the login's machine alone and is not kept."
            ),
        }
    }

    pub(crate) fn sign_in_code_needed(&self) -> &'static str {
        self.pick(
            "请粘贴授权码，或登录后到达的页面网址",
            "Paste the code, or the address of the page the sign-in ended on.",
        )
    }

    pub(crate) fn sign_in_code_wrong(&self) -> &'static str {
        self.pick(
            "授权码或网址应为一行，且不超过 8192 个字节",
            "The code or the address is one line of at most 8192 bytes.",
        )
    }

    pub(crate) fn sign_in_finish(&self) -> &'static str {
        self.pick("完成登录", "finish signing in")
    }

    pub(crate) fn sign_in_finishing(&self) -> &'static str {
        self.pick("正在登录…", "Signing in…")
    }

    pub(crate) fn sign_in_copy(&self) -> &'static str {
        self.pick("复制链接", "copy the link")
    }

    pub(crate) fn sign_in_open(&self) -> &'static str {
        self.pick("在浏览器中打开", "open in the browser")
    }

    pub(crate) fn sign_in_opened(&self) -> &'static str {
        self.pick("已在浏览器中打开", "Opened in the browser")
    }

    pub(crate) fn sign_in_done(&self) -> &'static str {
        self.pick("已登录。", "Signed in.")
    }

    pub(crate) fn sign_in_not_done(&self) -> &'static str {
        self.pick("登录没有完成", "The sign-in did not finish.")
    }

    pub(crate) fn sign_in_no_link(&self) -> &'static str {
        self.pick("登录程序没有给出链接", "The sign-in gave no link.")
    }

    pub(crate) fn sign_in_again(&self) -> &'static str {
        self.pick("重新开始", "begin again")
    }
}
