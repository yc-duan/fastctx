//! The words of what is set for an account.

use super::Section;
use super::prefs::Line;
use super::prompt::Family;
use crate::words::{Lang, Words};

impl Words {
    pub fn settings(&self) -> &'static str {
        self.pick("设置", "Settings")
    }

    pub fn settings_account(&self) -> &'static str {
        self.pick("账号", "Account")
    }

    pub fn settings_alone(&self) -> &'static str {
        self.pick(
            "本机未加入网络：账号的设置在加入网络后可用",
            "This computer is on no network: what is set for an account is there once it joins one.",
        )
    }

    pub fn settings_talks(&self) -> &'static str {
        self.pick("对话", "Conversations")
    }

    pub fn settings_section(&self, section: Section) -> String {
        match (self.lang, section) {
            (Lang::Zh, Section::Claude) => "Claude 的模型与偏好".into(),
            (Lang::En, Section::Claude) => "Claude's model and preferences".into(),
            (Lang::Zh, Section::Codex) => "Codex 的模型与偏好".into(),
            (Lang::En, Section::Codex) => "Codex's model and preferences".into(),
            (_, Section::PromptClaude) => Family::Claude.file().into(),
            (_, Section::PromptCodex) => Family::Codex.file().into(),
            (Lang::Zh, Section::Notes) => "笔记".into(),
            (Lang::En, Section::Notes) => "Notes".into(),
        }
    }

    pub fn settings_about(&self, section: Section) -> &'static str {
        match section {
            Section::Claude | Section::Codex => {
                self.pick("新对话的默认模型、强度、上下文与其他偏好", "what a new conversation starts with")
            }
            Section::PromptClaude => self.pick("写给为你工作的 Claude", "written to every Claude that works for you"),
            Section::PromptCodex => self.pick(
                "写给为你工作的 Codex 与 Antigravity",
                "written to every Codex and Antigravity that works for you",
            ),
            Section::Notes => {
                self.pick("项目与对话的笔记，模型每轮读到它们的名单", "what conversations keep for later ones")
            }
        }
    }

    pub fn settings_older_hub(&self) -> &'static str {
        self.pick("本网络的中枢服务器需先升级", "The network's hub must be brought up to date first.")
    }

    /// How many keys of a host's table are set.
    pub fn settings_set_count(&self, count: usize) -> String {
        match (self.lang, count) {
            (Lang::Zh, 0) => "均为默认".to_string(),
            (Lang::Zh, count) => format!("已设 {count} 项"),
            (Lang::En, 0) => "all as the login has them".to_string(),
            (Lang::En, count) => format!("{count} set"),
        }
    }

    pub fn settings_prompt_size(&self, bytes: usize) -> String {
        match (self.lang, bytes) {
            (Lang::Zh, 0) => "未写".to_string(),
            (Lang::Zh, bytes) => format!("{bytes} 字节"),
            (Lang::En, 0) => "nothing written".to_string(),
            (Lang::En, bytes) => format!("{bytes} bytes"),
        }
    }

    // Notes, on or off for the account.

    pub fn notes_off_title(&self) -> &'static str {
        self.pick("关闭笔记？", "Turn notes off?")
    }

    pub fn notes_off_what(&self) -> &'static str {
        self.pick(
            "对话中的模型不再读取笔记，界面入口收起；已写的笔记全部保留，重新开启后恢复。",
            "Models in conversations read no notes, and the ways to them close. The notes written are all kept, and are there again once notes are turned on.",
        )
    }

    pub fn notes_on_said(&self) -> &'static str {
        self.pick(
            "笔记已开启：模型自下一轮起获取笔记列表",
            "Notes are on: models are given their list from the next turn.",
        )
    }

    pub fn notes_off_said(&self) -> &'static str {
        self.pick("笔记已关闭", "Notes are off.")
    }

    // A host's model and preferences.

    pub fn prefs_standard(&self) -> &'static str {
        self.pick("默认", "as the login has it")
    }

    pub fn prefs_standard_tip(&self) -> &'static str {
        self.pick("显示为「默认」的项使用此登录自身的设置", "A line not set here follows the login's own settings.")
    }

    pub fn prefs_context(&self) -> &'static str {
        self.pick("上下文", "Context")
    }

    pub fn prefs_other(&self) -> &'static str {
        self.pick("其他", "Other")
    }

    pub fn prefs_line(&self, line: Line) -> &'static str {
        match line {
            Line::Model => self.pick("默认模型", "Model"),
            Line::Effort => self.pick("推理强度", "Reasoning"),
            Line::Window => self.pick("上下文长度", "Context window"),
            Line::Compact => self.pick("压缩点", "Compacted at"),
            Line::Language => self.pick("回答的语言", "Language of answers"),
            Line::OutputStyle => self.pick("输出风格", "Output style"),
            Line::Summaries => self.pick("思考摘要", "Thinking summaries"),
            Line::Git => self.pick("Git 内置指引", "Built-in Git instructions"),
            Line::Attribution => self.pick("提交与 PR 署名", "Signing commits and PRs"),
            Line::ReasoningSummary => self.pick("推理摘要", "Reasoning summaries"),
            Line::Verbosity => self.pick("回答详略", "Verbosity"),
            Line::HideReasoning => self.pick("隐藏推理过程", "Hide reasoning"),
            Line::RawReasoning => self.pick("原始推理内容", "Raw reasoning"),
        }
    }

    /// A count of tokens as a window is sized.
    pub fn prefs_size(&self, tokens: u64) -> String {
        let trim = |value: f64| {
            let rounded = (value * 10.0).round() / 10.0;
            if rounded.fract() == 0.0 { format!("{rounded:.0}") } else { format!("{rounded:.1}") }
        };
        match self.lang {
            Lang::Zh => format!("{} 万", trim(tokens as f64 / 10_000.0)),
            Lang::En if tokens >= 1_000_000 => format!("{}M", trim(tokens as f64 / 1_000_000.0)),
            Lang::En => format!("{}K", trim(tokens as f64 / 1_000.0)),
        }
    }

    pub fn prefs_window_tip(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("对话上限 {size} token"),
            Lang::En => format!("a conversation holds {size} tokens at most"),
        }
    }

    pub fn prefs_compact_tip(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("达到 {size} token 时压缩"),
            Lang::En => format!("compacted at {size} tokens"),
        }
    }

    pub fn prefs_never(&self) -> &'static str {
        self.pick("不压缩", "Never")
    }

    pub fn prefs_never_tip(&self) -> &'static str {
        self.pick("不自动压缩", "not compacted by itself")
    }

    pub fn prefs_style_explanatory(&self) -> &'static str {
        self.pick("解释型", "Explanatory")
    }

    pub fn prefs_style_learning(&self) -> &'static str {
        self.pick("学习型", "Learning")
    }

    pub fn prefs_unsigned(&self) -> &'static str {
        self.pick("不署名", "Not signed")
    }

    pub fn prefs_summary_kind(&self, kind: &str) -> &'static str {
        match kind {
            "auto" => self.pick("自动", "Automatic"),
            "concise" => self.pick("简短", "Concise"),
            "detailed" => self.pick("详细", "Detailed"),
            _ => self.pick("不要", "None"),
        }
    }

    pub fn prefs_verbosity_kind(&self, kind: &str) -> &'static str {
        match kind {
            "low" => self.pick("简", "Low"),
            "medium" => self.pick("中", "Medium"),
            _ => self.pick("详", "High"),
        }
    }

    pub fn prefs_language_hint(&self) -> &'static str {
        self.pick("留空为默认", "Nothing written follows the login's own setting.")
    }

    pub fn prefs_no_models(&self) -> &'static str {
        self.pick("尚无电脑报告可用模型", "No computer has told the models there are yet.")
    }

    pub fn prefs_saved(&self) -> &'static str {
        self.pick(
            "已保存。新对话立即生效；已打开的对话在下次唤醒时生效",
            "Saved. A new conversation starts with it; one already open takes it the next time it wakes.",
        )
    }

    pub fn prefs_save_failed(&self) -> &'static str {
        self.pick("保存失败", "It could not be saved")
    }

    // The prompt every agent of a family reads.

    pub fn prompt_reaches(&self, family: Family) -> &'static str {
        match family {
            Family::Claude => self.pick(
                "为你工作的 Claude 均会读取；运行中的对话在下次调用 Fastctx 工具时生效",
                "Every Claude that works for you reads it; a conversation under way takes it the next time it uses a Fastctx tool.",
            ),
            Family::Codex => self.pick(
                "为你工作的 Codex 与 Antigravity 均会读取；运行中的对话在下次调用 Fastctx 工具时生效",
                "Every Codex and Antigravity that works for you reads it; a conversation under way takes it the next time it uses a Fastctx tool.",
            ),
        }
    }

    pub fn prompt_saved(&self, family: Family) -> &'static str {
        match family {
            Family::Claude => self.pick("已保存 CLAUDE.md", "CLAUDE.md is saved."),
            Family::Codex => self.pick("已保存 AGENTS.md", "AGENTS.md is saved."),
        }
    }

    pub fn prompt_older_hub(&self) -> &'static str {
        self.pick(
            "本网络的中枢服务器需先升级，才能分别设置 CLAUDE.md 与 AGENTS.md",
            "The network's hub must be brought up to date before CLAUDE.md and AGENTS.md are set apart.",
        )
    }

    pub fn prompt_none(&self) -> &'static str {
        self.pick("尚未写下内容：按 e 开始写", "Nothing is written yet: e begins.")
    }
}
