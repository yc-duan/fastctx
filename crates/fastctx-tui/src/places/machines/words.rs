//! The words of the machines place: its list, the sheet beside it, and a
//! machine's own page.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn machines_mine(&self) -> &'static str {
        self.pick("我的电脑", "My computers")
    }

    pub(crate) fn machines_assisting(&self) -> &'static str {
        self.pick("协助我的", "Assisting me")
    }

    pub(crate) fn machines_none(&self) -> &'static str {
        self.pick(
            "本机不在任何网络里：在「我」里加入网络或在本机新建一个",
            "This computer is in no network: join one, or make one here, under Me",
        )
    }

    pub(crate) fn machines_here(&self) -> &'static str {
        self.pick("本机", "This computer")
    }

    pub(crate) fn machines_hub(&self) -> &'static str {
        self.pick("中枢", "Hub")
    }

    pub(crate) fn machines_away(&self, ago: &str) -> String {
        match self.lang {
            Lang::Zh => format!("离线 {ago}"),
            Lang::En => format!("offline {ago}"),
        }
    }

    pub(crate) fn machines_away_plain(&self) -> &'static str {
        self.pick("离线", "Offline")
    }

    pub(crate) fn machines_stuck(&self) -> &'static str {
        self.pick("卡住", "Stuck")
    }

    pub(crate) fn machines_busy(&self) -> &'static str {
        self.pick("很忙", "Busy")
    }

    pub(crate) fn machines_working(&self, count: u32) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个在工作"),
            Lang::En => format!("{count} working"),
        }
    }

    pub(crate) fn machines_managed(&self) -> &'static str {
        self.pick("受管", "Managed")
    }

    pub(crate) fn machines_legend(&self) -> [&'static str; 4] {
        match self.lang {
            Lang::Zh => ["在工作", "在线", "要你看", "离线"],
            Lang::En => ["Working", "Online", "Wants a look", "Offline"],
        }
    }

    pub(crate) fn machines_online_of(&self, online: usize, total: usize) -> String {
        format!("{online} / {total}")
    }

    pub(crate) fn machines_connected(&self, here: bool, since: Option<&str>) -> String {
        match (self.lang, here, since) {
            (Lang::Zh, true, Some(since)) => format!("本机，已连接 {since}"),
            (Lang::Zh, true, None) => "本机".into(),
            (Lang::Zh, false, Some(since)) => format!("已连接 {since}"),
            (Lang::Zh, false, None) => "在线".into(),
            (Lang::En, true, Some(since)) => format!("This computer, connected {since}"),
            (Lang::En, true, None) => "This computer".into(),
            (Lang::En, false, Some(since)) => format!("Connected {since}"),
            (Lang::En, false, None) => "Online".into(),
        }
    }

    pub(crate) fn machines_cpu(&self) -> &'static str {
        self.pick("处理器", "CPU")
    }

    pub(crate) fn machines_memory(&self) -> &'static str {
        self.pick("内存", "Memory")
    }

    pub(crate) fn machines_disk(&self) -> &'static str {
        self.pick("磁盘", "Disk")
    }

    pub(crate) fn machines_disk_free(&self, at: &str, free: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{at} 余 {free}"),
            Lang::En => format!("{at} {free} free"),
        }
    }

    pub(crate) fn machines_version(&self) -> &'static str {
        self.pick("版本", "Version")
    }

    pub(crate) fn machines_owner(&self) -> &'static str {
        self.pick("主人", "Owner")
    }

    pub(crate) fn machines_group(&self) -> &'static str {
        self.pick("分组", "Group")
    }

    pub(crate) fn machines_shared(&self) -> &'static str {
        self.pick("共享", "Shared")
    }

    pub(crate) fn machines_assisted(&self) -> &'static str {
        self.pick("协助", "Assists")
    }

    pub(crate) fn machines_at_work(&self) -> &'static str {
        self.pick("在工作", "At work")
    }

    pub(crate) fn machines_reading(&self) -> &'static str {
        self.pick("正在读取…", "Reading…")
    }

    pub(crate) fn machines_unread(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("读不到：{why}"),
            Lang::En => format!("Could not read it: {why}"),
        }
    }

    pub(crate) fn machines_jobs_most(&self, jobs: u16) -> String {
        match self.lang {
            Lang::Zh => format!("作业至多 {jobs}"),
            Lang::En => format!("at most {jobs} jobs"),
        }
    }

    pub(crate) fn machines_key_details(&self) -> &'static str {
        self.pick("详情", "Details")
    }

    pub(crate) fn machines_key_walk(&self) -> &'static str {
        self.pick("走", "Move")
    }
}
