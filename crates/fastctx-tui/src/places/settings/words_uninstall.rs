//! The words of taking Fastctx off this computer (`uninstall.rs`), as the
//! graphical interface says them (`gui/src/app/removal-words.ts`).

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn removal_way(&self) -> &'static str {
        self.pick("方式", "Way")
    }

    pub(crate) fn removal_keep(&self) -> &'static str {
        self.pick("保留数据", "Keep data")
    }

    pub(crate) fn removal_keep_what(&self) -> &'static str {
        self.pick("重新安装后继续使用", "Pick up where you left off after reinstalling")
    }

    pub(crate) fn removal_keep_more(&self) -> &'static str {
        self.pick(
            "移除程序、开机服务和智能体接入。保留记录、登录和机器身份。",
            "Removes the program, startup service and agent integrations. Keeps records, logins and this machine's identity.",
        )
    }

    pub(crate) fn removal_erase(&self) -> &'static str {
        self.pick("彻底移除", "Remove everything")
    }

    pub(crate) fn removal_erase_what(&self) -> &'static str {
        self.pick("移除程序、登录和本机数据", "Remove the program, logins and local data")
    }

    pub(crate) fn removal_erase_more(&self) -> &'static str {
        self.pick(
            "移除前会尝试退出已登录的网络。你改过的文件和保留的设置备份会留下。",
            "Tries to sign out of each network first. Your edited files and saved settings backups stay on this computer.",
        )
    }

    pub(crate) fn removal_goes(&self) -> &'static str {
        self.pick("移除", "Removed")
    }

    pub(crate) fn removal_stays(&self) -> &'static str {
        self.pick("保留", "Kept")
    }

    /// The group an item of `kind` is listed in.
    pub(crate) fn removal_group(&self, kind: &str) -> &'static str {
        match kind {
            "service" | "task" => self.pick("开机自启", "Startup"),
            "hub-service" | "firewall" | "hub-data" => self.pick("中枢服务器", "Hub"),
            "agent"
            | "codex"
            | "claude"
            | "claude-cache"
            | "claude-work-cache"
            | "claude-shared-cache"
            | "claude-trust" => self.pick("智能体接入", "Agent integrations"),
            "data" | "risk-archive" | "legacy" | "user-files" | "unrecognized" | "unremoved" | "removal-records"
            | "settings-copies" | "settings-backup" => self.pick("数据", "Data"),
            "logout" => self.pick("中枢服务器上的本机", "This computer on hubs"),
            _ => self.pick("程序", "Program"),
        }
    }

    /// Taking an item of `kind` away, in a few words; none for a kind not
    /// known here, which says itself.
    pub(crate) fn removal_kind(&self, kind: &str) -> Option<&'static str> {
        Some(match kind {
            "service" => self.pick("开机服务", "Startup service"),
            "task" => self.pick("计划任务", "Scheduled task"),
            "hub-service" => self.pick("中枢服务器的系统服务", "Hub service"),
            "firewall" => self.pick("防火墙规则", "Firewall rule"),
            "hub-data" => self.pick("中枢服务器数据", "Hub data"),
            "agent" => self.pick("智能体接入", "Agent integration"),
            "codex" => self.pick("Codex 接入", "Codex integration"),
            "claude" => self.pick("Claude Code 接入", "Claude Code integration"),
            "claude-cache" => self.pick("Claude Code 插件缓存", "Claude Code plugin cache"),
            "claude-work-cache" => {
                self.pick("Claude Code 缓存、日志与临时文件", "Claude Code cache, logs and temporary files")
            }
            "claude-shared-cache" => {
                self.pick("归属不明的 Claude Code 缓存", "Claude Code cache with unproven ownership")
            }
            "claude-trust" => self.pick("Claude Code 目录信任", "Claude Code folder trust"),
            "program" => self.pick("fastctx 程序", "fastctx program"),
            "path" => self.pick("PATH 条目", "PATH entry"),
            "app" => self.pick("Fastctx 应用", "Fastctx app"),
            "data" => self.pick("记录与登录", "Records and logins"),
            "risk-archive" => self.pick("风控留档", "Risk archives"),
            "legacy" => self.pick("旧版归档", "Old version archives"),
            "logout" => self.pick("退出中枢服务器", "Sign out of hub"),
            "runtime" => self.pick("运行中的进程", "Running processes"),
            "other-program" => self.pick("其他 fastctx", "Other fastctx"),
            "user-files" => self.pick("文件的原始版本", "Original file versions"),
            "unrecognized" => self.pick("不是 Fastctx 的文件", "Files that are not Fastctx's"),
            "unremoved" => self.pick("没删掉的文件", "Files not removed"),
            "removal-records" => self.pick("卸载自己的记录", "The removal's own records"),
            "settings-backup" => self.pick("个人设置备份", "Saved settings"),
            "settings-copies" => self.pick("宿主设置的副本", "Copies of host settings"),
            "claude-permission" => self.pick("Claude 自动运行授权", "Claude unattended permission"),
            "account-right" => self.pick("「作为批处理作业登录」权限", "“Log on as a batch job” right"),
            "linger" => self.pick("systemd linger", "systemd linger"),
            _ => return None,
        })
    }

    /// Why an item of `kind` is kept on purpose.
    pub(crate) fn removal_left_why(&self, kind: &str) -> Option<&'static str> {
        Some(match kind {
            "data" | "claude-work-cache" | "legacy" => self.pick("按你的选择保留", "Kept as you chose"),
            "claude-shared-cache" => self.pick("归属不能确定，原样保留", "Ownership is unproven; kept unchanged"),
            "other-program" => self.pick("不归 Fastctx 管理，保持不变", "Not managed by Fastctx, so it stays"),
            "user-files" => {
                self.pick("保留你文件的原始版本，避免丢失之后的写入", "Kept so later writes to your files are not lost")
            }
            "unrecognized" => self.pick("不是 Fastctx 写的，原样留着", "Not written by Fastctx, so it stays"),
            "removal-records" => self.pick("Fastctx 退出后随安装包删除", "Removed with the package once Fastctx exits"),
            "settings-backup" => self.pick(
                "保留你修改过的设置备份，可能含私人信息，请自行核对",
                "Backups of your settings may contain private information. Review them separately.",
            ),
            "settings-copies" => self.pick(
                "删除失败，其中可能含登录令牌，请手动删除",
                "Could not be removed and may hold a login token; delete it by hand",
            ),
            "claude-permission" => self.pick(
                "手动授予的权限，原值未记录，保持不变",
                "Your own permission; its earlier value was not recorded, so it stays",
            ),
            "account-right" | "linger" => {
                self.pick("安装前的状态未记录，保持不变", "Its state before installation was not recorded, so it stays")
            }
            "program" => self.pick("由 npm 或其他安装方式管理", "Managed by npm or another installer"),
            "app" => self.pick("Fastctx 退出后由安装包移除", "Removed by the package after Fastctx exits"),
            _ => return None,
        })
    }

    pub(crate) fn removal_hub_warn(&self, world: &str) -> String {
        match self.lang {
            Lang::Zh => format!(
                "本机是「{world}」的中枢服务器。彻底移除将删除该网络的所有账号、机器与项目，其他电脑将无法再连接。"
            ),
            Lang::En => format!(
                "This computer is the hub for {world}. Removing everything deletes all its accounts, machines and projects, and no other computer will be able to connect."
            ),
        }
    }

    pub(crate) fn removal_other(&self, path: &str, version: Option<&str>) -> String {
        let version = version.map(|version| format!(" {version}")).unwrap_or_default();
        match self.lang {
            Lang::Zh => format!("PATH 中另有 fastctx{version}，不会被移除：{path}"),
            Lang::En => format!("Another fastctx{version} on PATH will stay: {path}"),
        }
    }

    pub(crate) fn removal_managed(&self, owner: &str, hub: &str) -> String {
        match self.lang {
            Lang::Zh => format!(
                "本机是 {owner} 在 {hub} 的受管机器：须由其主人在 Fastctx 中将它移出网络后再卸载；本机的管理员可以直接卸载。"
            ),
            Lang::En => format!(
                "This computer is a managed machine of {owner} on {hub}: its owner takes it off the network in Fastctx first; an administrator of this computer may remove it now."
            ),
        }
    }

    pub(crate) fn removal_admin(&self) -> &'static str {
        self.pick("需要管理员权限", "Needs administrator rights")
    }

    pub(crate) fn removal_go(&self, everything: bool) -> &'static str {
        if everything { self.removal_erase() } else { self.pick("卸载", "Uninstall") }
    }

    pub(crate) fn removal_planning(&self) -> &'static str {
        self.pick("正在检查…", "Checking…")
    }

    pub(crate) fn removal_failed(&self) -> &'static str {
        self.pick("无法获取移除清单", "Could not list what to remove")
    }

    pub(crate) fn removal_finish(&self) -> &'static str {
        self.pick("关闭并卸载 Fastctx", "Close and uninstall Fastctx")
    }

    pub(crate) fn removal_finish_what(&self) -> &'static str {
        self.pick(
            "Fastctx 将关闭并从本机卸载。卸载在这个终端里进行，逐项显示结果。",
            "Fastctx will close and uninstall itself. The uninstall goes on in this terminal, telling each step.",
        )
    }
}
