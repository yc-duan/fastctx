//! The words of the places at the top of the interface.

use crate::words::{Lang, Words};

impl Words {
    pub fn talks(&self) -> &'static str {
        self.pick("对话", "Conversations")
    }

    pub fn talks_count(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 段对话"),
            Lang::En if count == 1 => "1 conversation".to_string(),
            Lang::En => format!("{count} conversations"),
        }
    }

    pub fn talks_archived(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("已归档 {count} 段"),
            Lang::En => format!("{count} archived"),
        }
    }

    pub fn talks_reading(&self) -> &'static str {
        self.pick("正在读取对话…", "Reading the conversations…")
    }

    pub fn talks_none(&self) -> &'static str {
        self.pick("还没有对话：在「世界」页按 n 开一段", "No conversations yet: n on the World page opens one")
    }

    pub fn talks_none_archived(&self) -> &'static str {
        self.pick("没有已归档的对话", "No conversation is archived")
    }

    pub fn talks_key_archived(&self) -> &'static str {
        self.pick("看已归档", "the archived")
    }

    pub fn talks_key_going(&self) -> &'static str {
        self.pick("看全部对话", "those that go on")
    }

    pub fn talks_key_delete_all(&self) -> &'static str {
        self.pick("全部删除", "delete all")
    }

    pub fn talks_delete_all_title(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("删除列出的 {count} 段已归档对话？"),
            Lang::En => format!("Delete the {count} archived conversations listed?"),
        }
    }

    pub fn talks_delete_all_what(&self) -> &'static str {
        self.pick(
            "每一段都将从所有机器与设备中删除，无法恢复：对话与附件、各台机器上的命令与输出、智能体自己的记录、各设备上的副本。",
            "Each goes from every machine and device, for good: its messages and attachments, its commands and their output on every machine, its agent's own record, the copies on devices.",
        )
    }

    pub fn talks_deleted(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("已删除 {count} 段对话"),
            Lang::En if count == 1 => "1 conversation deleted".to_string(),
            Lang::En => format!("{count} conversations deleted"),
        }
    }

    // A text read by its lines where it is.

    pub fn lines_reading(&self) -> &'static str {
        self.pick("正在读取…", "Reading…")
    }

    pub fn lines_unreadable(&self) -> &'static str {
        self.pick("无法读取", "It could not be read")
    }

    /// A command's output while the command still runs.
    pub fn lines_running(&self) -> &'static str {
        self.pick("运行中", "running")
    }

    pub fn lines_over(&self) -> &'static str {
        self.pick("已结束", "ended")
    }

    pub fn lines_count(&self, lines: u64) -> String {
        match self.lang {
            Lang::Zh => format!("{lines} 行"),
            Lang::En if lines == 1 => "1 line".to_string(),
            Lang::En => format!("{lines} lines"),
        }
    }

    pub fn lines_earlier(&self) -> &'static str {
        self.pick("更早的行", "earlier lines")
    }
}
