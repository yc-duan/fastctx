//! The words of a network's updates as the machines place shows them. They
//! follow the graphical interface's (`gui/src/app/update-view-words.ts`).

use fastctx_types::update::{ActionReason, FailureReason, Via};

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn updates_title(&self) -> &'static str {
        self.pick("更新", "Updates")
    }

    pub(crate) fn updates_of(&self, hub: &str) -> String {
        match self.lang {
            Lang::Zh => format!("更新 · {hub}"),
            Lang::En => format!("Updates · {hub}"),
        }
    }

    pub(crate) fn updates_versions(&self) -> &'static str {
        self.pick("版本", "Versions")
    }

    pub(crate) fn updates_machines(&self) -> &'static str {
        self.pick("机器", "Machines")
    }

    pub(crate) fn updates_policy(&self) -> &'static str {
        self.pick("网络的更新", "Network updates")
    }

    pub(crate) fn updates_on(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 台"),
            Lang::En => format!("{count}"),
        }
    }

    pub(crate) fn updates_newest(&self) -> &'static str {
        self.pick("已是最新", "Up to date")
    }

    pub(crate) fn updates_behind(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("可更新到 {version}"),
            Lang::En => format!("{version} available"),
        }
    }

    pub(crate) fn updates_fetching(&self, percent: Option<u64>, via: Option<&Via>) -> String {
        let part = percent.map(|percent| format!(" {percent}%")).unwrap_or_default();
        match (self.lang, via) {
            (Lang::Zh, Some(Via::Github)) => format!("下载中{part}，从 GitHub"),
            (Lang::Zh, Some(Via::Network)) => format!("下载中{part}，经网络"),
            (Lang::Zh, None) => format!("下载中{part}"),
            (Lang::En, Some(Via::Github)) => format!("Downloading{part} from GitHub"),
            (Lang::En, Some(Via::Network)) => format!("Downloading{part} through the network"),
            (Lang::En, None) => format!("Downloading{part}"),
        }
    }

    pub(crate) fn updates_ready(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{version} 已下载，等待安装"),
            Lang::En => format!("{version} downloaded, waiting to install"),
        }
    }

    pub(crate) fn updates_waiting_idle(&self) -> &'static str {
        self.pick("等待当前工作结束", "Waiting for the work under way to finish")
    }

    pub(crate) fn updates_waiting_app(&self) -> &'static str {
        self.pick("该机器下次打开 Fastctx 时更新", "Updates when Fastctx is next opened there")
    }

    pub(crate) fn updates_waiting_sign_in(&self) -> &'static str {
        self.pick("登录后更新", "Updates once someone signs in there")
    }

    pub(crate) fn updates_installing(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("正在安装 {version}"),
            Lang::En => format!("Installing {version}"),
        }
    }

    pub(crate) fn updates_renewing(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("正在切换到 {version}"),
            Lang::En => format!("Switching to {version}"),
        }
    }

    pub(crate) fn updates_administrator(&self) -> &'static str {
        self.pick("正在更新开机服务", "Updating its startup service")
    }

    pub(crate) fn updates_repairing(&self, layer: &str) -> String {
        match self.lang {
            Lang::Zh => format!("正在修复：{layer}"),
            Lang::En => format!("Repairing: {layer}"),
        }
    }

    pub(crate) fn updates_due(&self, version: &str, by: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已安排：上线后更新到 {version}（{by}）"),
            Lang::En => format!("Scheduled: updates to {version} when back (by {by})"),
        }
    }

    pub(crate) fn updates_due_blocked(&self, version: &str, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已安排更新到 {version}，但{why}"),
            Lang::En => format!("Scheduled for {version}, but {why}"),
        }
    }

    pub(crate) fn updates_failed(&self, version: &str, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("未能更新到 {version}：{why}"),
            Lang::En => format!("Did not update to {version}: {why}"),
        }
    }

    pub(crate) fn updates_repair_due(&self, by: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已安排：上线后修复（{by}）"),
            Lang::En => format!("Scheduled: repaired when back (by {by})"),
        }
    }

    pub(crate) fn updates_repair_due_blocked(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("已安排修复，但{why}"),
            Lang::En => format!("A repair is scheduled, but {why}"),
        }
    }

    pub(crate) fn updates_repair_failed(&self) -> &'static str {
        self.pick("上次修复未完成", "The last repair did not finish")
    }

    pub(crate) fn updates_unknown(&self) -> &'static str {
        self.pick("运行版本未知", "Not known yet what it runs")
    }

    pub(crate) fn updates_phone(&self) -> &'static str {
        self.pick("手机需在本机更新", "A phone updates on itself")
    }

    pub(crate) fn updates_minimum_mark(&self) -> &'static str {
        self.pick("提醒", "Reminder")
    }

    pub(crate) fn updates_rollout_mark(&self, share: u8) -> String {
        match self.lang {
            Lang::Zh => format!("推广 {share}%"),
            Lang::En => format!("Rollout {share}%"),
        }
    }

    pub(crate) fn updates_withdrawn(&self) -> &'static str {
        self.pick("已撤回", "Withdrawn")
    }

    pub(crate) fn connection_minimum(&self) -> &'static str {
        self.pick("连接所需版本", "Connection minimum")
    }

    pub(crate) fn updates_minimum(&self) -> &'static str {
        self.pick("更新提醒版本", "Update reminder")
    }

    pub(crate) fn updates_no_minimum(&self) -> &'static str {
        self.pick("未设置", "None")
    }

    pub(crate) fn updates_managed_auto(&self) -> &'static str {
        self.pick("受管机器自动更新", "Managed machines update by themselves")
    }

    pub(crate) fn updates_rollout(&self) -> &'static str {
        self.pick("分批推广", "Staged rollout")
    }

    pub(crate) fn updates_no_rollout(&self) -> &'static str {
        self.pick("不分批", "All at once")
    }

    pub(crate) fn updates_rollout_said(
        &self,
        version: &str,
        share: u8,
        first: usize,
        paused: bool,
        stopped: bool,
    ) -> String {
        let state = match (self.lang, stopped, paused) {
            (Lang::Zh, true, _) => "，已停止",
            (Lang::Zh, false, true) => "，已暂停",
            (Lang::En, true, _) => ", stopped",
            (Lang::En, false, true) => ", paused",
            _ => "",
        };
        match self.lang {
            Lang::Zh if first > 0 => format!("{version}：优先 {first} 台，其余 {share}%{state}"),
            Lang::Zh => format!("{version}：其余 {share}%{state}"),
            Lang::En if first > 0 => format!("{version}: {first} first, {share}% of the rest{state}"),
            Lang::En => format!("{version}: {share}% of machines{state}"),
        }
    }

    pub(crate) fn updates_stopped_by(&self, machine: &str, what: &str) -> String {
        match self.lang {
            Lang::Zh => format!("{machine} {what}，推广已停止：此版本机器的故障比例高于其余机器"),
            Lang::En => {
                format!("{machine}: {what}; the rollout stopped, machines on it ran into more trouble than the rest")
            }
        }
    }

    pub(crate) fn updates_withdraw_menu(&self) -> &'static str {
        self.pick("撤回的版本", "Withdrawn versions")
    }

    pub(crate) fn updates_withdraw(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("撤回 {version}"),
            Lang::En => format!("Withdraw {version}"),
        }
    }

    pub(crate) fn updates_restore(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("恢复 {version}"),
            Lang::En => format!("Restore {version}"),
        }
    }

    pub(crate) fn updates_withdraw_title(&self, version: &str) -> String {
        match self.lang {
            Lang::Zh => format!("撤回 {version}？"),
            Lang::En => format!("Withdraw {version}?"),
        }
    }

    pub(crate) fn updates_withdraw_what(&self) -> &'static str {
        self.pick(
            "任何机器都不会再更新到此版本，包括明确指定的；已更新的不受影响。",
            "No machine updates to it any more, even when asked by name; those on it already stay.",
        )
    }

    pub(crate) fn updates_withdraw_go(&self) -> &'static str {
        self.pick("撤回", "Withdraw")
    }

    pub(crate) fn updates_update_to(&self) -> &'static str {
        self.pick("更新到…", "Update to…")
    }

    pub(crate) fn updates_ways(&self) -> &'static str {
        self.pick("更新方式", "How they update")
    }

    pub(crate) fn updates_cancel(&self) -> &'static str {
        self.pick("撤销安排", "Take the arrangement back")
    }

    pub(crate) fn updates_repair(&self) -> &'static str {
        self.pick("修复", "Repair")
    }

    pub(crate) fn updates_cancel_repair(&self) -> &'static str {
        self.pick("撤销修复", "Take the repair back")
    }

    pub(crate) fn updates_chosen(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("所选 {count} 台"),
            Lang::En if count == 1 => "1 machine chosen".into(),
            Lang::En => format!("{count} machines chosen"),
        }
    }

    pub(crate) fn updates_of_them(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("{count} 台可以"),
            Lang::En => format!("{count} may"),
        }
    }

    pub(crate) fn updates_none_may(&self) -> &'static str {
        self.pick("所选机器都不能", "None of those chosen may")
    }

    pub(crate) fn updates_not_newer(&self) -> &'static str {
        self.pick("不高于所选机器运行的版本", "Not above what those chosen run")
    }

    /// What came of an act on machines (`updates_acts.rs`: 0 updating to
    /// a version, 1 taking it back, 2 repairing, 3 taking a repair back):
    /// how many went through, and why each other did not.
    pub(crate) fn updates_scheduled(&self, act: u8, done: usize, failed: &[String]) -> String {
        let what = match (self.lang, act) {
            (Lang::Zh, 1) => format!("已撤销 {done} 台的安排"),
            (Lang::Zh, 2) => format!("已安排修复 {done} 台"),
            (Lang::Zh, 3) => format!("已撤销 {done} 台的修复"),
            (Lang::Zh, _) => format!("已安排 {done} 台"),
            (Lang::En, 1) => format!("{done} arrangements taken back"),
            (Lang::En, 2) => format!("{done} repairs scheduled"),
            (Lang::En, 3) => format!("{done} repairs taken back"),
            (Lang::En, _) => format!("{done} scheduled"),
        };
        let failed = failed.join(self.listed());
        match (self.lang, failed.is_empty()) {
            (_, true) => what,
            (Lang::Zh, false) => format!("{what}；未能办成：{failed}"),
            (Lang::En, false) => format!("{what}; not done: {failed}"),
        }
    }

    pub(crate) fn updates_set_ways(&self, done: usize, failed: &[String]) -> String {
        let failed = failed.join(self.listed());
        match (self.lang, failed.is_empty()) {
            (Lang::Zh, true) => format!("已更改 {done} 台"),
            (Lang::Zh, false) => format!("已更改 {done} 台；未能更改：{failed}"),
            (Lang::En, true) => format!("{done} changed"),
            (Lang::En, false) => format!("{done} changed; not changed: {failed}"),
        }
    }

    pub(crate) fn updates_hub_old(&self) -> &'static str {
        self.pick("中枢为旧版本，更新中枢后方可在此管理更新", "The hub is older: update it to manage updates here")
    }

    pub(crate) fn updates_unread(&self, why: &str) -> String {
        match self.lang {
            Lang::Zh => format!("无法读取中枢的更新状态：{why}"),
            Lang::En => format!("Could not read the hub's updates: {why}"),
        }
    }

    pub(crate) fn updates_rollout_version(&self) -> &'static str {
        self.pick("版本", "Version")
    }

    pub(crate) fn updates_rollout_share(&self) -> &'static str {
        self.pick("其余机器", "Other machines")
    }

    pub(crate) fn updates_rollout_share_hint(&self) -> &'static str {
        self.pick("0 到 100：其余机器中先拿到它的百分比", "0 to 100: the hundredths of the other machines that take it")
    }

    pub(crate) fn updates_rollout_first(&self) -> &'static str {
        self.pick("优先推送", "First")
    }

    pub(crate) fn updates_rollout_start(&self) -> &'static str {
        self.pick("开始推广", "Start rollout")
    }

    pub(crate) fn updates_rollout_change(&self) -> &'static str {
        self.pick("修改推广", "Change the rollout")
    }

    pub(crate) fn updates_rollout_end(&self) -> &'static str {
        self.pick("结束推广", "End rollout")
    }

    pub(crate) fn updates_rollout_pause(&self) -> &'static str {
        self.pick("暂停", "Pause")
    }

    pub(crate) fn updates_rollout_paused(&self) -> &'static str {
        self.pick("已暂停", "Paused")
    }

    pub(crate) fn updates_rollout_resume(&self) -> &'static str {
        self.pick("继续", "Resume")
    }

    pub(crate) fn updates_share_rule(&self) -> &'static str {
        self.pick("请填写 0 到 100 之间的整数", "A whole number from 0 to 100")
    }

    pub(crate) fn updates_key_tick(&self) -> &'static str {
        self.pick("勾选", "Tick")
    }

    pub(crate) fn updates_key_all(&self) -> &'static str {
        self.pick("全选", "All")
    }

    pub(crate) fn updates_key_acts(&self) -> &'static str {
        self.pick("操作", "Act")
    }

    pub(crate) fn updates_auto(&self) -> &'static str {
        self.pick("自动", "auto")
    }

    pub(crate) fn updates_owner(&self) -> &'static str {
        self.pick("主人", "Owner")
    }

    pub(crate) fn updates_runs(&self) -> &'static str {
        self.pick("运行", "Runs")
    }

    pub(crate) fn updates_state(&self) -> &'static str {
        self.pick("状态", "State")
    }

    pub(crate) fn updates_way(&self) -> &'static str {
        self.pick("方式", "Way")
    }

    pub(crate) fn updates_github(&self) -> &'static str {
        self.pick("GitHub", "GitHub")
    }

    pub(crate) fn updates_github_said(&self, reached: Option<bool>) -> &'static str {
        match reached {
            Some(true) => self.pick("连得上", "Reached"),
            Some(false) => self.pick("连不上，经网络取包", "Not reached; packages come through the network"),
            None => self.pick("还没查过", "Not looked yet"),
        }
    }

    pub(crate) fn updates_relays(&self) -> &'static str {
        self.pick("替别的机器取安装包", "Fetches packages for others")
    }

    pub(crate) fn updates_can(&self) -> &'static str {
        self.pick("可做", "May")
    }

    pub(crate) fn updates_yes(&self) -> &'static str {
        self.pick("可以", "Yes")
    }

    pub(crate) fn updates_none(&self) -> &'static str {
        self.pick("无", "None")
    }

    /// Why something cannot be done to a machine.
    pub(crate) fn updates_reason(&self, reason: &ActionReason) -> &'static str {
        match reason {
            ActionReason::NotOwner => self.pick("无权管理此机器", "Not yours to manage"),
            ActionReason::Visitor => self.pick("访客的机器仅归其本人", "A visitor's machine is theirs alone"),
            ActionReason::Phone => self.updates_phone(),
            ActionReason::TooOld => self.pick("版本过旧，仅可更新到最新版", "Too old: it only updates to the newest"),
            ActionReason::Development => self.pick("开发版不参与更新", "A development build takes no updates"),
            ActionReason::Offline => self.pick("离线", "Offline"),
            ActionReason::UnknownVersion => self.updates_unknown(),
            ActionReason::MissingMachine => self.pick("该机器已不在网络中", "No longer in the network"),
            ActionReason::NoPackage => self.pick("此版本无对应安装包", "No package for it in this version"),
            ActionReason::NotNewer => self.pick("已是此版本或更高版本", "Already on it or newer"),
            ActionReason::Unavailable => self.pick("此版本暂不可用", "This version is not available"),
            ActionReason::Other => self.pick("无法执行", "Cannot be done"),
        }
    }

    /// Why an update did not go through.
    pub(crate) fn updates_failure(&self, reason: &FailureReason) -> &'static str {
        match reason {
            FailureReason::NoPackage => self.pick("此版本无对应安装包", "no package for it in this version"),
            FailureReason::Signature => self.pick("安装包签名不匹配", "the package's signature did not match"),
            FailureReason::Disk => self.pick("磁盘无法写入", "the disk could not be written"),
            FailureReason::NotNewer => self.pick("不高于当前运行版本", "it is not above what runs"),
            FailureReason::Withdrawn => self.pick("网络已撤回此版本", "the network withdrew it"),
            FailureReason::Sources { .. } => self.pick("所有来源均无法获取此版本", "no source could provide it"),
            FailureReason::Installer { .. } => self.pick("安装程序执行失败", "the installer failed"),
            FailureReason::Other => self.pick("安装失败", "installing failed"),
        }
    }
}
