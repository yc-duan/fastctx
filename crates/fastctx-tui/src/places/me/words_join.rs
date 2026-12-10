//! The words of joining a network, or making one, from the terminal. They
//! follow the graphical interface's (`gui/src/app/account-words.ts`,
//! `login.ts`).

use fastctx_types::accounts::{TokenPeek, Unfit};

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn join_name(&self) -> &'static str {
        self.pick("本机名称", "This computer")
    }

    pub(crate) fn join_name_hint(&self) -> &'static str {
        self.pick(
            "加入任何网络后不再更改；留空用现在的名称",
            "Kept once it is on any network; empty keeps the one it has",
        )
    }

    pub(crate) fn join_existing(&self) -> &'static str {
        self.pick("登录已有账号", "An account I have")
    }

    pub(crate) fn join_register(&self) -> &'static str {
        self.pick("注册并登录", "Open one and log in")
    }

    pub(crate) fn join_way(&self) -> &'static str {
        self.pick("账号", "Account is")
    }

    pub(crate) fn join_address(&self) -> &'static str {
        self.pick("中枢地址", "Hub address")
    }

    pub(crate) fn join_address_hint(&self) -> &'static str {
        self.pick(
            "地址或 IP，可带端口，例如 hub.example.com:7443",
            "A name or IP, with its port where it has one, as hub.example.com:7443",
        )
    }

    pub(crate) fn join_account(&self) -> &'static str {
        self.pick("账号名", "Account")
    }

    pub(crate) fn join_account_hint(&self) -> &'static str {
        self.pick(
            "小写字母开头，可含数字和连字符，不以连字符结尾",
            "Begins with a lowercase letter; letters, digits and hyphens, not ending in one",
        )
    }

    pub(crate) fn join_password(&self) -> &'static str {
        self.pick("密码", "Password")
    }

    pub(crate) fn join_again(&self) -> &'static str {
        self.pick("确认密码", "Again")
    }

    pub(crate) fn join_again_hint(&self) -> &'static str {
        self.pick("注册新账号时填写", "When opening an account")
    }

    pub(crate) fn join_go(&self) -> &'static str {
        self.pick("加入", "Join")
    }

    pub(crate) fn join_token(&self) -> &'static str {
        self.pick("入网码", "Code")
    }

    pub(crate) fn join_token_hint(&self) -> &'static str {
        self.pick("另一台设备生成的入网码，以 FX5 开头", "The code another device made; it begins with FX5")
    }

    pub(crate) fn join_peek(&self) -> &'static str {
        self.pick("查看", "Look")
    }

    pub(crate) fn join_peeked(&self, peek: &TokenPeek, now: jiff::Timestamp) -> String {
        let label = peek.label.as_ref().map(|label| format!("「{label}」")).unwrap_or_default();
        let expires = if fastctx_types::accounts::lasting(peek.expires) {
            self.pick("不过期", "never expires").to_string()
        } else {
            crate::words::clock(peek.expires, now)
        };
        match (self.lang, peek.managed) {
            (Lang::Zh, false) => {
                format!("使用此入网码{label}加入 {}，账号 {}；{expires} 前有效。再按一次加入。", peek.hub, peek.account)
            }
            (Lang::Zh, true) => format!(
                "此入网码{label}把本机加入 {} 作为 {} 的受管机器：不登录任何账号，仅归其本人所有；{expires} 前有效。再按一次加入。",
                peek.hub, peek.account
            ),
            (Lang::En, false) => format!(
                "This code{label} joins {} as {}; good until {expires}. Send again to join.",
                peek.hub, peek.account
            ),
            (Lang::En, true) => format!(
                "This code{label} makes this computer a managed machine of {} on {}: it logs in to no account and is theirs alone; good until {expires}. Send again to join.",
                peek.account, peek.hub
            ),
        }
    }

    pub(crate) fn join_peek_none(&self) -> &'static str {
        self.pick(
            "这个中枢不预先说明入网码；再按一次即用它加入。",
            "This hub tells nothing of a code before; send again to join with it.",
        )
    }

    /// Why this computer cannot become a managed machine.
    pub(crate) fn join_unfit(&self, unfit: &Unfit) -> String {
        let why = match unfit {
            Unfit::Network => self.pick("本机已属于其他网络。", "This computer is on another network."),
            Unfit::Conversations => self.pick("本机的 Fastctx 已有对话记录。", "Fastctx here has conversations."),
            Unfit::Integrated => self.pick("本机的智能体已接入 Fastctx。", "An agent here has Fastctx's tools in it."),
            Unfit::Unknown { .. } => self.pick(
                "无法确定本机的智能体是否已接入 Fastctx。",
                "Whether an agent here has Fastctx's tools is not known.",
            ),
        };
        match self.lang {
            Lang::Zh => format!("受管机器须为全新安装的 Fastctx。{why}先彻底移除再加入。"),
            Lang::En => format!("A managed machine needs a fresh Fastctx. {why} Remove it entirely first."),
        }
    }

    /// A refusal to join in the interface's words, where it is a known one
    /// (as `gui/src/app/problem.ts` tells them, and as the hub says them
    /// now); the hub's own words otherwise.
    pub(crate) fn join_problem(&self, why: &str) -> String {
        let lower = why.to_lowercase();
        let known: [(&[&str], &'static str, &'static str); 11] = [
            (
                &["password is wrong", "does not exist there or the password"],
                "账号或密码不正确",
                "Wrong account or password",
            ),
            (&["too many wrong passwords"], "尝试次数过多，请稍后再试", "Too many attempts. Try again later"),
            (&["is locked"], "该账号已被锁定，请联系管理员", "This account is locked. Contact the administrator"),
            (&["exists already"], "该账号已存在", "That account already exists"),
            (
                &["opens accounts only through"],
                "此中枢服务器未开放注册，请联系管理员",
                "This hub doesn't allow sign-up. Contact the administrator",
            ),
            (&["token was used already", "code has been used as many times"], "入网码已用完", "This code is used up"),
            (&["token has expired", "code has expired"], "入网码已过期", "This code has expired"),
            (&["code was revoked"], "入网码已作废", "This code was revoked"),
            (&["token is mistyped", "the token names"], "入网码无效", "This code isn't valid"),
            (&["the hub's address", "write the hub's address"], "中枢服务器地址有误", "That hub address isn't valid"),
            (
                &[
                    "timed out",
                    "unreachable",
                    "refused",
                    "no route",
                    "dns",
                    "no such host",
                    "no answer within",
                    "said nothing for",
                ],
                "无法连接中枢服务器，请检查地址和网络",
                "Can't reach the hub. Check the address and network",
            ),
        ];
        known
            .iter()
            .find(|(fragments, _, _)| fragments.iter().any(|fragment| lower.contains(fragment)))
            .map_or_else(|| why.to_string(), |(_, zh, en)| self.pick(zh, en).to_string())
    }

    pub(crate) fn join_network(&self) -> &'static str {
        self.pick("网络名称", "Network name")
    }

    pub(crate) fn join_network_hint(&self) -> &'static str {
        self.pick("各种语言的字母、数字与连字符", "Letters and digits of any language, and hyphens")
    }

    pub(crate) fn join_admin(&self) -> &'static str {
        self.pick("管理员账号", "Administrator")
    }

    pub(crate) fn join_public(&self) -> &'static str {
        self.pick("对外地址", "Reached at")
    }

    pub(crate) fn join_public_hint(&self) -> &'static str {
        self.pick(
            "其他机器连到中枢的 IP:端口，可写多个，逗号隔开",
            "The IP:PORT other machines reach the hub at; several, by commas",
        )
    }

    pub(crate) fn join_service(&self) -> &'static str {
        self.pick("作为系统服务运行", "Run as a system service")
    }

    pub(crate) fn join_found_what(&self) -> &'static str {
        self.pick(
            "接下来在终端里运行 fastctx hub init：设置管理员密码，需要时确认管理员权限。完成后回到这里登录。",
            "fastctx hub init runs next in this terminal: set the administrator's password, and grant administrator rights where asked. Log in here once it is done.",
        )
    }

    pub(crate) fn join_found_go(&self) -> &'static str {
        self.pick("新建", "Make it")
    }

    pub(crate) fn join_founded(&self) -> &'static str {
        self.pick(
            "网络已建好：输入刚设的管理员密码登录",
            "The network is made: log in with the administrator's password just set",
        )
    }

    pub(crate) fn join_found_failed(&self, code: Option<i32>) -> String {
        match (self.lang, code) {
            (Lang::Zh, Some(code)) => format!("fastctx hub init 没有完成（退出码 {code}）"),
            (Lang::Zh, None) => "fastctx hub init 没有完成".into(),
            (Lang::En, Some(code)) => format!("fastctx hub init did not finish (exit code {code})"),
            (Lang::En, None) => "fastctx hub init did not finish".into(),
        }
    }
}
