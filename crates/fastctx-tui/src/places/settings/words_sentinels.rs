//! The words of what watches for an account's conversations.

use fastctx_types::agent::ModelProtocol;

use super::sentinels::Line;
use crate::words::{Lang, Words};

impl Words {
    pub fn sentinels(&self) -> &'static str {
        self.pick("观测", "Sentinels")
    }

    pub fn sentinels_about(&self) -> &'static str {
        self.pick(
            "会话等待期间，由观测代为监视；目标让会话做到办成",
            "what watches while a conversation waits, and goals",
        )
    }

    /// What the settings' line says: which of the two are on.
    pub fn sentinels_summary(&self, sentinels: bool, goals: bool) -> String {
        let on = |on: bool| if on { self.kit_on() } else { self.kit_off() };
        match self.lang {
            Lang::Zh => format!("观测 {} · 目标 {}", on(sentinels), on(goals)),
            Lang::En => format!("sentinels {} · goals {}", on(sentinels).to_lowercase(), on(goals).to_lowercase()),
        }
    }

    pub fn sentinels_setting(&self, line: Line) -> &'static str {
        match line {
            Line::Sentinels => self.pick("观测", "Sentinels"),
            Line::Goals => self.pick("目标", "Goals"),
            Line::Home => self.pick("所在机器", "Where they live"),
            Line::Model => self.pick("模型", "Model"),
            Line::ModelKey => self.pick("模型密钥", "The model's key"),
            Line::Search => self.pick("搜索（可选）", "Search (optional)"),
            Line::SearchKey => self.pick("搜索密钥", "The search's key"),
            Line::Try => self.pick("测试", "Try them"),
            Line::All => self.sentinels_all(),
        }
    }

    pub fn sentinels_line(&self) -> &'static str {
        self.pick("会话等待期间，由观测代为监视", "a conversation that waits leaves one to watch for it")
    }

    pub fn sentinels_goals_line(&self) -> &'static str {
        self.pick("给会话定一句目标，开着就做到办成", "a conversation is held to one sentence until it is done")
    }

    pub fn sentinels_unset(&self) -> &'static str {
        self.pick("未设置", "not set")
    }

    pub fn sentinels_home_forbidden(&self) -> &'static str {
        self.pick("此账号无权使用该机器", "this account may not use that machine")
    }

    pub fn sentinels_home_offline(&self) -> &'static str {
        self.pick("该机器离线", "that machine is offline")
    }

    pub fn sentinels_home_old(&self) -> &'static str {
        self.pick("该机器的 Fastctx 版本过旧", "that machine's Fastctx is too old")
    }

    pub fn sentinels_home_unavailable(&self) -> &'static str {
        self.pick("该机器暂不可用", "that machine cannot be used now")
    }

    pub fn sentinels_no_homes(&self) -> &'static str {
        self.pick("没有可供观测所在的机器", "There is no machine they may live on.")
    }

    pub fn sentinels_protocol(&self, protocol: ModelProtocol) -> &'static str {
        match protocol {
            ModelProtocol::OpenAi => self.pick("OpenAI 兼容", "OpenAI-compatible"),
            ModelProtocol::Anthropic => self.pick("Anthropic 兼容", "Anthropic-compatible"),
        }
    }

    pub fn sentinels_protocol_label(&self) -> &'static str {
        self.pick("协议", "Protocol")
    }

    pub fn sentinels_endpoint(&self) -> &'static str {
        self.pick("地址", "Address")
    }

    pub fn sentinels_endpoint_hint(&self) -> &'static str {
        self.pick(
            "服务的基础地址或完整的接口地址，须为 https；两栏都留空即不设模型",
            "The provider's base address or its whole endpoint, over https. Both left empty, no model is set.",
        )
    }

    pub fn sentinels_model_name(&self) -> &'static str {
        self.pick("模型名", "Model's name")
    }

    pub fn sentinels_model_needed(&self) -> &'static str {
        self.pick("地址与模型名需一并填写", "The address and the model's name are written together.")
    }

    pub fn sentinels_key(&self) -> &'static str {
        self.pick("密钥", "Key")
    }

    pub fn sentinels_key_set(&self) -> &'static str {
        self.pick("已设置", "set")
    }

    pub fn sentinels_key_missing(&self) -> &'static str {
        self.pick("未设置", "not set")
    }

    pub fn sentinels_key_unknown(&self) -> &'static str {
        self.pick("未知", "not known")
    }

    pub fn sentinels_key_goes(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("只交给 {machine}"),
            Lang::En => format!("handed to {machine} alone"),
        }
    }

    pub fn sentinels_search_about(&self) -> &'static str {
        self.pick("让观测能查公开网页", "lets a sentinel look things up on the public web")
    }

    pub fn sentinels_search_endpoint(&self) -> &'static str {
        self.pick("Tavily 地址", "Tavily's address")
    }

    pub fn sentinels_search_hint(&self) -> &'static str {
        self.pick("留空即不设搜索", "Left empty, no search is set.")
    }

    pub fn sentinels_search_name(&self) -> &'static str {
        self.pick("搜索", "Search")
    }

    pub fn sentinels_saved(&self) -> &'static str {
        self.pick("已保存", "Saved")
    }

    pub fn sentinels_not_saved(&self) -> &'static str {
        self.pick("未能保存", "It could not be saved")
    }

    pub fn sentinels_try_what(&self) -> &'static str {
        self.pick(
            "由所在机器使用已保存的设置与密钥，向模型和搜索各发送一次请求",
            "the machine they live on asks the model and the search once each, as they are saved",
        )
    }

    pub fn sentinels_trying(&self) -> &'static str {
        self.pick("测试中…", "Trying…")
    }

    pub fn sentinels_worked(&self) -> &'static str {
        self.pick("可用", "works")
    }

    pub fn sentinels_failed(&self) -> &'static str {
        self.pick("不可用", "does not work")
    }

    pub fn sentinels_try_failed(&self) -> &'static str {
        self.pick("测试失败", "They could not be tried")
    }

    pub fn sentinels_seconds(&self, ms: u64) -> String {
        match self.lang {
            Lang::Zh => format!("{:.1} 秒", ms as f64 / 1000.0),
            Lang::En => format!("{:.1} s", ms as f64 / 1000.0),
        }
    }

    pub fn sentinels_all(&self) -> &'static str {
        self.pick("全部观测", "Every sentinel")
    }

    pub fn sentinels_all_about(&self) -> &'static str {
        self.pick("观测中的与已结束的，各醒来多少次", "those that watch and those that ended, and how often each woke")
    }

    // Every sentinel there is.

    pub fn watched_none(&self) -> &'static str {
        self.pick("尚无观测", "There are no sentinels yet.")
    }

    pub fn watched_watching(&self) -> &'static str {
        self.pick("观测中", "Watching")
    }

    pub fn watched_ended(&self) -> &'static str {
        self.pick("已结束", "Ended")
    }

    pub fn watched_unavailable(&self) -> &'static str {
        self.pick("部分观测所在的机器暂时无法访问", "Some machines sentinels live on cannot be reached now.")
    }

    pub fn watched_took(&self, wakes: u64, tokens: &str) -> String {
        match self.lang {
            Lang::Zh => format!("醒来 {wakes} 次 · {tokens} token"),
            Lang::En => format!("woke {wakes} times · {tokens} tokens"),
        }
    }

    pub fn watched_key_span(&self) -> &'static str {
        self.pick("7 天 / 30 天", "7 or 30 days")
    }

    pub fn watched_span(&self, days: i64) -> String {
        match self.lang {
            Lang::Zh => format!("近 {days} 天"),
            Lang::En => format!("the last {days} days"),
        }
    }
}
