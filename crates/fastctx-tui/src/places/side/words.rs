//! The words of the pages beside a conversation.

use crate::words::{Lang, Words};

impl Words {
    pub fn plan_title(&self) -> &'static str {
        self.pick("计划", "Plan")
    }

    /// Written by a conversation on a machine this reader does not see.
    pub fn plan_by_elsewhere(&self) -> &'static str {
        self.pick("别处的对话", "a conversation elsewhere")
    }

    pub fn plan_none(&self) -> &'static str {
        self.pick("这段对话还没有计划", "This conversation has no plan yet")
    }

    pub fn plan_reading(&self) -> &'static str {
        self.pick("正在读取计划…", "Reading the plan…")
    }

    pub fn plan_unreadable(&self) -> &'static str {
        self.pick("未能读取计划", "The plan could not be read")
    }

    pub fn plan_saving(&self) -> &'static str {
        self.pick("正在保存…", "Saving…")
    }

    pub fn plan_saved(&self) -> &'static str {
        self.pick("已保存为新的一版", "Saved as its next version")
    }

    pub fn plan_conflict(&self) -> &'static str {
        self.pick(
            "计划在别处已有新的一版；再保存一次将以这里的文字覆盖它",
            "The plan has a newer version from elsewhere; saving again writes this text over it",
        )
    }

    pub fn plan_key_write(&self) -> &'static str {
        self.pick("写计划", "write one")
    }

    pub fn plan_key_answer(&self) -> &'static str {
        self.pick("回答提问", "answer")
    }

    /// Over the questions a plan asks, where there are several.
    pub fn plan_asks(&self) -> &'static str {
        self.pick("计划里的提问", "The plan's questions")
    }

    pub fn plan_suggested(&self) -> &'static str {
        self.pick("建议", "suggested")
    }

    /// An answer to a question of the plan, as the user's words.
    pub fn plan_reply(&self, question: &str, option: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{question}：{option}"),
            Lang::En => format!("{question}: {option}"),
        }
    }

    pub fn plan_answering(&self) -> &'static str {
        self.pick("正在告诉对话…", "Telling the conversation…")
    }

    pub fn plan_answered(&self) -> &'static str {
        self.pick("已作为你的话发给对话", "Sent to the conversation as your words")
    }
}
