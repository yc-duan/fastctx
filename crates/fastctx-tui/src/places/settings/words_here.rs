//! The words of this computer's own settings: its language and look, its
//! name, its way to the hub, starting at boot, what it keeps, how it syncs,
//! its updates and taking Fastctx off it. They follow the graphical
//! interface's (`gui/src/app/words.ts`, `SettingsWords`).

use crate::design::Theme;
use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn here_title(&self) -> &'static str {
        self.pick("本机", "This computer")
    }

    pub(crate) fn here_language(&self) -> &'static str {
        self.pick("语言", "Language")
    }

    pub(crate) fn here_language_about(&self) -> &'static str {
        self.pick(
            "本机各界面使用的语言，图形界面也随之改变",
            "The language this computer's interfaces speak, the graphical one too",
        )
    }

    pub(crate) fn here_theme(&self) -> &'static str {
        self.pick("主题", "Theme")
    }

    pub(crate) fn here_theme_about(&self) -> &'static str {
        self.pick(
            "终端界面的主题，只在本机；设了 FASTCTX_THEME 时以它为准",
            "The terminal interface's theme, on this computer alone; FASTCTX_THEME, where set, comes first",
        )
    }

    pub(crate) fn here_theme_name(&self, theme: Option<Theme>) -> &'static str {
        match theme {
            None => self.pick("跟随系统", "Follow the system"),
            Some(Theme::WarmBlack) => self.pick("暖黑", "Warm black"),
            Some(Theme::InkBlack) => self.pick("墨黑", "Ink black"),
            Some(Theme::WarmWhite) => self.pick("暖白", "Warm white"),
        }
    }

    pub(crate) fn here_send_key(&self) -> &'static str {
        self.pick("发送消息", "Send message")
    }

    pub(crate) fn here_send_key_about(&self) -> &'static str {
        self.pick(
            "选择 Ctrl+Enter 后，Enter 换行。终端无法区分两个按键时，还可用 Ctrl+S 发送。",
            "With Ctrl+Enter selected, Enter inserts a new line. Use Ctrl+S to send in terminals that cannot distinguish the two keys.",
        )
    }

    pub(crate) fn here_plain(&self) -> &'static str {
        self.pick("字符", "Characters")
    }

    pub(crate) fn here_plain_about(&self) -> &'static str {
        self.pick(
            "终端把 • ◦ └ ━ › 这类字符画成两格或缺字时，改用纯 ASCII；设了 FASTCTX_ASCII 时以它为准",
            "Where the terminal draws • ◦ └ ━ › two cells wide or lacks them, plain ASCII instead; FASTCTX_ASCII, where set, comes first",
        )
    }

    pub(crate) fn here_plain_name(&self, plain: bool) -> &'static str {
        if plain { self.pick("仅 ASCII", "Plain ASCII") } else { self.pick("图形字符", "Drawing characters") }
    }

    pub(crate) fn here_talks(&self) -> &'static str {
        self.pick("工作台", "Workbench")
    }

    pub(crate) fn here_talks_about(&self) -> &'static str {
        self.pick(
            "项目与对话：本机界面里和智能体说话的部分",
            "Projects and conversations: where this computer's interfaces talk to agents",
        )
    }

    pub(crate) fn here_name(&self) -> &'static str {
        self.pick("机器名", "Machine name")
    }

    pub(crate) fn here_name_about(&self) -> &'static str {
        self.pick(
            "本机在各网络中的名字；旧名称保留为别名，仍指向本机",
            "This computer's name on every network; its names before still name it",
        )
    }

    pub(crate) fn here_proxy(&self) -> &'static str {
        self.pick("连中枢的代理", "Proxy to the hub")
    }

    pub(crate) fn here_proxy_about(&self) -> &'static str {
        self.pick(
            "本机须经 HTTP 代理连接中枢服务器时填写，例如 http://127.0.0.1:7890；留空则跟随系统",
            "Where this computer reaches its hubs through an HTTP proxy, as http://127.0.0.1:7890; empty follows the system",
        )
    }

    pub(crate) fn here_proxy_system(&self) -> &'static str {
        self.pick("跟随系统", "Follow the system")
    }

    pub(crate) fn here_proxy_wrong(&self) -> &'static str {
        self.pick("写成 http://主机:端口", "Write it as http://host:port")
    }

    pub(crate) fn here_boot(&self) -> &'static str {
        self.pick("开机自启", "Start at boot")
    }

    pub(crate) fn here_boot_about(&self) -> &'static str {
        self.pick(
            "本机服务随系统启动，断网后自动重连",
            "This computer's service starts with the system and reconnects by itself",
        )
    }

    pub(crate) fn here_boot_on(&self) -> &'static str {
        self.pick("已开启", "On")
    }

    pub(crate) fn here_boot_off(&self) -> &'static str {
        self.pick("未开启：回车开启，需要管理员确认", "Off: Enter turns it on, with an administrator's consent")
    }

    pub(crate) fn here_boot_alone(&self) -> &'static str {
        self.pick("未加入网络时不需要", "Not needed in no network")
    }

    pub(crate) fn here_data(&self) -> &'static str {
        self.pick("存储与同步", "Storage & sync")
    }

    pub(crate) fn here_data_about(&self) -> &'static str {
        self.pick(
            "管理账号的文件与对话历史，查看本机占用和清理缓存",
            "Manage files and conversation history, check disk usage and clear local caches",
        )
    }

    pub(crate) fn here_sync(&self) -> &'static str {
        self.pick("同步", "Sync")
    }

    pub(crate) fn here_sync_about(&self) -> &'static str {
        self.pick(
            "各设备与中枢之间的同步：谁落后、落后多少、本机待发的",
            "How the devices keep up with the hub: who is behind, by how much, what this computer has to send",
        )
    }

    pub(crate) fn here_update(&self) -> &'static str {
        self.pick("更新", "Updates")
    }

    pub(crate) fn here_update_about(&self) -> &'static str {
        self.pick(
            "本机的 Fastctx 版本、检查与更新、自动更新",
            "This computer's Fastctx: its version, looking for and taking updates, updating by itself",
        )
    }

    pub(crate) fn here_uninstall(&self) -> &'static str {
        self.pick("卸载", "Uninstall")
    }

    pub(crate) fn here_uninstall_about(&self) -> &'static str {
        self.pick(
            "从本机移除 Fastctx：先看会移除什么、保留什么，再在终端里执行",
            "Take Fastctx off this computer: see what goes and what stays, then do it in this terminal",
        )
    }

    pub(crate) fn here_open(&self) -> &'static str {
        self.pick("查看", "Open")
    }

    pub(crate) fn here_said_changed(&self) -> &'static str {
        self.pick("已更改", "Changed")
    }

    pub(crate) fn here_renamed(&self, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("本机已改名为 {to}"),
            Lang::En => format!("This computer is {to} now"),
        }
    }

    pub(crate) fn here_boot_command(&self, command: &str) -> String {
        match self.lang {
            Lang::Zh => format!("以 root 运行：{command}"),
            Lang::En => format!("Run as root: {command}"),
        }
    }
}
