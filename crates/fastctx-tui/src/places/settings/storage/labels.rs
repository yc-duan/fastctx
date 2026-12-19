//! Wording shared by the machine summary and the account pages.
use super::{Area, History};
use crate::words::Words;

impl Words {
    pub(crate) fn data_project(&self) -> &'static str {
        self.pick("项目", "Project")
    }
    pub(crate) fn data_key_open(&self) -> &'static str {
        self.pick("展开", "Open")
    }
    pub(crate) fn data_failed(&self) -> &'static str {
        self.pick("读取失败", "Could not read")
    }
    pub(crate) fn history_range(&self, mode: History) -> String {
        match mode {
            History::OnDemand => self.pick("按需读取", "On demand").into(),
            History::Recent { days } => {
                if self.lang == crate::words::Lang::Zh {
                    format!("最近 {days} 天")
                } else {
                    format!("Last {days} days")
                }
            }
            History::All => self.pick("全部历史", "All history").into(),
        }
    }
}
impl Area {
    pub(super) fn name(self, w: &Words) -> &'static str {
        match self {
            Self::Overview => w.here_data(),
            Self::Devices => w.pick("我的设备", "My devices"),
            Self::History => w.pick("对话历史", "Conversation history"),
            Self::Files => w.pick("文件原件", "Original files"),
            Self::Disk => w.pick("本机空间", "Device storage"),
            Self::Working => w.pick("临时文件", "Working files"),
        }
    }
}
