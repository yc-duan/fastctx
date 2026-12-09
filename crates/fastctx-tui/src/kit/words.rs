//! The words of the parts every page shares.

use crate::words::Words;

impl Words {
    pub fn kit_choose(&self) -> &'static str {
        self.pick("选择", "choose")
    }

    pub fn kit_move(&self) -> &'static str {
        self.pick("移动", "move")
    }

    pub fn kit_close(&self) -> &'static str {
        self.pick("关闭", "close")
    }

    pub fn kit_cancel(&self) -> &'static str {
        self.pick("取消", "cancel")
    }

    pub fn kit_confirm(&self) -> &'static str {
        self.pick("确认", "confirm")
    }

    pub fn kit_none_found(&self) -> &'static str {
        self.pick("没有找到", "Nothing found")
    }

    pub fn kit_find(&self) -> &'static str {
        self.pick("输入以筛选", "Type to narrow")
    }

    /// Said while what was confirmed is being done.
    pub fn kit_working(&self) -> &'static str {
        self.pick("正在处理…", "Working…")
    }

    /// What must be typed before something grave is done.
    pub fn kit_type_to_confirm(&self, name: &str) -> String {
        match self.lang {
            crate::words::Lang::Zh => format!("输入「{name}」以确认"),
            crate::words::Lang::En => format!("Type “{name}” to confirm"),
        }
    }

    pub fn kit_next_field(&self) -> &'static str {
        self.pick("下一栏", "next field")
    }

    pub fn kit_change(&self) -> &'static str {
        self.pick("更改", "change")
    }

    pub fn kit_tick(&self) -> &'static str {
        self.pick("勾选", "tick")
    }

    pub fn kit_save(&self) -> &'static str {
        self.pick("保存", "save")
    }

    pub fn kit_back(&self) -> &'static str {
        self.pick("返回", "back")
    }

    pub fn kit_on(&self) -> &'static str {
        self.pick("开", "On")
    }

    pub fn kit_off(&self) -> &'static str {
        self.pick("关", "Off")
    }

    pub fn kit_required(&self, field: &str) -> String {
        match self.lang {
            crate::words::Lang::Zh => format!("请填写{field}"),
            crate::words::Lang::En => format!("{field} is needed"),
        }
    }

    /// The groups of the palette.
    pub fn palette_here(&self) -> &'static str {
        self.pick("这一页", "This page")
    }

    pub fn palette_places(&self) -> &'static str {
        self.pick("地方", "Places")
    }

    pub fn palette_talks(&self) -> &'static str {
        self.pick("对话", "Conversations")
    }

    /// What leaving the interface now would drop.
    pub fn leaving_what(&self) -> &'static str {
        self.pick(
            "这一页上写下的内容还没有保存，退出后不会保留。",
            "What was written on this page is not saved, and leaving drops it.",
        )
    }

    /// The keys every place shares, said at a place's foot.
    pub fn key_places(&self) -> &'static str {
        self.pick("换页", "places")
    }

    pub fn key_palette(&self) -> &'static str {
        self.pick("查找与命令", "find and do")
    }

    /// Asked before leaving words that were written and not saved.
    pub fn kit_discard_title(&self) -> &'static str {
        self.pick("放弃未保存的修改？", "Discard unsaved changes?")
    }

    pub fn kit_discard(&self) -> &'static str {
        self.pick("放弃", "discard")
    }
}
