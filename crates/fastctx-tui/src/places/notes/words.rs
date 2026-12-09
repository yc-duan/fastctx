//! The words of the notes.

use crate::words::{Lang, Words};

impl Words {
    pub fn notes(&self) -> &'static str {
        self.pick("笔记", "Notes")
    }

    pub fn notes_none(&self) -> &'static str {
        self.pick("暂无笔记", "Nothing recorded yet")
    }

    pub fn notes_unreadable(&self) -> &'static str {
        self.pick("无法读取", "Cannot be read")
    }

    pub fn notes_reading(&self) -> &'static str {
        self.pick("正在读取…", "Reading…")
    }

    pub fn notes_earlier(&self) -> &'static str {
        self.pick("此前的笔记", "Earlier notes")
    }

    pub fn notes_count(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 篇"),
            Lang::En if count == 1 => "1 note".to_string(),
            Lang::En => format!("{count} notes"),
        }
    }

    pub fn note_retired(&self) -> &'static str {
        self.pick("已撤下", "Taken down")
    }

    pub fn note_new(&self) -> &'static str {
        self.pick("新建笔记", "New note")
    }

    pub fn note_version(&self, version: u64) -> String {
        match self.lang {
            Lang::Zh => format!("第 {version} 版"),
            Lang::En => format!("Version {version}"),
        }
    }

    pub fn note_versions(&self) -> &'static str {
        self.pick("版本", "Versions")
    }

    pub fn note_current(&self) -> &'static str {
        self.pick("当前", "current")
    }

    /// Said over a version read that is not the newest.
    pub fn note_older(&self) -> &'static str {
        self.pick("旧版本", "An earlier version")
    }

    pub fn note_name(&self) -> &'static str {
        self.pick("名称", "Name")
    }

    pub fn note_name_rule(&self) -> &'static str {
        self.pick("只用小写字母、数字与连字符", "Lower-case letters, digits and hyphens only")
    }

    pub fn note_about(&self) -> &'static str {
        self.pick("适用范围与检索关键词", "What it covers, and the words to find it by")
    }

    pub fn note_text(&self) -> &'static str {
        self.pick("正文", "Text")
    }

    pub fn note_taken(&self) -> &'static str {
        self.pick("已存在同名笔记", "One by that name already exists")
    }

    pub fn note_changed_elsewhere(&self) -> &'static str {
        self.pick("已在别处修改，保存未完成", "Changed elsewhere meanwhile; not saved")
    }

    pub fn note_rewritten(&self) -> &'static str {
        self.pick("此篇已在别处删除并重写，未覆盖", "Deleted and written anew elsewhere; not written over")
    }

    pub fn note_not_saved(&self) -> &'static str {
        self.pick("保存失败", "Not saved")
    }

    pub fn note_saved(&self) -> &'static str {
        self.pick("已保存", "Saved")
    }

    pub fn note_saving(&self) -> &'static str {
        self.pick("正在保存…", "Saving…")
    }

    pub fn note_gone(&self) -> &'static str {
        self.pick("此篇已被彻底删除", "This note was deleted for good")
    }

    pub fn note_retire_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("撤下「{name}」？"),
            Lang::En => format!("Take down “{name}”?"),
        }
    }

    pub fn note_retire_what(&self) -> &'static str {
        self.pick(
            "撤下后智能体不再读取此篇；各版本保留，可随时恢复。",
            "Agents stop receiving it once it is taken down. Every version stays, and it can be brought back.",
        )
    }

    pub fn note_remove_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("彻底删除「{name}」？"),
            Lang::En => format!("Delete “{name}” for good?"),
        }
    }

    pub fn note_remove_what(&self) -> &'static str {
        self.pick(
            "删除后所有版本都不能再读取，也无法恢复；以后可以用同一个名称新写一篇。",
            "Every version goes and none can be brought back. The name can be used again for a new one.",
        )
    }

    pub fn key_read_note(&self) -> &'static str {
        self.pick("阅读", "read")
    }

    pub fn key_new_note(&self) -> &'static str {
        self.pick("新建", "new")
    }

    pub fn key_narrow(&self) -> &'static str {
        self.pick("筛选", "narrow")
    }

    pub fn key_edit(&self) -> &'static str {
        self.pick("编辑", "edit")
    }

    pub fn key_versions(&self) -> &'static str {
        self.pick("版本", "versions")
    }

    pub fn key_latest(&self) -> &'static str {
        self.pick("最新版", "newest")
    }

    pub fn key_restore(&self) -> &'static str {
        self.pick("恢复此版", "make this the newest")
    }

    pub fn key_bring_back(&self) -> &'static str {
        self.pick("恢复", "bring back")
    }

    pub fn key_retire(&self) -> &'static str {
        self.pick("撤下", "take down")
    }

    pub fn key_remove_for_good(&self) -> &'static str {
        self.pick("彻底删除", "delete for good")
    }

    pub fn key_own_editor(&self) -> &'static str {
        self.pick("用自己的编辑器", "your own editor")
    }
}
