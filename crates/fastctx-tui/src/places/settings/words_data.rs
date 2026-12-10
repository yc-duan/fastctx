//! The words of what Fastctx keeps on this computer (`data.rs`), as the
//! graphical interface says them (`gui/src/app/data-page.ts`).

use fastctx_types::data::Group;

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn data_space(&self) -> &'static str {
        self.pick("占用", "Space")
    }

    pub(crate) fn data_total(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("Fastctx 在本机占用 {size}"),
            Lang::En => format!("Fastctx uses {size} on this computer"),
        }
    }

    pub(crate) fn data_unread(&self, entries: u64) -> String {
        match self.lang {
            Lang::Zh => format!("另有 {entries} 项无法读取，未计入"),
            Lang::En if entries == 1 => "1 more entry could not be read and is not counted".into(),
            Lang::En => format!("{entries} more entries could not be read and are not counted"),
        }
    }

    pub(crate) fn data_kind_talks(&self) -> &'static str {
        self.pick("对话", "Conversations")
    }

    pub(crate) fn data_kind_output(&self) -> &'static str {
        self.pick("命令输出", "Command output")
    }

    pub(crate) fn data_kind_cache(&self) -> &'static str {
        self.pick("缓存", "Cache")
    }

    pub(crate) fn data_kind_program(&self) -> &'static str {
        self.pick("程序", "Program")
    }

    pub(crate) fn data_kind_other(&self) -> &'static str {
        self.pick("其他", "Other")
    }

    pub(crate) fn data_group(&self, group: Group) -> &'static str {
        match group {
            Group::Listed => self.pick("列表中", "Listed"),
            Group::Removed => self.pick("已归档", "Archived"),
            Group::Elsewhere => self.pick("其他机器的", "From elsewhere"),
        }
    }

    pub(crate) fn data_none(&self) -> &'static str {
        self.pick("无", "None here")
    }

    pub(crate) fn data_untitled(&self) -> &'static str {
        self.pick("未命名的对话", "Untitled conversation")
    }

    pub(crate) fn data_part_records(&self) -> &'static str {
        self.pick("历史与附件原件", "History and attached originals")
    }

    pub(crate) fn data_part_host(&self, agent: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{agent} 自己的记录"),
            Lang::En => format!("{agent}'s own record"),
        }
    }

    pub(crate) fn data_host_gone(&self, days: Option<u32>) -> String {
        match (self.lang, days) {
            (Lang::Zh, Some(days)) => format!("Claude Code 已按 {days} 天保留期删除"),
            (Lang::Zh, None) => "Claude Code 已自行删除".into(),
            (Lang::En, Some(days)) => format!("Deleted by Claude Code after {days} days"),
            (Lang::En, None) => "Deleted by Claude Code".into(),
        }
    }

    pub(crate) fn data_host_missing(&self) -> &'static str {
        self.pick("不在预期位置", "Not where it should be")
    }

    pub(crate) fn data_lives_on(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("位于 {machine}"),
            Lang::En => format!("Lives on {machine}"),
        }
    }

    /// How long ago, in one unit, as the graphical page's rows say it.
    pub(crate) fn data_ago(&self, then: jiff::Timestamp, now: jiff::Timestamp) -> String {
        let minutes = ((now.as_second() - then.as_second()).max(0) as f64 / 60.0).round() as i64;
        match (self.lang, minutes) {
            (Lang::Zh, 0..60) => format!("{} 分钟前", minutes.max(1)),
            (Lang::Zh, 60..1440) => format!("{} 小时前", (minutes as f64 / 60.0).round()),
            (Lang::Zh, _) => format!("{} 天前", (minutes as f64 / 1440.0).round()),
            (Lang::En, 0..60) => format!("{} min ago", minutes.max(1)),
            (Lang::En, 60..1440) => format!("{} h ago", (minutes as f64 / 60.0).round()),
            (Lang::En, _) => format!("{} d ago", (minutes as f64 / 1440.0).round()),
        }
    }

    pub(crate) fn data_agent(&self) -> &'static str {
        self.pick("智能体", "Agent")
    }

    pub(crate) fn data_project(&self) -> &'static str {
        self.pick("项目", "Project")
    }

    pub(crate) fn data_last(&self) -> &'static str {
        self.pick("最近", "Last used")
    }

    pub(crate) fn data_delete_title(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("删除 {count} 段对话在本机的数据？"),
            Lang::En if count == 1 => "Delete this conversation's data here?".into(),
            Lang::En => format!("Delete {count} conversations' data here?"),
        }
    }

    pub(crate) fn data_delete_what(&self, home: usize, guests: usize) -> String {
        let mut said = String::new();
        match self.lang {
            Lang::Zh => {
                if home > 0 {
                    said.push_str(&format!(
                        "{home} 段位于本机：删除其在本机的全部数据，包括 Codex 或 Claude Code 自身的记录，并从侧栏中移除。"
                    ));
                }
                if guests > 0 {
                    said.push_str(&format!("{guests} 段位于其他机器：仅删除其在本机留下的数据。"));
                }
                said.push_str("删除后无法恢复。");
            }
            Lang::En => {
                if home > 0 {
                    said.push_str(&format!(
                        "{home} live here: everything of them here goes, their Codex or Claude Code record too, and they leave the sidebar. "
                    ));
                }
                if guests > 0 {
                    said.push_str(&format!(
                        "{guests} live elsewhere: only what they left here goes; their homes are untouched. "
                    ));
                }
                said.push_str("This cannot be undone.");
            }
        }
        said
    }

    pub(crate) fn data_delete_go(&self) -> &'static str {
        self.pick("删除", "Delete")
    }

    pub(crate) fn data_deleted(&self, count: usize, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已删除 {count} 段，腾出 {size}"),
            Lang::En => format!("Deleted {count}, freed {size}"),
        }
    }

    pub(crate) fn data_refused(&self, name: &str, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{name} 未删除：{why}"),
            Lang::En => format!("{name} not deleted: {why}"),
        }
    }

    pub(crate) fn data_delete_sum(&self, count: usize, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("删除 {count} 段，{size}"),
            Lang::En => format!("Delete {count}, {size}"),
        }
    }

    /// A conversation that cannot be deleted now, on its row.
    pub(crate) fn data_held(&self) -> &'static str {
        self.pick("暂不能删除", "Cannot be deleted now")
    }

    pub(crate) fn data_output(&self) -> &'static str {
        self.pick("命令输出", "Command output")
    }

    pub(crate) fn data_output_said(&self) -> &'static str {
        self.pick("模型读取后，完整输出的保留时长", "After the model has its answer, keep the full output for")
    }

    pub(crate) fn data_output_unlimited(&self) -> &'static str {
        self.pick(
            "长期保留。作业输出是资产，不设保留期。",
            "Kept indefinitely. Job output is an asset with no retention deadline.",
        )
    }

    pub(crate) fn data_days(&self, days: u32) -> String {
        match self.lang {
            Lang::Zh => format!("{days} 天"),
            Lang::En if days == 1 => "1 day".into(),
            Lang::En => format!("{days} days"),
        }
    }

    pub(crate) fn data_cache(&self) -> &'static str {
        self.pick("缓存", "Cache")
    }

    pub(crate) fn data_cache_said(&self) -> &'static str {
        self.pick(
            "打开过的文件、拍摄的图片与查看过的对话；到期自动删除",
            "Files opened, photos taken and conversations viewed; they expire on their own too",
        )
    }

    pub(crate) fn data_clear(&self) -> &'static str {
        self.pick("清空", "Empty")
    }

    pub(crate) fn data_cleared(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已清空，腾出 {size}"),
            Lang::En => format!("Emptied, freed {size}"),
        }
    }

    pub(crate) fn data_keeps(&self, days: u32) -> String {
        match self.lang {
            Lang::Zh => format!("Claude Code 会删除 {days} 天未改动的会话记录"),
            Lang::En => format!("Claude Code deletes sessions untouched for {days} days"),
        }
    }

    pub(crate) fn data_failed(&self) -> &'static str {
        self.pick("读取失败", "Couldn't read")
    }

    pub(crate) fn data_reading(&self) -> &'static str {
        self.pick("正在统计本机占用", "Measuring what is kept on this computer")
    }

    pub(crate) fn data_refreshing(&self, ago: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{ago}统计，正在更新"),
            Lang::En => format!("Measured {ago}, updating"),
        }
    }

    pub(crate) fn data_key_tick(&self) -> &'static str {
        self.pick("勾选", "Tick")
    }

    pub(crate) fn data_key_open(&self) -> &'static str {
        self.pick("展开", "Open")
    }
}
