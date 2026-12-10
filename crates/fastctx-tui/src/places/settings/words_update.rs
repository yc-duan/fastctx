//! The words of this computer's updates (`update.rs`), as the graphical
//! interface says them (`gui/src/app/update-words.ts`) where it says them.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn update_version(&self) -> &'static str {
        self.pick("版本", "Version")
    }

    pub(crate) fn update_current(&self, version: &str) -> String {
        format!("Fastctx {version}")
    }

    pub(crate) fn update_beta(&self) -> &'static str {
        self.pick("测试版", "Beta")
    }

    pub(crate) fn update_carried(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("本机的 Fastctx 由应用 {version} 携带，随应用更新"),
            Lang::En => format!("The Fastctx app {version} carries this computer's program: it updates with the app"),
        }
    }

    pub(crate) fn update_check(&self) -> &'static str {
        self.pick("检查", "Looking")
    }

    pub(crate) fn update_look(&self) -> &'static str {
        self.pick("检查更新", "Check for updates")
    }

    pub(crate) fn update_looking(&self) -> &'static str {
        self.pick("正在检查…", "Checking…")
    }

    pub(crate) fn update_latest(&self) -> &'static str {
        self.pick("已是最新", "Up to date")
    }

    pub(crate) fn update_available(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("有新版本 {version}"),
            Lang::En => format!("Version {version} available"),
        }
    }

    pub(crate) fn update_unreachable(&self) -> &'static str {
        self.pick("无法连接 GitHub", "Cannot reach GitHub")
    }

    pub(crate) fn update_heard_from_network(&self) -> &'static str {
        self.pick("经网络得知", "Heard from the network")
    }

    pub(crate) fn update_check_failed(&self) -> &'static str {
        self.pick("检查失败", "Could not check")
    }

    pub(crate) fn update_looked(&self, ago: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{ago}检查"),
            Lang::En => format!("Checked {ago}"),
        }
    }

    pub(crate) fn update_next(&self, clock: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{clock} 再次检查"),
            Lang::En => format!("Checks again at {clock}"),
        }
    }

    pub(crate) fn update_new(&self) -> &'static str {
        self.pick("新版本", "New versions")
    }

    pub(crate) fn update_to_title(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("更新到 {version}？"),
            Lang::En => format!("Update to {version}?"),
        }
    }

    pub(crate) fn update_to_what(&self) -> &'static str {
        self.pick(
            "下载并校验安装包；进行中的工作结束后换上新版本。",
            "Downloads and checks the package; the new version takes over once the work under way ends.",
        )
    }

    pub(crate) fn update_go(&self) -> &'static str {
        self.pick("更新", "Update")
    }

    pub(crate) fn update_in_place(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("Fastctx {version} 已就位，进行中的工作结束后接替"),
            Lang::En => format!("Fastctx {version} is in place; it takes over once the work under way ends"),
        }
    }

    pub(crate) fn update_updating(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("正在更新到 {version}"),
            Lang::En => format!("Updating to {version}"),
        }
    }

    pub(crate) fn update_settings(&self) -> &'static str {
        self.pick("设置", "Settings")
    }

    pub(crate) fn update_auto(&self) -> &'static str {
        self.pick("自动更新", "Automatic updates")
    }

    pub(crate) fn update_auto_item(&self, auto: bool) -> &'static str {
        if auto { self.pick("自动更新", "Update by itself") } else { self.pick("手动更新", "Update by hand") }
    }

    pub(crate) fn update_by_default(&self) -> &'static str {
        self.pick("默认", "by default")
    }

    pub(crate) fn update_relay(&self) -> &'static str {
        self.pick("为网络内的设备转发更新包", "Pass updates to the network's devices")
    }

    pub(crate) fn update_repair(&self) -> &'static str {
        self.pick("修复", "Repair")
    }

    pub(crate) fn update_repair_about(&self) -> &'static str {
        self.pick("重新安装本机当前的版本", "Installs this computer's version again")
    }

    pub(crate) fn update_repair_title(&self) -> &'static str {
        self.pick("修复本机的 Fastctx？", "Repair Fastctx on this computer?")
    }

    pub(crate) fn update_repair_what(&self) -> &'static str {
        self.pick(
            "重新安装本机当前运行的版本，并检查程序、后台服务与连接。",
            "Installs the version this computer runs again, and checks its program, service and connection.",
        )
    }

    pub(crate) fn update_repair_asked(&self) -> &'static str {
        self.pick("已请求修复", "Repair asked for")
    }

    pub(crate) fn update_retry(&self, clock: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{clock} 自动重试"),
            Lang::En => format!("Tries again at {clock}"),
        }
    }
}
