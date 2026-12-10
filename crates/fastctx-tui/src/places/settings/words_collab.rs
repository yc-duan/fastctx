//! The words of an account's model collaboration.

use fastctx_types::collab_presets::Kind;

use super::collab::Setting;
use super::collab_preset::Part;
use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn collab(&self) -> &'static str {
        self.pick("模型协作", "Models working together")
    }

    pub(crate) fn collab_about(&self) -> &'static str {
        self.pick("智能体把一部分工作交给另一个模型", "agents hand a part of their work to another model")
    }

    /// What the settings' line says: on with how many presets, or off.
    pub(crate) fn collab_summary(&self, on: bool, presets: usize) -> String {
        match (self.lang, on) {
            (Lang::Zh, true) => format!("开 · {presets} 个预设"),
            (Lang::Zh, false) => "关".to_string(),
            (Lang::En, true) if presets == 1 => "On · 1 preset".to_string(),
            (Lang::En, true) => format!("On · {presets} presets"),
            (Lang::En, false) => "Off".to_string(),
        }
    }

    pub(crate) fn collab_setting(&self, setting: Setting) -> &'static str {
        match setting {
            Setting::On => self.collab(),
            Setting::Callers => self.collab_callers(),
            Setting::InAll => self.collab_in_all(),
            Setting::Rules => self.collab_rules_all(),
        }
    }

    pub(crate) fn collab_line(&self) -> &'static str {
        self.pick("智能体将需求交给同事完成", "an agent hands what it needs to a colleague")
    }

    pub(crate) fn collab_callers(&self) -> &'static str {
        self.pick("调用方", "Callers")
    }

    pub(crate) fn collab_callers_count(&self, count: usize) -> String {
        match (self.lang, count) {
            (Lang::Zh, 0) => "尚未选择".to_string(),
            (Lang::Zh, count) => format!("{count} 个登录"),
            (Lang::En, 0) => "none chosen".to_string(),
            (Lang::En, 1) => "1 login".to_string(),
            (Lang::En, count) => format!("{count} logins"),
        }
    }

    pub(crate) fn collab_callers_said(&self) -> &'static str {
        self.pick(
            "这些智能体的对话中将提供请同事的工具",
            "the conversations of these logins are given the tool that asks a colleague",
        )
    }

    pub(crate) fn collab_in_all(&self) -> &'static str {
        self.pick("每个会话合计同时最多", "At once in one conversation")
    }

    pub(crate) fn collab_in_all_said(&self) -> &'static str {
        self.pick(
            "同一会话请来的所有预设合计；超过此数时，新的请求等待其中一项完成后开始",
            "every preset a conversation asked, together; past it, a new one waits for one to end",
        )
    }

    pub(crate) fn collab_rules_all(&self) -> &'static str {
        self.pick("给所有预设的规则", "Rules for every preset")
    }

    pub(crate) fn collab_rules_hint(&self) -> &'static str {
        self.pick(
            "每次请求时附带，例如禁止事项、服务器的承载上限",
            "given with every asking: what is forbidden, what a server bears",
        )
    }

    pub(crate) fn collab_saved(&self) -> &'static str {
        self.pick(
            "已保存。已打开的 Codex 对话需重新连接后生效",
            "Saved. A Codex conversation already open takes it once it connects again.",
        )
    }

    pub(crate) fn collab_presets(&self) -> &'static str {
        self.pick("预设", "Presets")
    }

    pub(crate) fn collab_hub_old(&self) -> &'static str {
        self.pick(
            "中枢更新后，方可开关预设、使用探子与自定义预设",
            "Presets are turned on and off, and the scout and your own are used, once the hub is brought up to date.",
        )
    }

    pub(crate) fn collab_no_presets(&self) -> &'static str {
        self.pick("暂无预设", "There are no presets.")
    }

    pub(crate) fn collab_no_logins(&self) -> &'static str {
        self.pick("暂无可用的智能体", "No agent's login can be used yet.")
    }

    pub(crate) fn collab_kind(&self, kind: Kind) -> &'static str {
        match kind {
            Kind::Review => self.pick("研究与审查", "Review and research"),
            Kind::Scout => self.pick("探子", "Scout"),
            Kind::Own => self.pick("自定义", "Your own"),
        }
    }

    pub(crate) fn collab_kind_line(&self, kind: Kind) -> &'static str {
        match kind {
            Kind::Review => self.pick(
                "审代码与设计、查事实、试做法、写报告；独立完成，交回事实",
                "reviews code and designs, looks into facts, tries ways, writes reports; works apart and hands back facts",
            ),
            Kind::Scout => self.pick(
                "快而广的只读探查、定位与检索；交回带出处的结论",
                "quick, wide, reading only: finds and checks, and hands back what it saw with its sources",
            ),
            Kind::Own => self.pick("做什么、怎样做由你写下的规则决定", "what it does is in the rules you write for it"),
        }
    }

    pub(crate) fn collab_new(&self) -> &'static str {
        self.pick("新预设", "a new preset")
    }

    pub(crate) fn collab_off_title(&self) -> &'static str {
        self.pick("关闭模型协作？", "Turn models working together off?")
    }

    pub(crate) fn collab_off_what(&self) -> &'static str {
        self.pick(
            "智能体的对话中不再提供请同事的工具；此处设置保留，重新开启后恢复。",
            "Conversations are no longer given the tool that asks a colleague. What is set here is kept, and holds again once it is turned on.",
        )
    }

    pub(crate) fn collab_remove_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除预设 {name}？"),
            Lang::En => format!("Remove the preset {name}?"),
        }
    }

    pub(crate) fn collab_remove_what(&self) -> &'static str {
        self.pick(
            "其设置与文字一并删除；进行中的协作不受影响。",
            "Its settings and its texts go with it; colleagues at work are not changed.",
        )
    }

    pub(crate) fn collab_key_toggle(&self) -> &'static str {
        self.pick("开关", "on or off")
    }

    pub(crate) fn collab_key_remove(&self) -> &'static str {
        self.pick("移除", "remove")
    }

    pub(crate) fn collab_key_all(&self) -> &'static str {
        self.pick("全选", "all")
    }

    pub(crate) fn collab_key_none(&self) -> &'static str {
        self.pick("全不选", "none")
    }

    /// A login chosen that no machine tells now.
    pub(crate) fn collab_away(&self) -> &'static str {
        self.pick("未连接", "not reached")
    }

    // One preset.

    pub(crate) fn preset_line(&self, part: Part, kind: Kind) -> &'static str {
        match part {
            Part::Name => self.pick("名称", "Name"),
            Part::UseWhen => self.pick("使用时机", "When to ask it"),
            Part::Login => self.pick("登录", "Login"),
            Part::Model => self.pick("模型", "Model"),
            Part::Effort => self.pick("推理强度", "Reasoning"),
            Part::Screen => self.pick("操作屏幕", "Works the screen"),
            Part::AtOnce => self.pick("同时最多", "At once"),
            Part::Prompt => self.pick("给调用方的说明", "Told to its callers"),
            Part::Rules if kind == Kind::Own => self.pick("给它的规则", "Its rules"),
            Part::Rules => self.pick("附加规则", "Rules added"),
        }
    }

    pub(crate) fn preset_line_about(&self, part: Part) -> &'static str {
        match part {
            Part::Screen => self.pick("可操作该电脑的屏幕与浏览器", "it may work that computer's screen and browser"),
            Part::AtOnce => self.pick(
                "同一会话超过此数时，新的请求等待其中一项完成后开始",
                "past it in one conversation, a new one waits for one to end",
            ),
            _ => "",
        }
    }

    /// Said in place of when it is asked, where none is written: one of the
    /// World's says its own.
    pub(crate) fn preset_use_when_of(&self, kind: Kind) -> &'static str {
        match kind {
            Kind::Own => self.pick("未填写", "not written"),
            _ => self.pick("用预设自带的说明", "as the preset says of itself"),
        }
    }

    pub(crate) fn preset_name_rule(&self) -> &'static str {
        self.pick("小写字母、数字或连字符，至多 64 个", "Lower-case letters, digits or hyphens, 64 at most.")
    }

    pub(crate) fn preset_taken(&self) -> &'static str {
        self.pick("该名称已被使用", "A preset has that name already.")
    }

    pub(crate) fn preset_use_hint(&self) -> &'static str {
        self.pick("一句话，供调用它的模型选择", "One sentence the model asking goes by.")
    }

    pub(crate) fn preset_use_needed(&self) -> &'static str {
        self.pick("请填写使用时机", "Say when it is asked.")
    }

    pub(crate) fn preset_prompt_about(&self) -> &'static str {
        self.pick(
            "随请同事的工具交给调用它的模型：何时用、怎样用；留空保存即恢复为 Fastctx 自带的说明",
            "given with the tool to the model that asks: when and how. Saved empty, it is the text Fastctx carries again.",
        )
    }

    pub(crate) fn preset_rules_about(&self) -> &'static str {
        self.pick("附在此预设自带的规则之后", "given after the rules the preset carries")
    }

    pub(crate) fn preset_own_rules_about(&self) -> &'static str {
        self.pick("它做什么、怎样做、交回什么", "what it does, how, and what it hands back")
    }

    pub(crate) fn preset_prompt_worlds(&self) -> &'static str {
        self.pick("Fastctx 自带", "as Fastctx carries it")
    }

    pub(crate) fn preset_gone(&self) -> &'static str {
        self.pick("这个预设已不存在", "That preset is no more.")
    }
}
