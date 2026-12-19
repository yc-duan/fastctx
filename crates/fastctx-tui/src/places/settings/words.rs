//! The words of what is set for an account.

use super::Section;
use super::prefs::Line;
use super::prompt::Family;
use super::subagent::Part;
use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn settings(&self) -> &'static str {
        self.pick("设置", "Settings")
    }

    pub(crate) fn settings_account(&self) -> &'static str {
        self.pick("账号", "Account")
    }

    pub(crate) fn settings_alone(&self) -> &'static str {
        self.pick(
            "本机未加入网络：账号的设置在加入网络后可用",
            "This computer is on no network: what is set for an account is there once it joins one.",
        )
    }

    pub(crate) fn settings_talks(&self) -> &'static str {
        self.pick("对话", "Conversations")
    }

    pub(crate) fn settings_section(&self, section: Section) -> String {
        match (self.lang, section) {
            (Lang::Zh, Section::Claude) => "Claude 的模型与偏好".into(),
            (Lang::En, Section::Claude) => "Claude's model and preferences".into(),
            (_, Section::Antigravity) => {
                self.pick("Antigravity 的模型与偏好", "Antigravity model and preferences").into()
            }
            (Lang::Zh, Section::Codex) => "Codex 的模型与偏好".into(),
            (Lang::En, Section::Codex) => "Codex's model and preferences".into(),
            (_, Section::PromptClaude) => Family::Claude.file().into(),
            (_, Section::PromptCodex) => Family::Codex.file().into(),
            (Lang::Zh, Section::Subagents) => "子代理".into(),
            (Lang::En, Section::Subagents) => "Subagents".into(),
            (_, Section::Collab) => self.collab().into(),
            (Lang::Zh, Section::Skills) => "技能".into(),
            (Lang::En, Section::Skills) => "Skills".into(),
            (_, Section::Mcp) => "MCP".into(),
            (_, Section::Tasks) => self.pick("目标与计划", "Goals and plans").into(),
            (Lang::Zh, Section::Notes) => "经典笔记".into(),
            (Lang::En, Section::Notes) => "Classic notes".into(),
        }
    }

    pub(crate) fn settings_about(&self, section: Section) -> &'static str {
        match section {
            Section::Antigravity => {
                self.pick("新对话的模型、思考强度和模式", "Model, thinking level and mode for new conversations")
            }
            Section::Claude | Section::Codex => {
                self.pick("新对话的默认模型、强度、上下文与其他偏好", "what a new conversation starts with")
            }
            Section::PromptClaude => self.pick("写给为你工作的 Claude", "written to every Claude that works for you"),
            Section::PromptCodex => self.pick(
                "写给为你工作的 Codex 与 Antigravity",
                "written to every Codex and Antigravity that works for you",
            ),
            Section::Subagents => self.subagents_about(),
            Section::Collab => self.collab_about(),
            Section::Skills => self.pick(
                "给对话按需读取的做事方法，在此账号的各台电脑间同步",
                "ways of doing kinds of work, read when needed, kept alike on the account's computers",
            ),
            Section::Mcp => self.mcp_about(),
            Section::Tasks => self.pick(
                "设置目标复核和计划概览。每项可单独选择电脑、登录和模型。",
                "Set up goal review and plan summaries. Choose a computer, login and model separately for each.",
            ),
            Section::Notes => {
                self.pick("项目与对话的笔记，模型每轮读到它们的名单", "what conversations keep for later ones")
            }
        }
    }

    pub(crate) fn settings_older_hub(&self) -> &'static str {
        self.pick("本网络的中枢服务器需先升级", "The network's hub must be brought up to date first.")
    }

    /// How many keys of a host's table are set.
    pub(crate) fn settings_set_count(&self, count: usize) -> String {
        match (self.lang, count) {
            (Lang::Zh, 0) => "均为默认".to_string(),
            (Lang::Zh, count) => format!("已设 {count} 项"),
            (Lang::En, 0) => "all as the login has them".to_string(),
            (Lang::En, count) => format!("{count} set"),
        }
    }

    pub(crate) fn settings_prompt_size(&self, bytes: usize) -> String {
        match (self.lang, bytes) {
            (Lang::Zh, 0) => "未写".to_string(),
            (Lang::Zh, bytes) => format!("{bytes} 字节"),
            (Lang::En, 0) => "nothing written".to_string(),
            (Lang::En, bytes) => format!("{bytes} bytes"),
        }
    }

    // Notes, on or off for the account.

    pub(crate) fn notes_off_title(&self) -> &'static str {
        self.pick("关闭笔记？", "Turn notes off?")
    }

    pub(crate) fn notes_off_what(&self) -> &'static str {
        self.pick(
            "对话中的模型不再读取笔记，界面入口收起；已写的笔记全部保留，重新开启后恢复。",
            "Models in conversations read no notes, and the ways to them close. The notes written are all kept, and are there again once notes are turned on.",
        )
    }

    pub(crate) fn notes_on_said(&self) -> &'static str {
        self.pick(
            "笔记已开启：模型自下一轮起获取笔记列表",
            "Notes are on: models are given their list from the next turn.",
        )
    }

    pub(crate) fn notes_off_said(&self) -> &'static str {
        self.pick("笔记已关闭", "Notes are off.")
    }

    // A host's model and preferences.

    pub(crate) fn prefs_standard(&self) -> &'static str {
        self.pick("默认", "as the login has it")
    }

    pub(crate) fn prefs_standard_tip(&self) -> &'static str {
        self.pick("显示为「默认」的项使用此登录自身的设置", "A line not set here follows the login's own settings.")
    }

    pub(crate) fn prefs_context(&self) -> &'static str {
        self.pick("上下文", "Context")
    }

    pub(crate) fn prefs_other(&self) -> &'static str {
        self.pick("其他", "Other")
    }

    pub(crate) fn prefs_line(&self, line: Line) -> &'static str {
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
            Line::Mode => self.pick("启动模式", "Startup mode"),
            Line::ReasoningSummary => self.pick("推理摘要", "Reasoning summaries"),
            Line::Verbosity => self.pick("回答详略", "Verbosity"),
            Line::HideReasoning => self.pick("隐藏推理过程", "Hide reasoning"),
            Line::RawReasoning => self.pick("原始推理内容", "Raw reasoning"),
        }
    }

    /// A count of tokens as a window is sized.
    pub(crate) fn prefs_size(&self, tokens: u64) -> String {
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

    pub(crate) fn prefs_window_tip(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("对话上限 {size} token"),
            Lang::En => format!("a conversation holds {size} tokens at most"),
        }
    }

    pub(crate) fn prefs_compact_tip(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("达到 {size} token 时压缩"),
            Lang::En => format!("compacted at {size} tokens"),
        }
    }

    pub(crate) fn prefs_never(&self) -> &'static str {
        self.pick("不压缩", "Never")
    }

    pub(crate) fn prefs_never_tip(&self) -> &'static str {
        self.pick("不自动压缩", "not compacted by itself")
    }

    pub(crate) fn prefs_style_explanatory(&self) -> &'static str {
        self.pick("解释型", "Explanatory")
    }

    pub(crate) fn prefs_style_learning(&self) -> &'static str {
        self.pick("学习型", "Learning")
    }

    pub(crate) fn prefs_unsigned(&self) -> &'static str {
        self.pick("不署名", "Not signed")
    }

    pub(crate) fn prefs_summary_kind(&self, kind: &str) -> &'static str {
        match kind {
            "auto" => self.pick("自动", "Automatic"),
            "concise" => self.pick("简短", "Concise"),
            "detailed" => self.pick("详细", "Detailed"),
            _ => self.pick("不要", "None"),
        }
    }

    pub(crate) fn prefs_verbosity_kind(&self, kind: &str) -> &'static str {
        match kind {
            "low" => self.pick("简", "Low"),
            "medium" => self.pick("中", "Medium"),
            _ => self.pick("详", "High"),
        }
    }

    pub(crate) fn prefs_language_hint(&self) -> &'static str {
        self.pick("留空为默认", "Nothing written follows the login's own setting.")
    }

    pub(crate) fn prefs_no_models(&self) -> &'static str {
        self.pick("尚无电脑报告可用模型", "No computer has told the models there are yet.")
    }

    pub(crate) fn prefs_saved(&self) -> &'static str {
        self.pick(
            "已保存。新对话立即生效；已打开的对话在下次唤醒时生效",
            "Saved. A new conversation starts with it; one already open takes it the next time it wakes.",
        )
    }

    pub(crate) fn prefs_save_failed(&self) -> &'static str {
        self.pick("保存失败", "It could not be saved")
    }

    // The prompt every agent of a family reads.

    pub(crate) fn prompt_reaches(&self, family: Family) -> &'static str {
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

    pub(crate) fn prompt_saved(&self, family: Family) -> &'static str {
        match family {
            Family::Claude => self.pick("已保存 CLAUDE.md", "CLAUDE.md is saved."),
            Family::Codex => self.pick("已保存 AGENTS.md", "AGENTS.md is saved."),
        }
    }

    pub(crate) fn prompt_older_hub(&self) -> &'static str {
        self.pick(
            "本网络的中枢服务器需先升级，才能分别设置 CLAUDE.md 与 AGENTS.md",
            "The network's hub must be brought up to date before CLAUDE.md and AGENTS.md are set apart.",
        )
    }

    pub(crate) fn prompt_none(&self) -> &'static str {
        self.pick("尚未写下内容：按 e 开始写", "Nothing is written yet: e begins.")
    }

    // Claude's subagents.

    pub(crate) fn subagents(&self) -> &'static str {
        self.pick("子代理", "Subagents")
    }

    pub(crate) fn subagents_about(&self) -> &'static str {
        self.pick("Claude 对话可派发的子代理，与写给主代理的须知", "the agents a Claude conversation hands work to")
    }

    pub(crate) fn subagents_count(&self, count: usize, own: bool) -> String {
        match (self.lang, own) {
            (Lang::Zh, true) => format!("{count} 个"),
            (Lang::Zh, false) => format!("{count} 个 · 默认"),
            (Lang::En, true) => format!("{count}"),
            (Lang::En, false) => format!("{count}, as Fastctx carries them"),
        }
    }

    pub(crate) fn subagents_defaults(&self) -> &'static str {
        self.pick(
            "默认：Fastctx 内置的一套，随版本更新；任一处修改后即成为自定义设置",
            "As Fastctx carries them: the set follows its releases, and the first change makes it your own.",
        )
    }

    pub(crate) fn subagents_none(&self) -> &'static str {
        self.pick("暂无子代理", "There are no subagents.")
    }

    pub(crate) fn subagents_older_hub(&self) -> &'static str {
        self.pick(
            "本网络的中枢服务器需先升级，才能设置子代理",
            "The network's hub must be brought up to date before subagents are set.",
        )
    }

    pub(crate) fn subagents_takes_effect(&self) -> &'static str {
        self.pick(
            "已保存。自下一轮起生效；运行中的子代理不受影响",
            "Saved. It holds from the next turn; subagents at work are not changed.",
        )
    }

    pub(crate) fn subagents_instructions(&self) -> &'static str {
        self.pick("须知", "Instructions")
    }

    pub(crate) fn subagents_instructions_about(&self) -> &'static str {
        self.pick("写给主代理：何时派发子代理、如何分工", "written to the main agent: when to hand work out, and how")
    }

    pub(crate) fn subagents_reset(&self) -> &'static str {
        self.pick("恢复默认", "as Fastctx carries them")
    }

    pub(crate) fn subagents_reset_title(&self) -> &'static str {
        self.pick("恢复默认？", "Set them as Fastctx carries them?")
    }

    pub(crate) fn subagents_reset_what(&self) -> &'static str {
        self.pick(
            "子代理与须知将恢复为 Fastctx 内置版本，已有修改不再保留。",
            "The subagents and the instructions become the ones Fastctx carries; what was changed is not kept.",
        )
    }

    pub(crate) fn subagent_new(&self) -> &'static str {
        self.pick("新的子代理", "a new subagent")
    }

    pub(crate) fn subagent_remove(&self) -> &'static str {
        self.pick("删除", "delete")
    }

    pub(crate) fn subagent_remove_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("删除 {name}？"),
            Lang::En => format!("Delete {name}?"),
        }
    }

    pub(crate) fn subagent_remove_what(&self) -> &'static str {
        self.pick(
            "此后的对话不再派发；运行中的将继续完成。",
            "Conversations hand it no more work; one at work goes on to its end.",
        )
    }

    pub(crate) fn subagent_gone(&self) -> &'static str {
        self.pick("这个子代理已不存在", "That subagent is no more.")
    }

    pub(crate) fn subagent_inherit(&self) -> &'static str {
        self.pick("跟随对话", "as the conversation")
    }

    pub(crate) fn subagent_taken(&self) -> &'static str {
        self.pick("名称已存在", "A subagent has that name already.")
    }

    pub(crate) fn subagent_name_rule(&self) -> &'static str {
        self.pick(
            "只用英文字母、数字、下划线和连字符，最多 64 个，不以连字符开头",
            "Letters, digits, underscores and hyphens, 64 at most, not beginning with a hyphen.",
        )
    }

    pub(crate) fn subagent_description_hint(&self) -> &'static str {
        self.pick("主代理凭它判断何时派发", "The main agent goes by it to tell when to hand work to this one.")
    }

    pub(crate) fn subagent_description_needed(&self) -> &'static str {
        self.pick("请说明派发时机", "Say when work is handed to it.")
    }

    pub(crate) fn subagent_turns_rule(&self) -> &'static str {
        self.pick("填一个正整数；留空为不限", "A whole number above zero; nothing is no limit.")
    }

    pub(crate) fn subagent_tools_hint(&self) -> &'static str {
        self.pick(
            "用逗号分开，如 Read, Grep, Bash；留空为不限定",
            "With commas between, as Read, Grep, Bash; nothing names none.",
        )
    }

    /// What a list of tools comes to with none named: every tool, or none
    /// held back.
    pub(crate) fn subagent_tools_all(&self, allowed: bool) -> &'static str {
        if allowed { self.pick("全部工具", "every tool") } else { self.pick("无", "none") }
    }

    pub(crate) fn subagent_prompt_about(&self) -> &'static str {
        self.pick("这个子代理每次被派发时读到的提示词", "what this subagent is told each time work is handed to it")
    }

    pub(crate) fn subagent_line(&self, part: Part) -> &'static str {
        match part {
            Part::Name => self.pick("名字", "Name"),
            Part::Description => self.pick("用途", "What it is for"),
            Part::Model => self.pick("模型", "Model"),
            Part::Effort => self.pick("强度", "Reasoning"),
            Part::Tools => self.pick("仅用这些工具", "Only these tools"),
            Part::Disallowed => self.pick("不用这些工具", "Never these tools"),
            Part::MaxTurns => self.pick("最多轮数", "Turns at most"),
            Part::Background => self.pick("在后台跑", "Runs in the background"),
            Part::ClaudeMd => self.pick("读 CLAUDE.md", "Reads CLAUDE.md"),
            Part::Prompt => self.pick("提示词", "Prompt"),
        }
    }
}
