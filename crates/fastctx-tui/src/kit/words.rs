//! The words of the parts every page shares.

use crate::words::Words;

impl Words {
    pub(crate) fn kit_choose(&self) -> &'static str {
        self.pick("选择", "choose")
    }

    pub(crate) fn kit_move(&self) -> &'static str {
        self.pick("移动", "move")
    }

    pub(crate) fn kit_close(&self) -> &'static str {
        self.pick("关闭", "close")
    }

    pub(crate) fn kit_cancel(&self) -> &'static str {
        self.pick("取消", "cancel")
    }

    pub(crate) fn kit_confirm(&self) -> &'static str {
        self.pick("确认", "confirm")
    }

    pub(crate) fn kit_none_found(&self) -> &'static str {
        self.pick("没有找到", "Nothing found")
    }

    pub(crate) fn kit_find(&self) -> &'static str {
        self.pick("输入以筛选", "Type to narrow")
    }

    /// Said while what was confirmed is being done.
    pub(crate) fn kit_working(&self) -> &'static str {
        self.pick("正在处理…", "Working…")
    }

    /// What must be typed before something grave is done.
    pub(crate) fn kit_type_to_confirm(&self, name: &str) -> String {
        match self.lang {
            crate::words::Lang::Zh => format!("输入「{name}」以确认"),
            crate::words::Lang::En => format!("Type “{name}” to confirm"),
        }
    }

    pub(crate) fn kit_next_field(&self) -> &'static str {
        self.pick("下一栏", "next field")
    }

    pub(crate) fn kit_change(&self) -> &'static str {
        self.pick("更改", "change")
    }

    pub(crate) fn kit_tick(&self) -> &'static str {
        self.pick("勾选", "tick")
    }

    pub(crate) fn kit_save(&self) -> &'static str {
        self.pick("保存", "save")
    }

    pub(crate) fn kit_back(&self) -> &'static str {
        self.pick("返回", "back")
    }

    pub(crate) fn kit_on(&self) -> &'static str {
        self.pick("开", "On")
    }

    pub(crate) fn kit_off(&self) -> &'static str {
        self.pick("关", "Off")
    }

    pub(crate) fn kit_required(&self, field: &str) -> String {
        match self.lang {
            crate::words::Lang::Zh => format!("请填写{field}"),
            crate::words::Lang::En => format!("{field} is needed"),
        }
    }

    // A text read (`kit/viewer.rs`).

    pub(crate) fn viewer_find(&self) -> &'static str {
        self.pick("查找", "find")
    }

    pub(crate) fn viewer_line(&self) -> &'static str {
        self.pick("跳到行", "go to line")
    }

    pub(crate) fn viewer_fold(&self) -> &'static str {
        self.pick("折行", "fold lines")
    }

    pub(crate) fn viewer_unfold(&self) -> &'static str {
        self.pick("不折行", "unfold lines")
    }

    /// Where the view is in the text.
    pub(crate) fn viewer_at(&self, line: usize, lines: usize) -> String {
        match self.lang {
            crate::words::Lang::Zh => format!("第 {line} 行，共 {lines} 行"),
            crate::words::Lang::En => format!("Line {line} of {lines}"),
        }
    }

    pub(crate) fn viewer_found(&self, at: usize, of: usize) -> String {
        match self.lang {
            crate::words::Lang::Zh => format!("第 {at} 处，共 {of} 行有"),
            crate::words::Lang::En => format!("{at} of {of} lines"),
        }
    }

    pub(crate) fn viewer_no_line(&self, lines: usize) -> String {
        match self.lang {
            crate::words::Lang::Zh => format!("行号在 1 到 {lines} 之间"),
            crate::words::Lang::En => format!("Lines run from 1 to {lines}"),
        }
    }

    // Words put on the clipboard (`kit/copy.rs`).

    pub(crate) fn copied_here(&self) -> &'static str {
        self.pick("已复制", "Copied")
    }

    /// Handed to the terminal, which gives no answer.
    pub(crate) fn copied_terminal(&self) -> &'static str {
        self.pick("已交给终端复制", "Handed to the terminal to copy")
    }

    pub(crate) fn not_copied(&self) -> &'static str {
        self.pick("未能复制", "Could not be copied")
    }

    pub(crate) fn key_copy(&self) -> &'static str {
        self.pick("复制", "copy")
    }

    /// The groups of the palette.
    pub(crate) fn palette_here(&self) -> &'static str {
        self.pick("这一页", "This page")
    }

    pub(crate) fn palette_places(&self) -> &'static str {
        self.pick("地方", "Places")
    }

    pub(crate) fn palette_talks(&self) -> &'static str {
        self.pick("对话", "Conversations")
    }

    pub(crate) fn palette_archived(&self) -> &'static str {
        self.pick("已归档的对话", "Archived conversations")
    }

    /// What leaving the interface now would drop.
    pub(crate) fn leaving_what(&self) -> &'static str {
        self.pick(
            "这一页上写下的内容还没有保存，退出后不会保留。",
            "What was written on this page is not saved, and leaving drops it.",
        )
    }

    /// The keys every place shares, said at a place's foot.
    pub(crate) fn key_places(&self) -> &'static str {
        self.pick("换页", "places")
    }

    pub(crate) fn key_palette(&self) -> &'static str {
        self.pick("查找与命令", "find and do")
    }

    /// Asked before leaving words that were written and not saved.
    pub(crate) fn kit_discard_title(&self) -> &'static str {
        self.pick("放弃未保存的修改？", "Discard unsaved changes?")
    }

    pub(crate) fn kit_discard(&self) -> &'static str {
        self.pick("放弃", "discard")
    }

    // A text read and written in place.

    pub(crate) fn kit_edit(&self) -> &'static str {
        self.pick("编辑", "edit")
    }

    pub(crate) fn kit_outside(&self) -> &'static str {
        self.pick("用自己的编辑器", "your own editor")
    }

    pub(crate) fn kit_too_long(&self) -> &'static str {
        self.pick("太长了", "It is too long.")
    }

    /// How many bytes are written of those it may hold.
    pub(crate) fn kit_size(&self, used: usize, most: usize) -> String {
        format!("{used} / {most}")
    }

    // Choosing a folder.

    /// The line that takes the folder listed itself.
    pub(crate) fn folders_this(&self) -> &'static str {
        self.pick("选用此文件夹", "Use this folder")
    }

    /// The line that takes the machine with no folder named.
    pub(crate) fn folders_whole(&self) -> &'static str {
        self.pick("不指定文件夹", "No folder: the whole computer")
    }

    /// Said where the folders listed are those a choice starts from.
    pub(crate) fn folders_start(&self) -> &'static str {
        self.pick("从这些位置开始", "Start from one of these")
    }

    pub(crate) fn folders_empty(&self) -> &'static str {
        self.pick("没有可见文件或文件夹", "No visible files or folders")
    }

    pub(crate) fn folders_legacy(&self) -> &'static str {
        self.pick("旧版只能列出文件夹，按 o 可直接输入文件路径", "Older computer. Use o to open a file by path.")
    }

    pub(crate) fn folders_retry(&self) -> &'static str {
        self.pick("重读目录", "Reload folder")
    }

    pub(crate) fn folders_none(&self) -> &'static str {
        self.pick("这里没有文件夹", "No folders here")
    }

    pub(crate) fn folders_more(&self) -> &'static str {
        self.pick("更多…", "more…")
    }

    pub(crate) fn folders_key_open(&self) -> &'static str {
        self.pick("进入", "open")
    }

    pub(crate) fn folders_key_take(&self) -> &'static str {
        self.pick("选用所指的文件夹", "use the one pointed at")
    }

    pub(crate) fn folders_key_up(&self) -> &'static str {
        self.pick("上一级", "up")
    }

    pub(crate) fn folders_key_hidden(&self) -> &'static str {
        self.pick("隐藏项目", "hidden items")
    }
}
