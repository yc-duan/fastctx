//! The words of a machine's own page: how it stands, its lines to the hub,
//! and what its holder or the network's administrator does with it.

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn machine_overview(&self) -> &'static str {
        self.pick("概况", "Overview")
    }

    pub(crate) fn machine_lines(&self) -> &'static str {
        self.pick("连线", "Lines")
    }

    pub(crate) fn machine_manage(&self) -> &'static str {
        self.pick("管理", "Manage")
    }

    pub(crate) fn machine_system(&self) -> &'static str {
        self.pick("系统", "System")
    }

    pub(crate) fn machine_up(&self) -> &'static str {
        self.pick("开机", "Up")
    }

    pub(crate) fn machine_node(&self) -> &'static str {
        self.pick("节点", "Node")
    }

    pub(crate) fn machine_node_said(&self, version: &str, since: &str, service: bool) -> String {
        match (self.lang, service) {
            (Lang::Zh, true) => format!("{version}，已运行 {since}，由系统服务看护"),
            (Lang::Zh, false) => format!("{version}，已运行 {since}"),
            (Lang::En, true) => format!("{version}, running {since}, kept by a system service"),
            (Lang::En, false) => format!("{version}, running {since}"),
        }
    }

    pub(crate) fn machine_threads(&self, model: &str, threads: u32) -> String {
        match self.lang {
            Lang::Zh => format!("{model}，{threads} 线程"),
            Lang::En => format!("{model}, {threads} threads"),
        }
    }

    pub(crate) fn machine_load(&self) -> &'static str {
        self.pick("负载", "Load")
    }

    pub(crate) fn machine_swap(&self) -> &'static str {
        self.pick("交换", "Swap")
    }

    pub(crate) fn machine_gpu(&self) -> &'static str {
        self.pick("显卡", "GPU")
    }

    pub(crate) fn machine_card(&self) -> &'static str {
        self.pick("网卡", "Network")
    }

    pub(crate) fn machine_jobs(&self) -> &'static str {
        self.pick("作业", "Jobs")
    }

    pub(crate) fn machine_jobs_said(&self, account: &str, running: u32, most: Option<u16>) -> String {
        match (self.lang, most) {
            (Lang::Zh, Some(most)) => format!("{account} {running} / {most}"),
            (Lang::Zh, None) => format!("{account} {running}"),
            (Lang::En, Some(most)) => format!("{account} {running} of {most}"),
            (Lang::En, None) => format!("{account} {running}"),
        }
    }

    pub(crate) fn machine_waiting_room(&self, count: u32) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 轮在等内存"),
            Lang::En => format!("{count} turns wait for memory"),
        }
    }

    pub(crate) fn machine_ranges(&self) -> [&'static str; 3] {
        match self.lang {
            Lang::Zh => ["24 小时", "7 天", "30 天"],
            Lang::En => ["24 hours", "7 days", "30 days"],
        }
    }

    pub(crate) fn machine_line_said(&self, up: bool, since: &str, through: Option<&str>) -> String {
        match (self.lang, up, through) {
            (Lang::Zh, true, None) => format!("连着，{since}"),
            (Lang::Zh, true, Some(through)) => format!("经 {through} 连着，{since}"),
            (Lang::Zh, false, _) => format!("断开，{since}"),
            (Lang::En, true, None) => format!("up, {since}"),
            (Lang::En, true, Some(through)) => format!("up through {through}, {since}"),
            (Lang::En, false, _) => format!("down, {since}"),
        }
    }

    pub(crate) fn machine_trips(&self, median: u32, highest: u32) -> String {
        match self.lang {
            Lang::Zh => format!("往返时延：中位 {median} ms，最高 {highest} ms"),
            Lang::En => format!("round trips: median {median} ms, highest {highest} ms"),
        }
    }

    pub(crate) fn machine_drops(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("断开 {count} 次"),
            Lang::En => format!("{count} drops"),
        }
    }

    pub(crate) fn machine_no_lines(&self) -> &'static str {
        self.pick("没有连线的记录", "No record of its lines")
    }

    pub(crate) fn machine_offline_said(&self) -> &'static str {
        self.pick("离线：上线后才读得到它的状况", "Offline: how it stands is read once it is back")
    }

    pub(crate) fn machine_name(&self) -> &'static str {
        self.pick("名称", "Name")
    }

    pub(crate) fn machine_rename_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("给 {machine} 改名"),
            Lang::En => format!("Rename {machine}"),
        }
    }

    pub(crate) fn machine_rename_hint(&self) -> &'static str {
        self.pick(
            "旧名称保留为别名：脚本、记录与其他机器中的旧名称仍指向此机器，其他机器不能再使用该名称。离线时，下次连接中枢服务器后改用新名称。",
            "The old name stays as another for it: scripts, records and other machines that name it so still reach it, and no other machine may take it. Away, it takes the new name once it reaches the hub again.",
        )
    }

    pub(crate) fn machine_renamed(&self, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已改名为 {to}"),
            Lang::En => format!("Renamed {to}"),
        }
    }

    pub(crate) fn machine_no_group(&self) -> &'static str {
        self.pick("不分组", "No group")
    }

    pub(crate) fn machine_group_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("把 {machine} 放进分组"),
            Lang::En => format!("Put {machine} in a group"),
        }
    }

    pub(crate) fn machine_group_new(&self) -> &'static str {
        self.pick("新分组…", "A new group…")
    }

    pub(crate) fn machine_group_out(&self) -> &'static str {
        self.pick("移出分组", "Out of its group")
    }

    pub(crate) fn machine_group_name(&self) -> &'static str {
        self.pick("组名", "Group")
    }

    pub(crate) fn machine_group_rule(&self) -> &'static str {
        self.pick("组名最多 32 个字", "A group's name is at most 32 characters")
    }

    pub(crate) fn machine_group_said(&self, group: Option<&str>) -> String {
        match (self.lang, group) {
            (Lang::Zh, Some(group)) => format!("已放进「{group}」"),
            (Lang::Zh, None) => "已移出分组".into(),
            (Lang::En, Some(group)) => format!("Now in {group}"),
            (Lang::En, None) => "Out of its group".into(),
        }
    }

    pub(crate) fn machine_share_to(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("共享给 {account}"),
            Lang::En => format!("Shared with {account}"),
        }
    }

    pub(crate) fn machine_share_new(&self) -> &'static str {
        self.pick("共享给…", "Share with…")
    }

    pub(crate) fn machine_share_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("共享 {machine}"),
            Lang::En => format!("Share {machine}"),
        }
    }

    pub(crate) fn machine_share_warn(&self) -> &'static str {
        self.pick(
            "对方可使用此机器及其上的所有智能体，并可以此机器的系统用户身份执行任何操作，包括读取文件与智能体登录凭据。请仅共享给信任的人。",
            "They may work on this machine and with every agent on it, as the machine's own user: its files and the agents' logins among it. Share it only with someone you trust.",
        )
    }

    pub(crate) fn machine_share_account(&self) -> &'static str {
        self.pick("账号", "Account")
    }

    pub(crate) fn machine_share_jobs(&self) -> &'static str {
        self.pick("作业上限", "Most jobs")
    }

    pub(crate) fn machine_share_jobs_hint(&self) -> &'static str {
        self.pick("可选；同时运行的作业至多几个，留空不限", "Optional; how many jobs at once, none for no limit")
    }

    pub(crate) fn machine_share_jobs_rule(&self) -> &'static str {
        self.pick("请填写不小于 1 的整数", "A whole number of at least 1")
    }

    pub(crate) fn machine_share_go(&self) -> &'static str {
        self.pick("共享", "Share")
    }

    pub(crate) fn machine_share_pending(&self) -> &'static str {
        self.pick("待生效", "pending")
    }

    pub(crate) fn machine_share_take_back(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("收回 {account}"),
            Lang::En => format!("Take it back from {account}"),
        }
    }

    pub(crate) fn machine_shared_said(&self, account: &str, shared: bool) -> String {
        match (self.lang, shared) {
            (Lang::Zh, true) => format!("已共享给 {account}"),
            (Lang::Zh, false) => format!("已收回 {account}"),
            (Lang::En, true) => format!("Shared with {account}"),
            (Lang::En, false) => format!("Taken back from {account}"),
        }
    }

    pub(crate) fn machine_stop_using(&self) -> &'static str {
        self.pick("不再使用", "Use no more")
    }

    pub(crate) fn machine_stop_using_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("不再用 {machine}？"),
            Lang::En => format!("Use {machine} no more?"),
        }
    }

    pub(crate) fn machine_stop_using_what(&self, owner: &str) -> String {
        match self.lang {
            Lang::Zh => format!("此机器将不再共享给你；如需使用，请 {owner} 重新共享。"),
            Lang::En => format!("It is no longer shared with you; {owner} would share it again for you to use it."),
        }
    }

    pub(crate) fn machine_assist_login(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh if count == 0 => "未协助".into(),
            Lang::Zh => format!("协助 {count} 个账号"),
            Lang::En if count == 0 => "assists no one".into(),
            Lang::En if count == 1 => "assists 1 account".into(),
            Lang::En => format!("assists {count} accounts"),
        }
    }

    pub(crate) fn machine_logins_unread(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("读不到它的登录：{why}"),
            Lang::En => format!("Its logins could not be read: {why}"),
        }
    }

    pub(crate) fn machine_direct(&self) -> &'static str {
        self.pick("直连", "Direct")
    }

    pub(crate) fn machine_off(&self) -> &'static str {
        self.pick("未开", "Off")
    }

    pub(crate) fn machine_direct_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("允许直接连到 {machine}"),
            Lang::En => format!("Let machines connect to {machine} directly"),
        }
    }

    pub(crate) fn machine_direct_hint(&self) -> &'static str {
        self.pick(
            "中枢服务器先从外面试连这些地址，连得上才算",
            "The hub tries the addresses from outside first; they count only where that works",
        )
    }

    pub(crate) fn machine_addresses(&self) -> &'static str {
        self.pick("地址", "Addresses")
    }

    pub(crate) fn machine_port(&self) -> &'static str {
        self.pick("端口", "Port")
    }

    pub(crate) fn machine_port_rule(&self) -> &'static str {
        self.pick("端口须为 1 到 65535 之间的数", "The port is a number from 1 to 65535")
    }

    pub(crate) fn machine_pick_address(&self) -> &'static str {
        self.pick("请至少选择一个地址", "Choose an address at least")
    }

    pub(crate) fn machine_allow(&self) -> &'static str {
        self.pick("允许", "Allow")
    }

    pub(crate) fn machine_direct_stop_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("不再允许直接连到 {machine}？"),
            Lang::En => format!("No more direct connections to {machine}?"),
        }
    }

    pub(crate) fn machine_direct_stop_what(&self) -> &'static str {
        self.pick("与其他机器的通信改经中枢服务器转发。", "Its talk with other machines goes through the hub.")
    }

    pub(crate) fn machine_stop(&self) -> &'static str {
        self.pick("停止", "Stop")
    }

    pub(crate) fn machine_relay(&self) -> &'static str {
        self.pick("局域网转发", "LAN relay")
    }

    pub(crate) fn machine_relay_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("允许 {machine} 为局域网内的机器连接中枢"),
            Lang::En => format!("Let {machine} reach the hub for the machines on its network"),
        }
    }

    pub(crate) fn machine_relay_go(&self) -> &'static str {
        self.pick("开启", "Turn on")
    }

    pub(crate) fn machine_relay_stop_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{machine} 不再替局域网里的机器连中枢？"),
            Lang::En => format!("{machine} no longer reaches the hub for the machines on its network?"),
        }
    }

    pub(crate) fn machine_changed(&self) -> &'static str {
        self.pick("已更改", "Changed")
    }

    pub(crate) fn machine_room(&self) -> &'static str {
        self.pick("内存余量", "Memory kept")
    }

    pub(crate) fn machine_room_none(&self) -> &'static str {
        self.pick("不保留", "None kept")
    }

    pub(crate) fn machine_room_said(&self, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("为智能体保留 {size}：可用内存低于此值时，新一轮排队等待"),
            Lang::En => format!("{size} kept for agents: a new turn waits while less memory is free"),
        }
    }

    pub(crate) fn machine_retention(&self) -> &'static str {
        self.pick("对话保留", "Idle conversations")
    }

    pub(crate) fn machine_retention_said(&self, own: Option<u32>, assisted: Option<u32>) -> String {
        let days = |days: Option<u32>| match (self.lang, days) {
            (Lang::Zh, Some(days)) => format!("{days} 天"),
            (Lang::Zh, None) => "不删除".to_string(),
            (Lang::En, Some(days)) => format!("{days} days"),
            (Lang::En, None) => "kept".to_string(),
        };
        match self.lang {
            Lang::Zh => format!("自己的 {} · 受协助的 {}", days(own), days(assisted)),
            Lang::En => format!("own {} · assisted {}", days(own), days(assisted)),
        }
    }

    pub(crate) fn machine_retention_own(&self) -> &'static str {
        self.pick("自己的对话闲置多久后删除", "Your own conversations, deleted once idle")
    }

    pub(crate) fn machine_retention_assisted(&self) -> &'static str {
        self.pick("受协助者的对话闲置多久后删除", "Those of accounts it assists, deleted once idle")
    }

    pub(crate) fn machine_retention_keep(&self) -> &'static str {
        self.pick("不删除", "Never deleted")
    }

    pub(crate) fn machine_retention_days(&self, days: u32) -> String {
        match self.lang {
            Lang::Zh => format!("闲置 {days} 天后删除"),
            Lang::En => format!("Deleted after {days} idle days"),
        }
    }

    pub(crate) fn machine_retention_title(&self) -> &'static str {
        self.pick("闲置的对话将被删除", "Idle conversations will be deleted")
    }

    pub(crate) fn machine_retention_what(&self, machine: &str, days: u32, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!(
                "{machine} 上闲置超过 {days} 天的对话会被逐段删除，连同命令输出、附件与宿主记录，无法恢复。7 天之后开始，届时约有 {count} 段符合条件；这期间说一句话就会重新计时。"
            ),
            Lang::En => format!(
                "Conversations idle more than {days} days on {machine} are deleted one by one, with their commands' output, attachments and the host's records, for good. It begins in 7 days, when about {count} would; a word said meanwhile starts a conversation's count again."
            ),
        }
    }

    pub(crate) fn machine_retention_viewer(&self) -> &'static str {
        self.pick(
            "这台机器没有把这次询问当作主人的，只能查看。",
            "The machine did not take this as its owner asking: it is only shown.",
        )
    }

    pub(crate) fn machine_copies(&self) -> &'static str {
        self.pick("会话副本", "Conversation copies")
    }

    pub(crate) fn machine_copies_all(&self) -> &'static str {
        self.pick("全部同步", "All synced")
    }

    pub(crate) fn machine_copies_used(&self) -> &'static str {
        self.pick("只同步用到的", "Those used")
    }

    pub(crate) fn machine_copies_paused(&self, count: u64, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("暂停 {count} 段，{size}"),
            Lang::En => format!("{count} paused, {size}"),
        }
    }

    pub(crate) fn machine_copies_to_used(&self) -> &'static str {
        self.pick("改为只同步用到的", "Sync those used only")
    }

    pub(crate) fn machine_copies_to_all(&self) -> &'static str {
        self.pick("改为全部同步", "Sync them all")
    }

    pub(crate) fn machine_copies_auto(&self) -> &'static str {
        self.pick("恢复自动", "Back to automatic")
    }

    pub(crate) fn machine_copies_clear(&self) -> &'static str {
        self.pick("清理会话副本", "Clear the copies")
    }

    pub(crate) fn machine_copies_clear_what(&self, machine: &str, account: &str, count: u64, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!(
                "清掉 {machine} 上 {account} 的 {count} 段副本，约 {size}。会话本身不受影响；以后恢复接收会重新取回。"
            ),
            Lang::En => format!(
                "{count} copies of {account}'s conversations on {machine}, about {size}, are cleared. The conversations themselves stay; receiving them again takes them back."
            ),
        }
    }

    pub(crate) fn machine_copies_clear_go(&self, count: u64) -> String {
        match self.lang {
            Lang::Zh => format!("清掉 {count} 段"),
            Lang::En => format!("Clear {count}"),
        }
    }

    pub(crate) fn machine_copies_none(&self) -> &'static str {
        self.pick("没有可清的副本", "No copies to clear")
    }

    pub(crate) fn machine_copies_cleared(&self, count: u64, size: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已清掉 {count} 段，{size}"),
            Lang::En => format!("{count} cleared, {size}"),
        }
    }

    pub(crate) fn machine_copies_stopped(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("中途停了：{why}"),
            Lang::En => format!("It stopped midway: {why}"),
        }
    }

    pub(crate) fn machine_update(&self) -> &'static str {
        self.pick("Fastctx", "Fastctx")
    }

    pub(crate) fn machine_update_said(&self, running: &str, offer: Option<&str>, auto: bool) -> String {
        let auto = match (self.lang, auto) {
            (Lang::En, true) => "updates by itself",
            (Lang::En, false) => "updated by hand",
            (Lang::Zh, auto) => self.machine_update_mode(auto),
        };
        match (self.lang, offer) {
            (Lang::Zh, Some(offer)) => format!("{running}，可更新到 {offer}，{auto}"),
            (Lang::Zh, None) => format!("{running}，{auto}"),
            (Lang::En, Some(offer)) => format!("{running}, {offer} available, {auto}"),
            (Lang::En, None) => format!("{running}, {auto}"),
        }
    }

    pub(crate) fn machine_update_to(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("更新到 {version}"),
            Lang::En => format!("Update to {version}"),
        }
    }

    /// How the machine takes new versions: by itself, or only when told.
    pub(crate) fn machine_update_mode(&self, auto: bool) -> &'static str {
        if auto { self.pick("自动更新", "Updates by itself") } else { self.pick("手动更新", "Updated by hand") }
    }

    pub(crate) fn machine_update_started(&self) -> &'static str {
        self.pick("已开始更新", "The update began")
    }

    pub(crate) fn machine_update_unread(&self) -> &'static str {
        self.pick("无法读取更新状态", "How it updates could not be read")
    }

    pub(crate) fn machine_remove(&self) -> &'static str {
        self.pick("移除", "Remove")
    }

    pub(crate) fn machine_remove_title(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除 {machine}？"),
            Lang::En => format!("Remove {machine}?"),
        }
    }

    pub(crate) fn machine_remove_uninstall(&self) -> &'static str {
        self.pick("移出并卸载，保留数据", "Take it off and uninstall, keeping its data")
    }

    pub(crate) fn machine_remove_everything(&self) -> &'static str {
        self.pick("移出并彻底移除", "Take it off and remove everything")
    }

    pub(crate) fn machine_remove_only(&self) -> &'static str {
        self.pick("只移出网络", "Only take it off the network")
    }

    pub(crate) fn machine_remove_offline(&self) -> &'static str {
        self.pick("离线：移出立即生效，下次连接时卸载", "Offline: it is off at once and uninstalls when it connects")
    }

    pub(crate) fn machine_remove_why_not(&self, why: RemoveRefusal) -> &'static str {
        match why {
            RemoveRefusal::Member => self.pick(
                "成员的机器由成员自行卸载，此处仅能移出网络",
                "A member uninstalls their own machine; here it is only taken off",
            ),
            RemoveRefusal::App => self.pick(
                "带应用的电脑需在该电脑的设置中卸载",
                "A computer with the app is uninstalled in its own settings",
            ),
            RemoveRefusal::Managed => self
                .pick("受管电脑移出后，需在该电脑上卸载", "A managed computer is uninstalled on itself once taken off"),
            RemoveRefusal::Hub => self.pick(
                "该机器运行着网络的中枢，请先迁移中枢或解散网络",
                "It runs the network's hub: move the hub or dissolve the network first",
            ),
            RemoveRefusal::Older => self.pick(
                "本网络的中枢版本较旧，暂不支持在此卸载",
                "The network's hub is older and uninstalls nothing from here",
            ),
        }
    }

    pub(crate) fn machine_removed(&self, machine: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已移除 {machine}"),
            Lang::En => format!("{machine} removed"),
        }
    }

    pub(crate) fn machine_removed_reason(&self) -> &'static str {
        self.pick("已移除", "removed")
    }

    pub(crate) fn machine_key_range(&self) -> &'static str {
        self.pick("时段", "Range")
    }
}

