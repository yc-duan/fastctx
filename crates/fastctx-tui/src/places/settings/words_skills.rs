//! The words of the account's skills: its own and those found where hosts
//! keep theirs, as the graphical interface says them.

use crate::words::{Lang, Words};

impl Words {
    /// How many skills of its own an account has in use.
    pub(crate) fn skills_summary(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个"),
            Lang::En => count.to_string(),
        }
    }

    pub(crate) fn skills_own(&self) -> &'static str {
        self.pick("我的技能", "My skills")
    }

    pub(crate) fn skills_own_none(&self) -> &'static str {
        self.pick("暂无技能", "No skills yet")
    }

    pub(crate) fn skills_own_about(&self) -> &'static str {
        self.pick(
            "每个技能是 .fastctx/skills 中的一个文件夹；任何程序修改后，数秒内同步到此账号的其他电脑",
            "Each skill is a folder in .fastctx/skills; a change by any program reaches the account's other computers within seconds",
        )
    }

    pub(crate) fn skills_gone(&self) -> &'static str {
        self.pick("已删除", "Deleted")
    }

    pub(crate) fn skills_files(&self, files: u64) -> String {
        match self.lang {
            Lang::Zh => format!("{files} 个文件"),
            Lang::En if files == 1 => "1 file".into(),
            Lang::En => format!("{files} files"),
        }
    }

    pub(crate) fn skills_here(&self) -> &'static str {
        self.pick("本机", "this computer")
    }

    pub(crate) fn skills_count(&self, on: usize, all: usize) -> String {
        format!("{on} / {all}")
    }

    pub(crate) fn skills_by_name(&self) -> &'static str {
        self.pick("仅点名使用", "By name only")
    }

    pub(crate) fn skills_by_name_said(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("模型不会自行选用；在输入框以 ${name} 点名"),
            Lang::En => format!("A model never picks it by itself; call it with ${name} in the input"),
        }
    }

    pub(crate) fn skills_use_said(&self) -> &'static str {
        self.pick(
            "开启后，此账号的对话可使用该技能；技能留在其所在的电脑上，该电脑离线时无法读取",
            "On, the conversations working for this account can use the skill. It stays on its computer and can't be read while that computer is offline",
        )
    }

    pub(crate) fn skills_given(&self, on: bool) -> &'static str {
        match on {
            true => self.pick("给对话使用", "Given to conversations"),
            false => self.pick("未给对话使用", "Not given to conversations"),
        }
    }

    pub(crate) fn skills_sources_none(&self) -> &'static str {
        self.pick("未在此账号的电脑上发现其他技能", "No other skills found on the account's computers")
    }

    pub(crate) fn skills_key_read(&self) -> &'static str {
        self.pick("读", "read")
    }

    pub(crate) fn skills_key_use(&self) -> &'static str {
        self.pick("开关", "use or not")
    }

    pub(crate) fn skills_new(&self) -> &'static str {
        self.pick("新建", "new")
    }

    pub(crate) fn skills_new_title(&self) -> &'static str {
        self.pick("新建技能", "A new skill")
    }

    pub(crate) fn skills_import(&self) -> &'static str {
        self.pick("导入", "import")
    }

    pub(crate) fn skills_import_title(&self) -> &'static str {
        self.pick("从这台电脑的文件夹导入技能", "Import skills from a folder of this computer")
    }

    pub(crate) fn skills_add_folder(&self) -> &'static str {
        self.pick("添加文件夹", "add a folder")
    }

    pub(crate) fn skills_add_folder_title(&self) -> &'static str {
        self.pick(
            "将这台电脑上的一个文件夹作为技能来源，留在原处使用",
            "Use the skills in a folder of this computer, left where they are",
        )
    }

    pub(crate) fn skills_name(&self) -> &'static str {
        self.pick("名称", "Name")
    }

    pub(crate) fn skills_name_rule(&self) -> &'static str {
        self.pick(
            "可用各种文字的字母与数字，以及 - _ .；不以 . 开头或结尾，至多 128 个字符",
            "Letters and digits of any script, and - _ . — not starting or ending with a dot, at most 128 characters",
        )
    }

    pub(crate) fn skills_when(&self) -> &'static str {
        self.pick("适用时机", "When to use")
    }

    pub(crate) fn skills_when_needed(&self) -> &'static str {
        self.pick("请说明适用时机", "Say when to use it")
    }

    pub(crate) fn skills_taken(&self) -> &'static str {
        self.pick("已有同名的技能", "There's a skill with this name already")
    }

    pub(crate) fn skills_switch_locked(&self) -> &'static str {
        self.pick(
            "此电脑上的 Fastctx 更新后，可在此逐个开启或关闭技能",
            "Skills can be turned on or off one by one here once Fastctx on this computer is updated",
        )
    }

    pub(crate) fn skills_import_unread(&self) -> &'static str {
        self.pick("无法读取此文件夹", "Could not read this folder")
    }

    pub(crate) fn skills_import_none_found(&self) -> &'static str {
        self.pick("此文件夹中没有技能（没有 SKILL.md）", "This folder holds no skill: no SKILL.md")
    }

    pub(crate) fn skills_import_none(&self) -> &'static str {
        self.pick("此文件夹中的技能均已存在", "Every skill in this folder is here already")
    }

    pub(crate) fn skills_import_left(&self, names: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已有同名技能或名称不可用，不导入：{names}"),
            Lang::En => format!("Left out, as a skill has the name already or it can't name one: {names}"),
        }
    }

    pub(crate) fn skills_import_several(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("导入 {count} 个技能？"),
            Lang::En if count == 1 => "Import 1 skill?".into(),
            Lang::En => format!("Import {count} skills?"),
        }
    }

    pub(crate) fn skills_imported(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("已导入 {count} 个技能"),
            Lang::En if count == 1 => "1 skill imported".into(),
            Lang::En => format!("{count} skills imported"),
        }
    }

    pub(crate) fn skills_import_failed(&self) -> &'static str {
        self.pick("以下技能未能导入", "These skills could not be imported")
    }

    pub(crate) fn skills_drop_title(&self) -> &'static str {
        self.pick("不再从此文件夹读取技能？", "Stop reading skills from this folder?")
    }

    pub(crate) fn skills_drop(&self) -> &'static str {
        self.pick("移除此文件夹", "remove this folder")
    }

    pub(crate) fn skills_saved(&self) -> &'static str {
        self.pick("已保存，此账号的对话立即生效", "Saved; conversations working for this account see it at once")
    }

    // One skill of the account's own.

    pub(crate) fn skill_missing(&self) -> &'static str {
        self.pick("该技能已不存在", "The skill is no longer there")
    }

    pub(crate) fn skill_folder(&self) -> &'static str {
        self.pick("文件夹", "Folder")
    }

    pub(crate) fn skill_version(&self) -> &'static str {
        self.pick("版本", "Version")
    }

    pub(crate) fn skill_version_said(&self, version: u64, when: &str, by: Option<&str>) -> String {
        match (self.lang, by) {
            (Lang::Zh, Some(by)) => format!("第 {version} 版　{when}　{by}"),
            (Lang::Zh, None) => format!("第 {version} 版　{when}"),
            (Lang::En, Some(by)) => format!("Version {version}   {when}   {by}"),
            (Lang::En, None) => format!("Version {version}   {when}"),
        }
    }

    pub(crate) fn skill_files(&self) -> &'static str {
        self.pick("文件", "Files")
    }

    pub(crate) fn skill_executable(&self) -> &'static str {
        self.pick("可执行", "executable")
    }

    pub(crate) fn skill_binary(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("二进制文件，{size}"),
            Lang::En => format!("Binary file, {size}"),
        }
    }

    pub(crate) fn skill_empty_folder(&self) -> &'static str {
        self.pick("空文件夹", "empty folder")
    }

    pub(crate) fn skill_add_file(&self) -> &'static str {
        self.pick("添加文件", "add a file")
    }

    pub(crate) fn skill_path(&self) -> &'static str {
        self.pick("文件路径", "File path")
    }

    pub(crate) fn skill_path_rule(&self) -> &'static str {
        self.pick("文件夹里的相对路径，用 / 分开", "A path inside the folder, its parts separated by /")
    }

    pub(crate) fn skill_path_taken(&self) -> &'static str {
        self.pick("该文件已存在", "There's a file at this path already")
    }

    pub(crate) fn skill_remove_file(&self) -> &'static str {
        self.pick("移除此文件", "remove this file")
    }

    pub(crate) fn skill_remove_file_title(&self, path: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除 {path}？"),
            Lang::En => format!("Remove {path}?"),
        }
    }

    pub(crate) fn skill_rename(&self) -> &'static str {
        self.pick("改名", "rename")
    }

    pub(crate) fn skill_versions(&self) -> &'static str {
        self.pick("版本", "versions")
    }

    pub(crate) fn skill_versions_unread(&self) -> &'static str {
        self.pick("未能读取版本记录", "Couldn't read its versions")
    }

    pub(crate) fn skill_restore(&self) -> &'static str {
        self.pick("恢复", "restore")
    }

    pub(crate) fn skill_restore_title(&self, version: u64) -> String {
        match self.lang {
            Lang::Zh => format!("恢复到第 {version} 版？"),
            Lang::En => format!("Restore version {version}?"),
        }
    }

    pub(crate) fn skill_restore_what(&self) -> &'static str {
        self.pick(
            "该版本将成为最新的一版，其后各版仍予保留。",
            "It becomes the newest version; the later ones are kept.",
        )
    }

    pub(crate) fn skill_delete(&self) -> &'static str {
        self.pick("删除", "delete")
    }

    pub(crate) fn skill_delete_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("删除「{name}」？"),
            Lang::En => format!("Delete “{name}”?"),
        }
    }

    pub(crate) fn skill_delete_what(&self) -> &'static str {
        self.pick(
            "此账号的对话将不再看到该技能；之后可在「已删除」中恢复。",
            "Conversations working for this account no longer see it. It can be restored from Deleted.",
        )
    }

    pub(crate) fn skill_forget(&self) -> &'static str {
        self.pick("彻底删除", "delete for good")
    }

    pub(crate) fn skill_forget_title(&self, name: &str) -> String {
        match self.lang {
            Lang::Zh => format!("彻底删除「{name}」？"),
            Lang::En => format!("Delete “{name}” for good?"),
        }
    }

    pub(crate) fn skill_forget_what(&self) -> &'static str {
        self.pick("其全部版本将一并删除，无法恢复。", "Every version of it is deleted too. This can't be undone.")
    }

    pub(crate) fn skill_forget_left(&self) -> &'static str {
        self.pick(
            "该技能已在别处恢复或重新建立，未删除",
            "It was brought back or made anew elsewhere, and was not deleted",
        )
    }

    pub(crate) fn skill_changed_elsewhere(&self) -> &'static str {
        self.pick("已在别处修改", "Changed elsewhere")
    }

    pub(crate) fn skill_file_about(&self) -> &'static str {
        self.pick(
            "此技能文件夹里的文件；保存后成为该技能的下一版",
            "A file of this skill's folder; saved, it is the skill's next version",
        )
    }
}
