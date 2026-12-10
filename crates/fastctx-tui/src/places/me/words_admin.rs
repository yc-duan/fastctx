//! The words of a network's administration: its people, its settings,
//! dissolving it and moving its hub. They follow the graphical interface's
//! (`gui/src/app/people-words.ts`, `account-words.ts`).

use fastctx_types::hub_move::MoveStage;

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn admin_people(&self) -> &'static str {
        self.pick("成员", "People")
    }

    pub(crate) fn admin_settings(&self) -> &'static str {
        self.pick("网络", "Network")
    }

    pub(crate) fn admin_add(&self) -> &'static str {
        self.pick("加一个人", "Add a person")
    }

    pub(crate) fn admin_no_machines(&self) -> &'static str {
        self.pick("暂无机器", "no machines yet")
    }

    pub(crate) fn admin_machines(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 台机器"),
            Lang::En if count == 1 => "1 machine".into(),
            Lang::En => format!("{count} machines"),
        }
    }

    pub(crate) fn admin_locked(&self) -> &'static str {
        self.pick("已锁定", "locked")
    }

    pub(crate) fn admin_waiting(&self) -> &'static str {
        self.pick("等待同意", "waiting to agree")
    }

    pub(crate) fn admin_reset(&self) -> &'static str {
        self.pick("重设密码", "Reset password")
    }

    pub(crate) fn admin_lock(&self) -> &'static str {
        self.pick("锁定", "Lock")
    }

    pub(crate) fn admin_unlock(&self) -> &'static str {
        self.pick("解锁", "Unlock")
    }

    pub(crate) fn admin_make_admin(&self) -> &'static str {
        self.pick("转交管理员", "Hand over admin")
    }

    pub(crate) fn admin_remove(&self) -> &'static str {
        self.pick("移除此人", "Remove this person")
    }

    pub(crate) fn admin_role(&self) -> &'static str {
        self.pick("身份", "Role")
    }

    pub(crate) fn admin_role_member(&self) -> &'static str {
        self.pick("成员：可使用此人的全部机器", "Member: you can use every machine of theirs")
    }

    pub(crate) fn admin_role_visitor(&self) -> &'static str {
        self.pick(
            "访客：机器仅归此人所有，只能查看机器列表",
            "Visitor: their machines are theirs alone; you only see which there are",
        )
    }

    pub(crate) fn admin_make_visitor(&self) -> &'static str {
        self.pick("设为访客", "Make a visitor")
    }

    pub(crate) fn admin_make_member(&self) -> &'static str {
        self.pick("设为成员", "Make a member")
    }

    pub(crate) fn admin_cancel_member(&self) -> &'static str {
        self.pick("撤回成员邀请", "Keep as a visitor")
    }

    pub(crate) fn admin_visitor_title(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("将 {account} 设为访客？"),
            Lang::En => format!("Make {account} a visitor?"),
        }
    }

    pub(crate) fn admin_visitor_what(&self) -> &'static str {
        self.pick(
            "立即生效：不能再使用此人的机器，只能查看机器列表；此人给出的共享与协助一并收回。",
            "At once: you can no longer use their machines, only see which there are; what they shared and let assist is taken back.",
        )
    }

    pub(crate) fn admin_member_asked(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("等待 {account} 同意"),
            Lang::En => format!("Waiting for {account} to agree"),
        }
    }

    pub(crate) fn admin_member_cancelled(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{account} 仍为访客"),
            Lang::En => format!("{account} stays a visitor"),
        }
    }

    pub(crate) fn admin_add_title(&self) -> &'static str {
        self.pick("添加成员", "Add a person")
    }

    pub(crate) fn admin_name(&self) -> &'static str {
        self.pick("名称", "Name")
    }

    pub(crate) fn admin_initial_password(&self) -> &'static str {
        self.pick("初始密码", "Initial password")
    }

    pub(crate) fn admin_password_again(&self) -> &'static str {
        self.pick("确认密码", "Confirm password")
    }

    pub(crate) fn admin_add_go(&self) -> &'static str {
        self.pick("添加", "Add")
    }

    pub(crate) fn admin_added(&self, account: &str, address: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已添加 {account}：中枢服务器 {address}，账号 {account}"),
            Lang::En => format!("Added {account}: hub {address}, account {account}"),
        }
    }

    pub(crate) fn admin_reset_title(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("重设 {account} 的密码"),
            Lang::En => format!("Reset {account}'s password"),
        }
    }

    pub(crate) fn admin_reset_what(&self) -> &'static str {
        self.pick("已登录的设备不受影响", "Signed-in devices stay signed in")
    }

    pub(crate) fn admin_reset_go(&self) -> &'static str {
        self.pick("重设", "Reset")
    }

    pub(crate) fn admin_locked_said(&self, account: &str, locked: bool) -> String {
        match (self.lang, locked) {
            (Lang::Zh, true) => format!("已锁定 {account}"),
            (Lang::Zh, false) => format!("已解锁 {account}"),
            (Lang::En, true) => format!("Locked {account}"),
            (Lang::En, false) => format!("Unlocked {account}"),
        }
    }

    pub(crate) fn admin_make_admin_title(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("将管理员转交给 {account}？"),
            Lang::En => format!("Make {account} the administrator?"),
        }
    }

    pub(crate) fn admin_make_admin_what(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("转交后你将成为成员，{account} 可使用本网络的全部机器。"),
            Lang::En => {
                format!("You'll become a member, and {account} will be able to use every machine in the network.")
            }
        }
    }

    pub(crate) fn admin_make_admin_go(&self) -> &'static str {
        self.pick("转交", "Hand over")
    }

    pub(crate) fn admin_remove_title(&self, account: &str) -> String {
        match self.lang {
            Lang::Zh => format!("移除 {account}？"),
            Lang::En => format!("Remove {account}?"),
        }
    }

    pub(crate) fn admin_remove_what(&self, machines: &[String], projects: &[String]) -> String {
        match self.lang {
            Lang::Zh => {
                let mut said = "此操作无法撤销。".to_string();
                if !machines.is_empty() {
                    said.push_str(&format!("名下的机器 {} 随之移除。", machines.join("、")));
                }
                if !projects.is_empty() {
                    said.push_str(&format!("项目 {} 移入归档，可转交他人。", projects.join("、")));
                }
                said.push_str(
                    "共享与协助随之结束；TA 现在收到的协助下开的会话，会从那些机器（不在线的等上线后）和中枢上删除。",
                );
                said
            }
            Lang::En => {
                let mut said = "This cannot be undone. ".to_string();
                if !machines.is_empty() {
                    said.push_str(&format!("Their machines {} are removed with them. ", machines.join(", ")));
                }
                if !projects.is_empty() {
                    said.push_str(&format!(
                        "Projects {} are archived and can be handed to someone else. ",
                        projects.join(", ")
                    ));
                }
                said.push_str("Their shares and assistance end; the conversations they opened with the assistance they are given now are deleted from those machines (offline ones once back) and the hub.");
                said
            }
        }
    }

    pub(crate) fn admin_remove_go(&self) -> &'static str {
        self.pick("移除", "Remove")
    }

    pub(crate) fn admin_sign_up(&self) -> &'static str {
        self.pick("开放注册", "Open sign-up")
    }

    pub(crate) fn admin_sign_up_title(&self) -> &'static str {
        self.pick("开放注册？", "Open sign-up?")
    }

    pub(crate) fn admin_sign_up_what(&self) -> &'static str {
        self.pick(
            "可连接此中枢服务器的任何人均可自行注册访客账号；中枢服务器位于公网时，陌生人也可注册。",
            "Anyone who can reach this hub will be able to create a visitor account; if the hub is on the internet, strangers can too.",
        )
    }

    pub(crate) fn admin_sign_up_go(&self) -> &'static str {
        self.pick("开放", "Open")
    }

    pub(crate) fn admin_sign_up_said(&self, open: bool) -> &'static str {
        if open {
            self.pick("已开放注册", "Sign-up opened")
        } else {
            self.pick("已关闭注册", "Sign-up closed")
        }
    }

    pub(crate) fn admin_pace(&self) -> &'static str {
        self.pick("后台同步限速", "Background sync limit")
    }

    pub(crate) fn admin_pace_said(&self, rate: Option<u64>) -> String {
        match (self.lang, rate) {
            (Lang::Zh, Some(rate)) => format!("每秒 {} MB", megabytes(rate)),
            (Lang::Zh, None) => "不限".into(),
            (Lang::En, Some(rate)) => format!("{} MB a second", megabytes(rate)),
            (Lang::En, None) => "none".into(),
        }
    }

    pub(crate) fn admin_pace_what(&self) -> &'static str {
        self.pick(
            "机器之间的后台同步经中枢服务器转发时，合计每秒不超过下面的流量；查看对话与页面不受限制。不限速时，中枢服务器按排队情况自行调节。",
            "Background sync between machines through the server is kept to this much a second in all; reading conversations and pages is never limited. Without a limit, the server adjusts to how much is waiting.",
        )
    }

    pub(crate) fn admin_pace_on(&self) -> &'static str {
        self.pick("限速", "Limit")
    }

    pub(crate) fn admin_pace_rate(&self) -> &'static str {
        self.pick("每秒至多（MB）", "At most, MB a second")
    }

    pub(crate) fn admin_pace_range(&self) -> &'static str {
        self.pick("请填写 0.1 到 10000 之间的数", "Enter a number from 0.1 to 10000")
    }

    pub(crate) fn admin_seal(&self) -> &'static str {
        self.pick("启动时封存资产", "Seal assets at every start")
    }

    pub(crate) fn admin_seal_title(&self, on: bool) -> &'static str {
        if on {
            self.pick("启动时封存资产？", "Seal assets at every start?")
        } else {
            self.pick("启动时不再封存资产？", "Stop sealing assets at start?")
        }
    }

    pub(crate) fn admin_seal_what(&self, on: bool) -> &'static str {
        if on {
            self.pick(
                "中枢服务器每次启动后，所有机器暂时无法读取或同步资产（对话时间线等），须在此确认后放开。用于防止整机镜像恢复后、核对之前有人按旧授权读取资产；代价是每次重启都需确认一次。下次启动生效。",
                "Each time the hub starts, no machine reads or syncs assets (conversation timelines and the like) until you open them here. It keeps anyone from reading assets under old grants after a whole-machine restore, before you have checked; the price is a click after every restart. Takes effect at the next start.",
            )
        } else {
            self.pick(
                "中枢服务器启动后直接放开资产，不再等待确认。下次启动生效。",
                "The hub opens assets as it starts, without waiting for you. Takes effect at the next start.",
            )
        }
    }

    pub(crate) fn admin_seal_go(&self, on: bool) -> &'static str {
        if on { self.pick("开启", "Turn on") } else { self.pick("关闭", "Turn off") }
    }

    pub(crate) fn admin_open_assets(&self) -> &'static str {
        self.pick("放开资产", "Open assets")
    }

    pub(crate) fn admin_open_assets_title(&self) -> &'static str {
        self.pick("放开中枢服务器的资产？", "Open the hub's assets?")
    }

    pub(crate) fn admin_open_assets_what(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("资产已封存：{why}。请确认账号、共享与项目无误后再放开。"),
            Lang::En => format!("Assets are sealed: {why}. Check accounts, shares and projects before you open them."),
        }
    }

    pub(crate) fn admin_open_assets_go(&self) -> &'static str {
        self.pick("放开", "Open")
    }

    pub(crate) fn admin_dissolve(&self) -> &'static str {
        self.pick("解散网络", "Dissolve network")
    }

    pub(crate) fn admin_dissolve_title(&self, hub: &str) -> String {
        match self.lang {
            Lang::Zh => format!("解散 {hub}？"),
            Lang::En => format!("Dissolve {hub}?"),
        }
    }

    pub(crate) fn admin_dissolve_what(&self, hub: &str, away: usize) -> String {
        match self.lang {
            Lang::Zh => {
                let away = if away > 0 {
                    format!("当前离线的 {away} 台将在下次上线时离开。")
                } else {
                    String::new()
                };
                format!(
                    "所有机器与手机将离开 {hub}，入网码作废，此后无法再加入，不可撤回。{away}各电脑上的 Fastctx 保留，本网络同步的数据一并清除。"
                )
            }
            Lang::En => {
                let away = if away > 0 {
                    format!(" The {away} offline now leave when they're next online.")
                } else {
                    String::new()
                };
                format!(
                    "Every machine and phone leaves {hub}, its codes stop working, and no one can join it again. This cannot be undone.{away} Fastctx stays on every computer; what this network synced to them is cleared."
                )
            }
        }
    }

    pub(crate) fn admin_dissolve_go(&self) -> &'static str {
        self.pick("解散", "Dissolve")
    }

    pub(crate) fn admin_move(&self) -> &'static str {
        self.pick("迁移中枢", "Move the hub")
    }

    pub(crate) fn admin_on(&self, on: bool) -> &'static str {
        if on { self.pick("开", "on") } else { self.pick("关", "off") }
    }

    pub(crate) fn move_choose(&self) -> &'static str {
        self.pick("选一台接手中枢服务器", "Choose the machine to take the hub")
    }

    pub(crate) fn move_title(&self, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("将中枢服务器迁移到 {to}？"),
            Lang::En => format!("Move the hub to {to}?"),
        }
    }

    pub(crate) fn move_sleeps(&self) -> &'static str {
        self.pick(
            "该机器会睡眠，睡眠时整个网络无法连接中枢服务器",
            "It sleeps; while it does, no machine reaches the hub",
        )
    }

    pub(crate) fn move_what(&self) -> &'static str {
        self.pick(
            "迁移中枢服务器的整个目录（账号、机器、权限、项目、信），身份不变，无需重新登录。复制期间照常服务，仅切换时短暂暂停；之后旧位置将连入的机器转至新位置，直至全部完成迁移。旧数据停用但不删除。",
            "The hub's whole directory moves (accounts, machines, rights, projects, letters), its identity unchanged; nobody signs in again. It keeps serving while it copies and pauses only for the switch; then the old place forwards each machine that comes to it until all have followed. The old data is disabled, not deleted.",
        )
    }

    pub(crate) fn move_addresses(&self) -> &'static str {
        self.pick("其他机器的连接地址", "Where others connect to it")
    }

    pub(crate) fn move_port(&self) -> &'static str {
        self.pick("端口", "Port")
    }

    pub(crate) fn move_pick_one(&self) -> &'static str {
        self.pick("请至少选择一个地址", "Choose at least one address")
    }

    pub(crate) fn move_port_wrong(&self) -> &'static str {
        self.pick("端口须为 1 到 65535 之间的数", "A port is a number from 1 to 65535")
    }

    pub(crate) fn move_type_name(&self, hub: &str) -> String {
        match self.lang {
            Lang::Zh => format!("输入网络名称 {hub} 确认"),
            Lang::En => format!("Type {hub} to confirm"),
        }
    }

    pub(crate) fn move_go(&self) -> &'static str {
        self.pick("迁移", "Move")
    }

    pub(crate) fn move_why_not(&self, why: &str) -> &'static str {
        if why.contains("hosts_hub") || why.contains("the hub runs there now") {
            self.pick("中枢服务器位于此机器", "The hub is on it")
        } else if why.contains("it is offline") {
            self.pick("离线", "Offline")
        } else if why.contains("the hub is moving to") {
            self.pick("正在迁移", "A move is under way")
        } else if why.starts_with("it runs a fastctx that cannot take the hub") {
            self.pick("该机器的 Fastctx 版本过旧", "Its Fastctx is too old")
        } else if why.contains("the hub runs on Windows and Linux") {
            self.pick("中枢服务器只能装在 Windows 和 Linux 上", "The hub runs on Windows and Linux")
        } else {
            self.pick("不能接手", "Cannot take it")
        }
    }

    pub(crate) fn move_stage(&self, stage: MoveStage) -> &'static str {
        match stage {
            MoveStage::Preparing => self.pick("准备", "Prepare"),
            MoveStage::Service => self.pick("安装中枢服务器", "Install the hub"),
            MoveStage::Reaching => self.pick("连接新位置", "Reach the new place"),
            MoveStage::Copying => self.pick("复制记录", "Copy the records"),
            MoveStage::Switching => self.pick("切换", "Switch"),
            MoveStage::Following => self.pick("等待各机器迁移", "Wait for every machine"),
            MoveStage::Done => self.pick("完成", "Done"),
            MoveStage::Cancelled => self.pick("已取消", "Called off"),
        }
    }

    pub(crate) fn move_to(&self, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("正在迁移到 {to}"),
            Lang::En => format!("Moving to {to}"),
        }
    }

    pub(crate) fn move_moved(&self, to: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已迁移到 {to}"),
            Lang::En => format!("Moved to {to}"),
        }
    }

    pub(crate) fn move_install_there(&self, machine: &str, windows: bool) -> String {
        let command = if windows { "fastctx hub arrive" } else { "sudo fastctx hub arrive" };
        match self.lang {
            Lang::Zh => format!("在 {machine} 的 Fastctx 中点击「安装」，或在其终端中运行：{command}"),
            Lang::En => format!("In Fastctx on {machine}, press Install, or run in its terminal: {command}"),
        }
    }

    pub(crate) fn move_call_off(&self) -> &'static str {
        self.pick("取消迁移", "Call off the move")
    }

    pub(crate) fn move_retry(&self) -> &'static str {
        self.pick("重试", "Try again")
    }

    pub(crate) fn move_following(&self, machines: usize, devices: usize) -> String {
        match self.lang {
            Lang::Zh => {
                let parts: Vec<String> = [
                    (machines > 0).then(|| format!("{machines} 台机器")),
                    (devices > 0).then(|| format!("{devices} 台设备")),
                ]
                .into_iter()
                .flatten()
                .collect();
                if parts.is_empty() { "均已迁移".into() } else { format!("{}尚未迁移", parts.join("、")) }
            }
            Lang::En => {
                let parts: Vec<String> = [
                    (machines > 0).then(|| format!("{machines} machine{}", if machines == 1 { "" } else { "s" })),
                    (devices > 0).then(|| format!("{devices} device{}", if devices == 1 { "" } else { "s" })),
                ]
                .into_iter()
                .flatten()
                .collect();
                if parts.is_empty() {
                    "Everything followed".into()
                } else {
                    format!("{} not followed yet", parts.join(" and "))
                }
            }
        }
    }

    pub(crate) fn move_old(&self, old: &fastctx_types::hub_move::OldPlace) -> &'static str {
        use fastctx_types::hub_move::OldPlace;
        match old {
            OldPlace::Forwarding => self.pick("旧位置转发中", "The old place forwards"),
            OldPlace::Stopped { .. } => {
                self.pick("旧位置已停止，数据停用未删除", "The old place stopped; its data is disabled, not deleted")
            }
            OldPlace::Deleting { .. } => self.pick("正在删除旧数据", "Deleting the old data"),
            OldPlace::Deleted { .. } => self.pick("旧数据已删除", "The old data is deleted"),
        }
    }

    pub(crate) fn move_stop(&self) -> &'static str {
        self.pick("停止旧位置的转发", "Stop forwarding")
    }

    pub(crate) fn move_stop_title(&self) -> &'static str {
        self.pick("停止旧位置的转发？", "Stop the old place forwarding?")
    }

    pub(crate) fn move_stop_what(&self, names: &[String]) -> String {
        match self.lang {
            Lang::Zh => {
                let names =
                    if names.is_empty() { String::new() } else { format!("{} 尚未迁移，", names.join("、")) };
                format!("{names}停止后须在这些机器上重新登录，登录后仍为同一台机器。")
            }
            Lang::En => {
                let names =
                    if names.is_empty() { String::new() } else { format!("{} have not followed; ", names.join(", ")) };
                format!("{names}after this they sign in again there, and stay the same machines.")
            }
        }
    }

    pub(crate) fn move_delete(&self) -> &'static str {
        self.pick("删除旧数据", "Delete the old data")
    }

    pub(crate) fn move_delete_title(&self) -> &'static str {
        self.pick("删除旧位置的数据？", "Delete the old place's data?")
    }

    pub(crate) fn move_delete_what(&self) -> &'static str {
        self.pick(
            "删除后无法回退到旧位置。",
            "Once the hub's data at the old place is deleted, there is no going back to it.",
        )
    }
}

/// A rate in bytes a second, in megabytes, to one decimal where needed.
fn megabytes(rate: u64) -> String {
    let value = (rate as f64 / 100_000.0).round() / 10.0;
    if value.fract() == 0.0 { format!("{value:.0}") } else { format!("{value:.1}") }
}
