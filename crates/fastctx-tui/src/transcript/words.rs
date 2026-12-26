//! The words of a step in a conversation: what it does, as it is done,
//! being done, or failed, the same as the graphical interface says them.

use super::step::{Act, Tense};
use crate::words::{Lang, Words};

impl Words {
    /// What a step does, in its tense.
    pub(crate) fn act(&self, act: Act, tense: Tense) -> &'static str {
        let (zh, en): ([&'static str; 3], [&'static str; 3]) = match act {
            Act::Read => (["读取", "读取中", "读取失败"], ["Read", "Reading", "Read failed"]),
            Act::Edit => (["修改", "修改中", "修改失败"], ["Edited", "Editing", "Edit failed"]),
            Act::Create => (["新建", "新建中", "新建失败"], ["Created", "Creating", "Create failed"]),
            Act::Delete => (["删除", "删除中", "删除失败"], ["Deleted", "Deleting", "Delete failed"]),
            Act::Move => (["移动", "移动中", "移动失败"], ["Moved", "Moving", "Move failed"]),
            Act::Write => (["写入", "写入中", "写入失败"], ["Wrote", "Writing", "Write failed"]),
            Act::Command => (["运行", "运行中", "命令失败"], ["Ran", "Running", "Command failed"]),
            Act::Search => (["搜索", "搜索中", "搜索失败"], ["Searched", "Searching", "Search failed"]),
            Act::GenerateImage => (
                ["生成图片", "正在生成图片", "图片生成失败"],
                ["Generated an image", "Generating an image", "Image generation failed"],
            ),
            Act::GenerateSound => (
                ["生成音频", "正在生成音频", "音频生成失败"],
                ["Generated audio", "Generating audio", "Audio generation failed"],
            ),
            Act::FetchSound => (
                ["取回音频", "正在取回音频", "音频取回失败"],
                ["Retrieved audio", "Retrieving audio", "Audio retrieval failed"],
            ),
            Act::Image => (["看图", "查看中", "查看失败"], ["Viewed", "Viewing image", "Image failed"]),
            Act::Ask => (["调用", "调用中", "调用失败"], ["Called", "Calling", "Call failed"]),
            Act::Message => (["发送", "发送中", "发送失败"], ["Sent", "Sending", "Message failed"]),
            Act::Fetch => (["获取", "获取中", "获取失败"], ["Fetched", "Fetching", "Fetch failed"]),
            Act::WebSearch => {
                (["网页搜索", "搜索中", "搜索失败"], ["Searched the web", "Searching the web", "Web search failed"])
            }
            Act::Tasks => (["待办", "更新中", "更新失败"], ["Tasks", "Updating tasks", "Tasks failed"]),
            Act::Delegate => (["委派", "委派中", "委派失败"], ["Delegated", "Delegating", "Delegation failed"]),
            Act::Wait => (["等待", "等待中", "等待失败"], ["Waited", "Waiting", "Wait failed"]),
            Act::Stop => (["停止", "停止中", "停止失败"], ["Stopped", "Stopping", "Stop failed"]),
            Act::Resume => (["唤回", "唤回中", "唤回失败"], ["Resumed", "Resuming", "Resume failed"]),
            Act::List => (["查看", "查看中", "查看失败"], ["Listed", "Listing", "List failed"]),
            Act::Reflex => {
                (["设定巡检", "正在设定巡检", "巡检设定失败"], ["Set a check", "Setting a check", "Check failed"])
            }
        };
        let at = match tense {
            Tense::Done => 0,
            Tense::Running => 1,
            Tense::Failed => 2,
        };
        match self.lang {
            Lang::Zh => zh[at],
            Lang::En => en[at],
        }
    }

    /// A tool that goes by its own name, failed.
    pub(crate) fn act_failed(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{name} 失败"),
            Lang::En => format!("{name} failed"),
        }
    }

    /// How many lines a step read.
    pub(crate) fn lines_read(&self, lines: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{lines} 行"),
            Lang::En if lines == 1 => "1 line".to_string(),
            Lang::En => format!("{lines} lines"),
        }
    }

    /// The name of how full a session's context is, before its bar.
    pub(crate) fn context(&self) -> &'static str {
        self.pick("上下文", "context")
    }
}
