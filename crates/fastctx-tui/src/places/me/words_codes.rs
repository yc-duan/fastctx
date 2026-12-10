//! The words of a network's codes and of adding a device to an account.
//! They follow the graphical interface's (`gui/src/app/account-words.ts`,
//! `code-rows.ts`).

use fastctx_types::accounts::{TokenSeen, TokenWay};

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn codes_add(&self) -> &'static str {
        self.pick("添加设备", "Add a device")
    }

    pub(crate) fn codes_kind_computer(&self) -> &'static str {
        self.pick("电脑", "Computer")
    }

    pub(crate) fn codes_kind_phone(&self) -> &'static str {
        self.pick("手机", "Phone")
    }

    pub(crate) fn codes_kind_line(&self) -> &'static str {
        self.pick("Linux 主机", "Linux host")
    }

    pub(crate) fn codes_kind_managed(&self) -> &'static str {
        self.pick("受管机器", "Managed")
    }

    pub(crate) fn codes_steps_computer(&self) -> &'static str {
        self.pick(
            "在该电脑上安装并打开 Fastctx，选「加入网络」，填写下面的地址与账号，输入密码；或在它的终端里运行 fastctx login。",
            "Install Fastctx on that computer and open it, choose Join a network, and enter the address and account below with the password; or run fastctx login in its terminal.",
        )
    }

    pub(crate) fn codes_steps_phone(&self) -> &'static str {
        self.pick(
            "在手机上安装并打开 Fastctx，选「加入网络」，扫描这里生成的码。",
            "Install Fastctx on the phone and open it, choose Join a network, and scan the code made here.",
        )
    }

    pub(crate) fn codes_steps_line(&self) -> &'static str {
        self.pick(
            "生成下面的命令，在服务器终端中粘贴运行：自动安装 Fastctx 并加入网络。",
            "Make the line below and paste it in the server's terminal: it installs Fastctx and joins.",
        )
    }

    pub(crate) fn codes_steps_managed(&self) -> &'static str {
        self.pick(
            "切换到使用者不登录的系统账户，安装并打开 Fastctx，在「加入网络」中粘贴；或在该账户的终端中运行下面的命令。",
            "Sign in as a system account no one at it uses, install Fastctx and open it, and paste it in Join a network; or run the line below in that account's terminal.",
        )
    }

    pub(crate) fn codes_steps_windows(&self) -> &'static str {
        self.pick(
            "以管理员身份打开命令提示符，粘贴运行：自动安装 Fastctx，成为受管机器。",
            "Paste it in a Command Prompt run as administrator: it installs Fastctx as a managed machine.",
        )
    }

    pub(crate) fn codes_steps_mac(&self) -> &'static str {
        self.pick(
            "以 root 身份打开终端，粘贴运行：自动安装 Fastctx，成为受管机器。",
            "Paste it in a Terminal run as root: it installs Fastctx as a managed machine.",
        )
    }

    pub(crate) fn codes_managed_what(&self) -> &'static str {
        self.pick(
            "不登录任何账号，仅归本人所有：供你的智能体工作，自身不可使用",
            "Logged in to no account, it is yours alone: your agents work on it, and it uses nothing itself",
        )
    }

    pub(crate) fn codes_managed_old(&self) -> &'static str {
        self.pick("中枢服务器的 Fastctx 版本过旧，请先更新", "The hub runs an older Fastctx; update it first")
    }

    pub(crate) fn codes_hub(&self) -> &'static str {
        self.pick("中枢服务器地址", "Hub address")
    }

    pub(crate) fn codes_account(&self) -> &'static str {
        self.pick("账号", "Account")
    }

    pub(crate) fn codes_name(&self) -> &'static str {
        self.pick("名称", "Name")
    }

    pub(crate) fn codes_name_hint(&self) -> &'static str {
        self.pick(
            "一台时为主机名称，留空自动；多台时为标签，如：GPU 集群",
            "For one host, its name (automatic when empty); for several, a label such as GPU cluster",
        )
    }

    pub(crate) fn codes_label_hint(&self) -> &'static str {
        self.pick("可空，最多 40 字，如：机房 A", "Optional, 40 characters at most, as Lab A")
    }

    pub(crate) fn codes_valid(&self) -> &'static str {
        self.pick("有效期", "Valid for")
    }

    /// The spans a code may be good for, by hours: none never expires.
    pub(crate) fn codes_spans(&self) -> [(&'static str, Option<i64>); 5] {
        match self.lang {
            Lang::Zh => {
                [("1 小时", Some(1)), ("1 天", Some(24)), ("7 天", Some(168)), ("30 天", Some(720)), ("不过期", None)]
            }
            Lang::En => [
                ("1 hour", Some(1)),
                ("1 day", Some(24)),
                ("7 days", Some(168)),
                ("30 days", Some(720)),
                ("Never expires", None),
            ],
        }
    }

    pub(crate) fn codes_uses(&self) -> &'static str {
        self.pick("可加入台数", "How many devices")
    }

    pub(crate) fn codes_uses_one(&self) -> &'static str {
        self.pick("1 台", "One")
    }

    pub(crate) fn codes_uses_any(&self) -> &'static str {
        self.pick("不限", "Any")
    }

    pub(crate) fn codes_uses_some(&self) -> &'static str {
        self.pick("自定", "Custom")
    }

    pub(crate) fn codes_uses_count(&self) -> &'static str {
        self.pick("台数", "Devices")
    }

    pub(crate) fn codes_uses_said(&self, most: u32) -> String {
        match self.lang {
            Lang::Zh => format!("请填写 1 到 {most} 之间的台数"),
            Lang::En => format!("Give a number from 1 to {most}"),
        }
    }

    pub(crate) fn codes_managed(&self) -> &'static str {
        self.pick("受管机器", "Managed machine")
    }

    pub(crate) fn codes_way(&self) -> &'static str {
        self.pick("方式", "Way")
    }

    pub(crate) fn codes_way_code(&self) -> &'static str {
        self.pick("入网码", "Code")
    }

    pub(crate) fn codes_make_code(&self) -> &'static str {
        self.pick("生成二维码", "Create QR code")
    }

    pub(crate) fn codes_make_command(&self) -> &'static str {
        self.pick("生成命令", "Create command")
    }

    pub(crate) fn codes_make_managed(&self) -> &'static str {
        self.pick("生成入网码", "Create code")
    }

    pub(crate) fn codes_qr(&self) -> &'static str {
        self.pick("登录二维码", "Login QR code")
    }

    pub(crate) fn codes_command(&self) -> &'static str {
        self.pick("在主机终端中运行", "Run in the host's terminal")
    }

    pub(crate) fn codes_windows_command(&self) -> &'static str {
        self.pick("以管理员身份运行", "Run as administrator")
    }

    pub(crate) fn codes_mac_command(&self) -> &'static str {
        self.pick("以 root 身份运行", "Run as root")
    }

    pub(crate) fn codes_code(&self) -> &'static str {
        self.pick("入网码", "Code")
    }

    pub(crate) fn codes_narrow(&self) -> &'static str {
        self.pick(
            "终端太窄，放不下二维码：把窗口放宽，或让对方粘贴下面的码",
            "The terminal is too narrow for the QR code: widen it, or have the code below pasted",
        )
    }

    pub(crate) fn codes_until(&self, at: Option<&str>, uses: u32) -> String {
        let how = match (self.lang, uses) {
            (Lang::Zh, 0) => "不限台数".to_string(),
            (Lang::Zh, 1) => "只能进 1 台".to_string(),
            (Lang::Zh, uses) => format!("能进 {uses} 台"),
            (Lang::En, 0) => "any number of devices".to_string(),
            (Lang::En, 1) => "one device".to_string(),
            (Lang::En, uses) => format!("{uses} devices"),
        };
        match (self.lang, at) {
            (Lang::Zh, Some(at)) => format!("{at} 前有效，{how}"),
            (Lang::Zh, None) => format!("不过期，{how}"),
            (Lang::En, Some(at)) => format!("Valid until {at}, {how}"),
            (Lang::En, None) => format!("Never expires, {how}"),
        }
    }

    pub(crate) fn codes_copy(&self) -> &'static str {
        self.pick("复制", "Copy")
    }

    pub(crate) fn codes_copied(&self) -> &'static str {
        self.pick("已复制", "Copied")
    }

    pub(crate) fn codes_copied_terminal(&self) -> &'static str {
        self.pick("已交给终端复制", "Handed to the terminal to copy")
    }

    pub(crate) fn codes_list(&self) -> &'static str {
        self.pick("入网码", "Codes")
    }

    pub(crate) fn codes_none(&self) -> &'static str {
        self.pick("暂无可用的入网码", "No code lets a device in now")
    }

    /// A code by the name it is known by: its label, else the host it names,
    /// else what kind it is.
    pub(crate) fn codes_named(&self, token: &TokenSeen) -> String {
        if let Some(label) = &token.label {
            return label.clone();
        }
        if let (Some(TokenWay::Ssh), Some(name)) = (&token.way, &token.name) {
            return match self.lang {
                Lang::Zh => format!("经 SSH 加 {name}"),
                Lang::En => format!("{name} over SSH"),
            };
        }
        if let Some(name) = &token.name {
            return name.to_string();
        }
        let phone = token.kind == fastctx_types::accounts::MemberKind::Phone;
        let way = token.way.unwrap_or(if phone { TokenWay::Scan } else { TokenWay::Paste });
        match (way, token.managed) {
            (TokenWay::Scan, _) => self.pick("手机二维码", "Phone QR code").into(),
            (TokenWay::Line, true) => self.pick("受管 Linux 一行命令", "Managed Linux command").into(),
            (TokenWay::Line, false) => self.pick("Linux 一行命令", "Linux command").into(),
            (TokenWay::Paste, true) => self.pick("受管机器入网码", "Managed machine code").into(),
            (TokenWay::Paste, false) => self.pick("电脑入网码", "Computer code").into(),
            _ => self.pick("入网码", "Code").into(),
        }
    }

    /// What kind of device a code is for.
    pub(crate) fn codes_kind(&self, token: &TokenSeen) -> &'static str {
        if token.managed {
            return self.codes_kind_managed();
        }
        match (&token.way, &token.kind) {
            (Some(TokenWay::Scan), _) | (None, fastctx_types::accounts::MemberKind::Phone) => self.codes_kind_phone(),
            (Some(TokenWay::Line), _) => self.codes_kind_line(),
            _ => self.codes_kind_computer(),
        }
    }

    /// How many came in by a code.
    pub(crate) fn codes_came(&self, token: &TokenSeen) -> String {
        match (self.lang, token.uses) {
            (Lang::Zh, 0) => format!("已加入 {} 台，不限台数", token.used),
            (Lang::En, 0) => format!("{} in, any number", token.used),
            (_, 1) if token.used > 0 => self.pick("已使用", "Used").into(),
            (_, 1) => self.pick("未使用", "Not used yet").into(),
            (Lang::Zh, uses) => format!("已加入 {} / {uses} 台", token.used),
            (Lang::En, uses) => format!("{} of {uses} in", token.used),
        }
    }

    pub(crate) fn codes_made_on(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{machine} 生成"),
            Lang::En => format!("made on {machine}"),
        }
    }

    pub(crate) fn codes_whose(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{account} 的"),
            Lang::En => format!("{account}'s"),
        }
    }

    pub(crate) fn codes_lasting(&self) -> &'static str {
        self.pick("不过期", "Never expires")
    }

    pub(crate) fn codes_until_short(&self, at: &str) -> String {
        match self.lang {
            Lang::Zh => format!("到 {at}"),
            Lang::En => format!("until {at}"),
        }
    }

    pub(crate) fn codes_revoke(&self) -> &'static str {
        self.pick("作废", "Revoke")
    }

    pub(crate) fn codes_revoke_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("作废「{name}」？"),
            Lang::En => format!("Revoke “{name}”?"),
        }
    }

    pub(crate) fn codes_revoke_what(&self) -> &'static str {
        self.pick("已经进来的设备照旧，新的进不来。", "The devices already in stay; no new one comes in.")
    }

    pub(crate) fn codes_revoked(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已作废「{name}」"),
            Lang::En => format!("“{name}” revoked"),
        }
    }
}
