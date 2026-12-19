//! The words of the sync page (`sync.rs`), as the graphical interface says
//! them (`gui/src/app/sync-words.ts`).

use fastctx_types::sync_status::Part;

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn sync_span(&self, hours: u32) -> &'static str {
        if hours <= 24 { self.pick("24 小时", "24 hours") } else { self.pick("7 天", "7 days") }
    }

    pub(crate) fn sync_all(&self, devices: usize) -> String {
        match self.lang {
            Lang::Zh if devices == 1 => "本机已同步".into(),
            Lang::Zh => format!("{devices} 台均已同步"),
            Lang::En if devices == 1 => "This device is caught up".into(),
            Lang::En => format!("All {devices} devices are caught up"),
        }
    }

    pub(crate) fn sync_some(&self, synced: usize, devices: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{devices} 台中 {synced} 台已同步"),
            Lang::En => format!("{synced} of {devices} devices caught up"),
        }
    }

    pub(crate) fn sync_none_reported(&self) -> &'static str {
        self.pick("尚无设备报告同步进度", "No device has told where it stands yet")
    }

    pub(crate) fn sync_this_one(&self) -> &'static str {
        self.pick("本机", "This one")
    }

    pub(crate) fn sync_kind(&self, kind: &str) -> &'static str {
        match kind {
            "computer" => self.pick("电脑", "Computer"),
            "phone" => self.pick("手机", "Phone"),
            _ => self.pick("设备", "Device"),
        }
    }

    pub(crate) fn sync_synced(&self) -> &'static str {
        self.pick("已同步", "Caught up")
    }

    pub(crate) fn sync_catching(&self, left: &str) -> String {
        match self.lang {
            Lang::Zh => format!("同步中，剩余 {left}"),
            Lang::En => format!("Catching up, {left} to go"),
        }
    }

    pub(crate) fn sync_eta(&self, left: &str) -> String {
        match self.lang {
            Lang::Zh => format!("约 {left}"),
            Lang::En => format!("about {left}"),
        }
    }

    pub(crate) fn sync_away(&self, since: &str, left: Option<&str>) -> String {
        match (self.lang, left) {
            (Lang::Zh, Some(left)) => format!("离线 {since}，恢复后约需同步 {left}"),
            (Lang::Zh, None) => format!("离线 {since}，无遗漏"),
            (Lang::En, Some(left)) => format!("Offline {since}, about {left} to catch up on return"),
            (Lang::En, None) => format!("Offline {since}, nothing missed"),
        }
    }

    pub(crate) fn sync_away_unknown(&self, since: &str) -> String {
        match self.lang {
            Lang::Zh => format!("离线 {since}，恢复后需继续同步"),
            Lang::En => format!("Offline {since}, more to catch up on return"),
        }
    }

    pub(crate) fn sync_never_reported(&self) -> &'static str {
        self.pick("尚未报告同步进度", "Has not told where it stands")
    }

    pub(crate) fn sync_behind_by(&self, behind: &str) -> String {
        match self.lang {
            Lang::Zh => format!("落后 {behind}"),
            Lang::En => format!("{behind} behind the latest"),
        }
    }

    pub(crate) fn sync_part(&self, part: Part) -> &'static str {
        match part {
            Part::Conversations => self.pick("对话", "Conversations"),
            Part::Output => self.pick("作业输出", "Job output"),
            Part::Other => self.pick("其余", "Other"),
        }
    }

    pub(crate) fn sync_files_part(&self) -> &'static str {
        self.pick("文件", "Files")
    }

    pub(crate) fn sync_line_title(&self) -> &'static str {
        self.pick("落后程度", "How far behind")
    }

    pub(crate) fn sync_line_said(&self) -> &'static str {
        self.pick(
            "各设备落后于中枢最新变更的时长；离线时段以点表示",
            "How far each device stood behind the hub's latest change; offline stretches are dotted",
        )
    }

    pub(crate) fn sync_line_empty(&self) -> &'static str {
        self.pick("此时段暂无记录", "Nothing recorded in this span yet")
    }

    pub(crate) fn sync_hub_title(&self) -> &'static str {
        self.pick("中枢", "On the hub")
    }

    pub(crate) fn sync_hub_said(&self) -> &'static str {
        self.pick(
            "此账号及所属共有体在中枢存储的合计",
            "What the hub keeps of this account and of the bodies it is a member of, together",
        )
    }

    pub(crate) fn sync_conversations(&self, count: u64) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 段对话"),
            Lang::En if count == 1 => "1 conversation".into(),
            Lang::En => format!("{count} conversations"),
        }
    }

    pub(crate) fn sync_hub_files(&self, count: u64, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个文件，{size}"),
            Lang::En if count == 1 => format!("1 file, {size}"),
            Lang::En => format!("{count} files, {size}"),
        }
    }

    pub(crate) fn sync_records(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("文字 {size}"),
            Lang::En => format!("{size} of text"),
        }
    }

    pub(crate) fn sync_here_title(&self) -> &'static str {
        self.pick("本机", "This computer")
    }

    pub(crate) fn sync_nothing_unsent(&self) -> &'static str {
        self.pick("均已上传", "Everything sent")
    }

    pub(crate) fn sync_cut_off(&self, since: &str) -> String {
        match self.lang {
            Lang::Zh => format!("与中枢断开 {since}"),
            Lang::En => format!("Cut off from the hub for {since}"),
        }
    }

    pub(crate) fn sync_unreached(&self) -> &'static str {
        self.pick("无法连接中枢，仅显示本机记录", "The hub is not reached; this is what this computer knows itself")
    }

    pub(crate) fn sync_reading(&self) -> &'static str {
        self.pick("正在查询中枢", "Asking the hub")
    }

    pub(crate) fn sync_failed(&self) -> &'static str {
        self.pick("读取失败", "Could not read it")
    }

    pub(crate) fn sync_up(&self) -> &'static str {
        self.pick("上传", "Up")
    }

    pub(crate) fn sync_down(&self) -> &'static str {
        self.pick("下载", "Down")
    }

    pub(crate) fn sync_to_upload(&self, frames: u64, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{frames} 条待上传，{size}"),
            Lang::En => format!("{frames} to send, {size}"),
        }
    }

    pub(crate) fn sync_resumes(&self) -> &'static str {
        self.pick("连接恢复后继续", "Goes on once connected")
    }

    pub(crate) fn sync_devices(&self) -> &'static str {
        self.pick("设备", "Devices")
    }

    pub(crate) fn sync_standing(&self, standing: usize) -> &'static str {
        match standing {
            0 => self.pick("同步中", "Catching up"),
            1 => self.pick("未报告", "Not reporting"),
            2 => self.pick("离线", "Offline"),
            _ => self.pick("下载已同步", "Downloads up to date"),
        }
    }

    pub(crate) fn sync_head_left(&self) -> &'static str {
        self.pick("剩余", "To go")
    }

    pub(crate) fn sync_head_behind(&self) -> &'static str {
        self.pick("落后", "Behind")
    }

    pub(crate) fn sync_head_away(&self) -> &'static str {
        self.pick("离线", "Offline")
    }

    pub(crate) fn sync_head_on_return(&self) -> &'static str {
        self.pick("恢复后需同步", "On return")
    }

    pub(crate) fn sync_head_recent(&self, hours: u32) -> &'static str {
        if hours <= 24 { self.pick("近 24 小时", "Last 24 hours") } else { self.pick("近 7 天", "Last 7 days") }
    }

    pub(crate) fn sync_nothing_missed(&self) -> &'static str {
        self.pick("无遗漏", "Nothing missed")
    }

    pub(crate) fn sync_silent_said(&self) -> &'static str {
        self.pick(
            "旧版本的设备不报告同步进度，升级后开始同步",
            "A device on an earlier version does not tell where it stands; it syncs once updated",
        )
    }

    pub(crate) fn sync_why_syncing(&self, left: &str, eta: Option<&str>) -> String {
        match (self.lang, eta) {
            (Lang::Zh, Some(eta)) => format!("正在从中枢下载，剩余 {left}，{eta}"),
            (Lang::Zh, None) => format!("正在从中枢下载，剩余 {left}"),
            (Lang::En, Some(eta)) => format!("Taking from the hub, {left} to go, {eta}"),
            (Lang::En, None) => format!("Taking from the hub, {left} to go"),
        }
    }

    pub(crate) fn sync_why_behind(&self, behind: &str) -> String {
        match self.lang {
            Lang::Zh => format!("落后中枢 {behind}，正在追平"),
            Lang::En => format!("{behind} behind the hub, catching up"),
        }
    }

    pub(crate) fn sync_why_files(&self, files: u64, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("文字已同步，{files} 个文件待下载，{size}"),
            Lang::En if files == 1 => format!("Text caught up; 1 file to come, {size}"),
            Lang::En => format!("Text caught up; {files} files to come, {size}"),
        }
    }

    pub(crate) fn sync_why_synced(&self, ago: &str) -> String {
        match self.lang {
            Lang::Zh => format!("下载已同步，{ago}确认"),
            Lang::En => format!("Downloads up to date, confirmed {ago}"),
        }
    }

    pub(crate) fn sync_why_silent(&self) -> &'static str {
        self.pick(
            "已登录此账号，尚未报告同步进度。旧版本的设备不参与同步，升级后开始",
            "Logged in to this account, it has not told where it stands. A device on an earlier version takes no part in syncing until it is updated",
        )
    }

    pub(crate) fn sync_fact_files(&self) -> &'static str {
        self.pick("文件", "Files")
    }

    pub(crate) fn sync_fact_unpulled(&self) -> &'static str {
        self.pick("未取全", "Not whole yet")
    }

    pub(crate) fn sync_fact_upload(&self) -> &'static str {
        self.pick("待上传", "To send")
    }

    pub(crate) fn sync_fact_rate(&self) -> &'static str {
        self.pick("速度", "Rate")
    }

    pub(crate) fn sync_fact_online(&self) -> &'static str {
        self.pick("在线", "Online")
    }

    pub(crate) fn sync_fact_offline(&self) -> &'static str {
        self.pick("离线", "Offline")
    }

    pub(crate) fn sync_fact_reported(&self) -> &'static str {
        self.pick("最近报告", "Last told")
    }

    pub(crate) fn sync_file_count(&self, count: u64, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 个，{size}"),
            Lang::En => format!("{count}, {size}"),
        }
    }

    pub(crate) fn sync_frames(&self, frames: u64, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{frames} 条，{size}"),
            Lang::En => format!("{frames}, {size}"),
        }
    }

    pub(crate) fn sync_scopes(&self, count: u64) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 段"),
            Lang::En => format!("{count}"),
        }
    }

    pub(crate) fn sync_scope(&self, key: &str) -> String {
        let parts: Vec<&str> = key.split('/').collect();
        match (self.lang, parts.first().copied()) {
            (Lang::Zh, Some("c")) => format!("对话「{}」", parts.last().unwrap_or(&key)),
            (Lang::En, Some("c")) => format!("the conversation “{}”", parts.last().unwrap_or(&key)),
            (_, Some("a")) => self.pick("账号记录", "the account's records").into(),
            (_, Some("b")) => self.pick("共享机器的记录", "a shared machine's records").into(),
            (Lang::Zh, Some("p")) => format!("项目 {}", parts.get(1).unwrap_or(&"")),
            (Lang::En, Some("p")) => format!("the project {}", parts.get(1).unwrap_or(&"")),
            (_, Some("w")) => self.pick("工作副本", "a working copy").into(),
            _ => self.pick("网络记录", "the network's records").into(),
        }
    }

    pub(crate) fn sync_more(&self, count: u64) -> String {
        match self.lang {
            Lang::Zh => format!("等 {count} 段"),
            Lang::En => format!("and {count} more"),
        }
    }

    pub(crate) fn sync_per_second(&self, size: &str) -> String {
        format!("{size}/s")
    }

    pub(crate) fn sync_key_span(&self) -> &'static str {
        self.pick("时间范围", "Span")
    }
}
