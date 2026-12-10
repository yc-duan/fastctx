//! The words of the Me place: the accounts this computer is logged in to on
//! each network, what came into them, what they give, and joining or
//! making a network. They follow the graphical interface's
//! (`gui/src/app/me-words.ts`).

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn me(&self) -> &'static str {
        self.pick("我", "Me")
    }

    pub(crate) fn me_level(&self, level: &fastctx_types::accounts::Level) -> &'static str {
        match level {
            fastctx_types::accounts::Level::Super => self.pick("管理员", "administrator"),
            fastctx_types::accounts::Level::Member => self.pick("成员", "member"),
            fastctx_types::accounts::Level::Visitor => self.pick("访客", "visitor"),
        }
    }

    pub(crate) fn me_super_note(&self, admin: &str) -> String {
        match self.lang {
            Lang::Zh => format!("管理员 {admin} 可访问你的所有机器"),
            Lang::En => format!("Administrator {admin} can access all your machines"),
        }
    }

    pub(crate) fn me_visitor_note(&self) -> &'static str {
        self.pick(
            "你的机器仅归本人所有：管理员只能看到机器列表",
            "Your machines are yours alone: the administrator only sees which there are",
        )
    }

    pub(crate) fn me_linked(&self, link: &fastctx_types::world::LinkState) -> &'static str {
        use fastctx_types::world::LinkState;
        match link {
            LinkState::Online { .. } => self.pick("已连接", "Connected"),
            LinkState::Stopped { .. } => self.pick("已被移出网络", "Taken off the network"),
            _ => self.pick("正在连接", "Connecting"),
        }
    }

    pub(crate) fn me_account(&self) -> &'static str {
        self.pick("账号", "Account")
    }

    pub(crate) fn me_opened(&self) -> &'static str {
        self.pick("开户", "Opened")
    }

    pub(crate) fn me_addresses(&self) -> &'static str {
        self.pick("中枢地址", "Hub at")
    }

    pub(crate) fn me_registered(&self) -> &'static str {
        self.pick("本机登记在此账号下", "This computer is registered under it")
    }

    pub(crate) fn me_promotion(&self, admin: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{admin} 申请将你设为成员"),
            Lang::En => format!("{admin} would make you a member"),
        }
    }

    pub(crate) fn me_promotion_what(&self) -> &'static str {
        self.pick(
            "设为成员后，管理员可使用你的全部机器。",
            "As a member, the administrator can use every machine of yours.",
        )
    }

    pub(crate) fn me_accept(&self) -> &'static str {
        self.pick("同意", "Agree")
    }

    pub(crate) fn me_decline(&self) -> &'static str {
        self.pick("不同意", "Decline")
    }

    pub(crate) fn me_accepted(&self) -> &'static str {
        self.pick("已成为成员", "You are a member now")
    }

    pub(crate) fn me_declined(&self) -> &'static str {
        self.pick("仍为访客", "You stay a visitor")
    }

    pub(crate) fn me_arrivals(&self) -> &'static str {
        self.pick("新登记", "Came in")
    }

    pub(crate) fn me_arrived(&self, kind: &str, name: &str, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{at}　新{kind} {name}"),
            Lang::En => format!("{at}  new {kind} {name}"),
        }
    }

    pub(crate) fn me_arrived_by_code(&self, name: &str, count: usize, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{at}　「{name}」加入了 {count} 台受管机器"),
            Lang::En if count == 1 => format!("{at}  1 managed machine came in by “{name}”"),
            Lang::En => format!("{at}  {count} managed machines came in by “{name}”"),
        }
    }

    pub(crate) fn me_some_code(&self) -> &'static str {
        self.pick("一个入网码", "a code")
    }

    pub(crate) fn me_kind(&self, kind: &fastctx_types::accounts::MemberKind) -> &'static str {
        use fastctx_types::accounts::MemberKind;
        match kind {
            MemberKind::Computer => self.pick("电脑", "computer"),
            MemberKind::Phone => self.pick("手机", "phone"),
            MemberKind::Web => self.pick("网页 AI", "web AI"),
        }
    }

    pub(crate) fn me_is_me(&self) -> &'static str {
        self.pick("本人", "It is me")
    }

    pub(crate) fn me_not_me(&self) -> &'static str {
        self.pick("非本人", "It is not me")
    }

    pub(crate) fn me_not_me_what(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除后，{name} 将无法再使用此账号。"),
            Lang::En => format!("Once removed, {name} cannot use this account any more."),
        }
    }

    pub(crate) fn me_not_me_code_title(&self, name: &str, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("作废「{name}」并移除这 {count} 台？"),
            Lang::En => format!("Revoke “{name}” and remove these {count}?"),
        }
    }

    pub(crate) fn me_not_me_code_what(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => {
                format!("入网码泄露后，他人可将陌生机器加入为你的受管机器。作废后无法再加入，这 {count} 台随之移除。")
            }
            Lang::En => format!(
                "A leaked code lets anyone make a strange machine yours. Once revoked no new one comes in, and these {count} are removed."
            ),
        }
    }

    pub(crate) fn me_not_me_code_go(&self) -> &'static str {
        self.pick("作废并移除", "Revoke and remove")
    }

    pub(crate) fn me_remove_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除 {name}？"),
            Lang::En => format!("Remove {name}?"),
        }
    }

    pub(crate) fn me_remove_go(&self) -> &'static str {
        self.pick("移除", "Remove")
    }

    pub(crate) fn me_devices(&self) -> &'static str {
        self.pick("设备", "Devices")
    }

    pub(crate) fn me_online(&self) -> &'static str {
        self.pick("在线", "online")
    }

    pub(crate) fn me_last_seen(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{at} 在线"),
            Lang::En => format!("online {at}"),
        }
    }

    pub(crate) fn me_never_seen(&self) -> &'static str {
        self.pick("从未连接", "never connected")
    }

    pub(crate) fn me_remove_device_what(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{name} 将退出此账号。"),
            Lang::En => format!("{name} leaves this account."),
        }
    }

    pub(crate) fn me_given(&self) -> &'static str {
        self.pick("已授予的使用权", "Given")
    }

    pub(crate) fn me_shared_to(&self, to: &str, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("共享给 {to}　{machine}"),
            Lang::En => format!("Shared with {to}  {machine}"),
        }
    }

    pub(crate) fn me_assisting(&self, to: &str, machine: &str, agent: &str) -> String {
        match self.lang {
            Lang::Zh => format!("协助 {to}　{machine} · {agent}"),
            Lang::En => format!("Assisting {to}  {machine} · {agent}"),
        }
    }

    pub(crate) fn me_take_back(&self, to: &str, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("收回 {to} 对 {machine} 的使用"),
            Lang::En => format!("Take {machine} back from {to}"),
        }
    }

    pub(crate) fn me_took_back(&self, to: &str, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已收回 {to} 对 {machine} 的使用"),
            Lang::En => format!("{machine} taken back from {to}"),
        }
    }

    pub(crate) fn me_assist_on_machine(&self) -> &'static str {
        self.pick("在机器页管理这份协助", "Manage it on the machine's page")
    }

    pub(crate) fn me_reaching(&self) -> &'static str {
        self.pick("可访问你机器的智能体", "Agents that reach your machines")
    }

    pub(crate) fn me_reaching_what(&self) -> &'static str {
        self.pick(
            "使用过他人机器上的智能体后，这些智能体可访问你的机器",
            "Having used an agent on another's machine, its agents may reach your machines",
        )
    }

    pub(crate) fn me_reaching_line(&self, machine: &str, since: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{machine} 的智能体　{since} 起"),
            Lang::En => format!("Agents on {machine}  since {since}"),
        }
    }

    pub(crate) fn me_stop_reaching_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("撤销 {machine} 的访问？"),
            Lang::En => format!("Revoke {machine}'s access?"),
        }
    }

    pub(crate) fn me_stop_reaching_what(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{machine} 上的智能体将无法再访问你的机器；再次使用时重新获得访问。"),
            Lang::En => format!("Agents on {machine} no longer reach your machines; using one again grants it anew."),
        }
    }

    pub(crate) fn me_stop_reaching_go(&self) -> &'static str {
        self.pick("撤销", "Revoke")
    }

    pub(crate) fn me_codes(&self) -> &'static str {
        self.pick("入网码", "Codes")
    }

    pub(crate) fn me_codes_said(&self, count: usize) -> String {
        match (self.lang, count) {
            (Lang::Zh, 0) => "添加设备".into(),
            (Lang::Zh, count) => format!("{count} 个可用 · 添加设备"),
            (Lang::En, 0) => "Add a device".into(),
            (Lang::En, count) => format!("{count} in use · Add a device"),
        }
    }

    pub(crate) fn me_admin(&self) -> &'static str {
        self.pick("网络管理", "The network")
    }

    pub(crate) fn me_admin_said(&self, accounts: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{accounts} 个账号 · 成员与设置"),
            Lang::En => format!("{accounts} accounts · members and settings"),
        }
    }

    pub(crate) fn me_change_password(&self) -> &'static str {
        self.pick("修改密码", "Change password")
    }

    pub(crate) fn me_password_what(&self) -> &'static str {
        self.pick("已登录的设备不受影响", "Devices logged in stay so")
    }

    pub(crate) fn me_password(&self) -> &'static str {
        self.pick("新密码", "New password")
    }

    pub(crate) fn me_password_again(&self) -> &'static str {
        self.pick("确认新密码", "Again")
    }

    pub(crate) fn me_passwords_differ(&self) -> &'static str {
        self.pick("两次输入的密码不一致", "The two passwords differ")
    }

    pub(crate) fn me_password_done(&self) -> &'static str {
        self.pick("密码已修改", "Password changed")
    }

    /// Why a new password will not do, as the hub's rule says it.
    pub(crate) fn me_password_problem(&self, problem: &fastctx_types::password::Problem) -> &'static str {
        use fastctx_types::password::Problem;
        match problem {
            Problem::Short => self.pick("至少 8 位", "At least 8 characters"),
            Problem::OneKind => self.pick("需包含字母、数字、符号中的两种", "Two of letters, digits and symbols"),
            Problem::Name => self.pick("不能包含账号名", "Must not contain the account's name"),
            Problem::Common => self.pick("这个密码太常见", "Too common a password"),
        }
    }

    pub(crate) fn me_leave(&self) -> &'static str {
        self.pick("离开网络", "Leave the network")
    }

    pub(crate) fn me_leave_title(&self, network: &str) -> String {
        match self.lang {
            Lang::Zh => format!("离开 {network}？"),
            Lang::En => format!("Leave {network}?"),
        }
    }

    pub(crate) fn me_leave_what(&self, network: &str, registered: bool) -> String {
        match (self.lang, registered) {
            (Lang::Zh, true) => format!(
                "本机将退出 {network} 的账号，不再属于该网络，共享与协助随之结束，该网络同步到本机的数据将被清除。可随时重新加入，数据会重新同步。"
            ),
            (Lang::Zh, false) => format!("本机将退出 {network} 的账号，该网络同步到本机的数据将被清除。"),
            (Lang::En, true) => format!(
                "This computer leaves its accounts on {network} and the network itself: shares and assistance end, and what the network synced here is cleared. It may join again, and it syncs again then."
            ),
            (Lang::En, false) => {
                format!("This computer leaves the account on {network}; what the network synced here is cleared.")
            }
        }
    }

    pub(crate) fn me_leave_go(&self) -> &'static str {
        self.pick("离开", "Leave")
    }

    pub(crate) fn me_logout(&self) -> &'static str {
        self.pick("退出登录", "Log out")
    }

    pub(crate) fn me_logout_title(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("退出 {account}？"),
            Lang::En => format!("Log out of {account}?"),
        }
    }

    pub(crate) fn me_logout_what(&self, network: &str) -> String {
        match self.lang {
            Lang::Zh => format!("本机将退出 {network} 上的这个账号，它同步到本机的数据将被清除。"),
            Lang::En => format!("This computer logs out of this account on {network}; what it synced here is cleared."),
        }
    }

    pub(crate) fn me_logout_go(&self) -> &'static str {
        self.pick("退出", "Log out")
    }

    pub(crate) fn me_dissolved(&self, hub: &str, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{at}　网络 {hub} 已被其管理员解散，本机已离开"),
            Lang::En => format!("{at}  the network {hub} was dissolved by its administrator; this computer left it"),
        }
    }

    pub(crate) fn me_seen(&self) -> &'static str {
        self.pick("知道了", "Understood")
    }

    pub(crate) fn me_none(&self) -> &'static str {
        self.pick(
            "未加入网络：本机可单独使用，之后可随时加入或新建网络",
            "In no network: this computer works on its own, and may join or make one any time",
        )
    }

    pub(crate) fn me_join_title(&self) -> &'static str {
        self.pick("加入", "Join")
    }

    pub(crate) fn me_join(&self) -> &'static str {
        self.pick("用密码加入网络…", "Join with a password…")
    }

    pub(crate) fn me_join_token(&self) -> &'static str {
        self.pick("用入网码加入…", "Join with a code…")
    }

    pub(crate) fn me_found(&self) -> &'static str {
        self.pick("在本机新建网络…", "Make a network here…")
    }

    pub(crate) fn me_key_change(&self) -> &'static str {
        self.pick("操作", "Act")
    }
}