/// Why a machine is only taken off its network, not uninstalled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RemoveRefusal {
    Member,
    App,
    Managed,
    Hub,
    Older,
}

impl Words {
    pub(crate) fn machine_share_nobody(&self) -> &'static str {
        self.pick("网络里没有可以共享的账号", "No account in the network to share it with")
    }
}

impl Words {
    pub(crate) fn machine_disk_left(&self, free: &str, total: &str) -> String {
        match self.lang {
            Lang::Zh => format!("余 {free}，共 {total}"),
            Lang::En => format!("{free} free of {total}"),
        }
    }

    pub(crate) fn machines_group_rename(&self, group: &str) -> String {
        match self.lang {
            Lang::Zh => format!("给「{group}」改名"),
            Lang::En => format!("Rename “{group}”"),
        }
    }

    pub(crate) fn machines_group_end(&self, group: &str) -> String {
        match self.lang {
            Lang::Zh => format!("解散「{group}」"),
            Lang::En => format!("Ungroup “{group}”"),
        }
    }

    pub(crate) fn machines_group_end_what(&self) -> &'static str {
        self.pick(
            "组里的机器都不再分组，机器本身不受影响。",
            "Its machines are no longer grouped; nothing else of them changes.",
        )
    }

    pub(crate) fn machines_group_end_go(&self) -> &'static str {
        self.pick("解散分组", "Ungroup")
    }

    pub(crate) fn machines_group_renamed(&self, from: &str, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("「{from}」已改名为「{to}」"),
            Lang::En => format!("“{from}” is now “{to}”"),
        }
    }

    pub(crate) fn machines_group_ended(&self, group: &str) -> String {
        match self.lang {
            Lang::Zh => format!("「{group}」已解散"),
            Lang::En => format!("“{group}” is ungrouped"),
        }
    }
}
