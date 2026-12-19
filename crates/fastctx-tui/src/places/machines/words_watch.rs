//! The words of what the hub keeps of the network: its alerts, and its
//! record of changes to machines and accounts. They follow the graphical
//! interface's (`gui/src/app/trouble-words.ts`, `account-words.ts`).

use fastctx_types::accounts::{MemberKind, TokenWay};
use fastctx_types::machine_log::Action;
use fastctx_types::trouble::{Trouble, TroubleKind};
use fastctx_types::uninstall::Then;
use jiff::civil::Weekday;

use crate::words::{Lang, Words};

/// A rate in bytes a second, in megabytes, whole where it is.
fn megabytes(rate: u64) -> String {
    let value = rate as f64 / 1_000_000.0;
    if value.fract() == 0.0 { format!("{value:.0}") } else { format!("{value:.1}") }
}

/// Dollars kept in millionths, whole.
fn dollars(usd: &fastctx_types::usage::Usd) -> String {
    format!("${:.0}", usd.0 as f64 / 1_000_000.0)
}

impl Words {
    pub(crate) fn troubles_title(&self) -> &'static str {
        self.pick("告警", "Alerts")
    }

    pub(crate) fn troubles_none(&self) -> &'static str {
        self.pick("近 7 天没有告警", "No alerts in the last 7 days")
    }

    pub(crate) fn troubles_today(&self) -> &'static str {
        self.pick("今天", "Today")
    }

    pub(crate) fn troubles_weekday(&self, day: Weekday) -> String {
        let at = day.to_monday_zero_offset() as usize;
        match self.lang {
            Lang::Zh => format!("周{}", ["一", "二", "三", "四", "五", "六", "日"][at]),
            Lang::En => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][at].to_string(),
        }
    }

    /// The open alerts of the week, counted where the machines are listed.
    pub(crate) fn troubles_count(&self, count: usize) -> String {
        match self.lang {
            Lang::Zh => format!("告警 {count}"),
            Lang::En if count == 1 => "1 alert".to_string(),
            Lang::En => format!("{count} alerts"),
        }
    }

    /// Said after what happened, once it is over.
    pub(crate) fn troubles_over(&self) -> &'static str {
        self.pick("，已恢复", ", recovered")
    }

    /// A bound the hub names, by its plain name; one this release does not
    /// know, as named.
    pub(crate) fn troubles_bound<'a>(&self, bound: &'a str) -> &'a str {
        match (self.lang, bound) {
            (Lang::Zh, "link.frames") => "发往中枢服务器的队列",
            (Lang::Zh, "log.waiting") => "日志队列",
            (Lang::Zh, "hub.input") => "接收队列",
            (Lang::Zh, "storage.node.writes") => "记录的写入队列",
            (Lang::Zh, "storage.book.writes") => "活动账本的写入队列",
            (Lang::Zh, "storage.hub.writes") => "中枢记录的写入队列",
            (Lang::En, "link.frames") => "Queue to the hub",
            (Lang::En, "log.waiting") => "Log queue",
            (Lang::En, "hub.input") => "Incoming queue",
            (Lang::En, "storage.node.writes") => "Record write queue",
            (Lang::En, "storage.book.writes") => "Activity book write queue",
            (Lang::En, "storage.hub.writes") => "Hub record write queue",
            _ => bound,
        }
    }

    /// What happened, short.
    pub(crate) fn troubles_what(&self, trouble: &Trouble) -> String {
        let zh = self.lang == Lang::Zh;
        match trouble.kind {
            TroubleKind::Silent => self.pick("失去联系", "Went silent").into(),
            TroubleKind::Drops => self.pick("频繁断线", "Dropping often").into(),
            TroubleKind::Stuck => self.pick("卡住", "Stuck").into(),
            TroubleKind::Near => self.pick("接近上限", "Near a limit").into(),
            TroubleKind::Damaged => self.pick("记录损坏", "Records damaged").into(),
            TroubleKind::Violations => self.pick("运行异常", "Misbehaving").into(),
            TroubleKind::Outage => match (zh, trouble.count) {
                (true, Some(count)) => format!("{count} 台服务器同时失去联系"),
                (true, None) => "多台服务器同时失去联系".into(),
                (false, Some(count)) => format!("{count} servers went silent together"),
                (false, None) => "Servers went silent together".into(),
            },
            TroubleKind::Hub if trouble.near.is_some() => self.pick("中枢服务器接近上限", "Hub near a limit").into(),
            TroubleKind::Hub => self.pick("中枢服务器繁忙", "Hub overloaded").into(),
            TroubleKind::Rollout => match (zh, &trouble.version) {
                (true, Some(version)) => format!("{version} 的推广已停止"),
                (true, None) => "推广已停止".into(),
                (false, Some(version)) => format!("Rollout of {version} stopped"),
                (false, None) => "Rollout stopped".into(),
            },
            TroubleKind::Migration => self.pick("旧记录无法迁移", "Earlier records not moving").into(),
            TroubleKind::Other => self.pick("出现异常", "Something went wrong").into(),
        }
    }

    /// How long, how many, or which bound; empty where there is no more.
    pub(crate) fn troubles_detail(&self, trouble: &Trouble) -> String {
        let zh = self.lang == Lang::Zh;
        let near = trouble.near.as_ref().map(|near| {
            let bound = self.troubles_bound(&near.bound);
            if zh { format!("{bound}已用 {}%", near.used) } else { format!("{bound} {}% full", near.used) }
        });
        match (trouble.kind, zh) {
            (TroubleKind::Silent, true) => trouble.seconds.map(|s| format!("{s} 秒无响应")).unwrap_or_default(),
            (TroubleKind::Silent, false) => trouble.seconds.map(|s| format!("No answer for {s} s")).unwrap_or_default(),
            (TroubleKind::Drops, true) => trouble.count.map(|n| format!("一小时内重连 {n} 次")).unwrap_or_default(),
            (TroubleKind::Drops, false) => {
                trouble.count.map(|n| format!("Reconnected {n} times within an hour")).unwrap_or_default()
            }
            (TroubleKind::Stuck, true) => trouble.seconds.map(|s| format!("有任务 {s} 秒无进展")).unwrap_or_default(),
            (TroubleKind::Stuck, false) => {
                trouble.seconds.map(|s| format!("Work stalled for {s} s")).unwrap_or_default()
            }
            (TroubleKind::Near, _) => near.unwrap_or_default(),
            (TroubleKind::Damaged, true) => match trouble.count {
                Some(count) => format!("{count} 份旧记录无法读取，原件另存 30 天"),
                None => "部分记录可能已丢失".into(),
            },
            (TroubleKind::Damaged, false) => match trouble.count {
                Some(count) => format!("{count} earlier records unreadable; originals kept 30 days"),
                None => "Some records may be lost".into(),
            },
            (TroubleKind::Violations, _) => {
                self.pick("本机服务持续违反运行规则", "Its local service keeps breaking its rules").into()
            }
            (TroubleKind::Hub, true) => {
                near.unwrap_or_else(|| trouble.seconds.map(|s| format!("任务最长等待 {s} 秒")).unwrap_or_default())
            }
            (TroubleKind::Hub, false) => {
                near.unwrap_or_else(|| trouble.seconds.map(|s| format!("Work waited up to {s} s")).unwrap_or_default())
            }
            (TroubleKind::Rollout, _) => {
                self.pick("此版本机器的故障更多", "Machines on it ran into more trouble than the rest").into()
            }
            (TroubleKind::Migration, true) => match trouble.count {
                Some(count) => format!("有 {count} 类旧记录迁移失败，正在重试"),
                None => "正在重试".into(),
            },
            (TroubleKind::Migration, false) => match trouble.count {
                Some(count) => format!("{count} kinds of earlier records keep failing to move; still retrying"),
                None => "Still retrying".into(),
            },
            (TroubleKind::Outage | TroubleKind::Other, _) => String::new(),
        }
    }

    pub(crate) fn log_title(&self) -> &'static str {
        self.pick("变更记录", "Changes")
    }

    pub(crate) fn log_empty(&self) -> &'static str {
        self.pick("暂无记录", "No changes yet")
    }

    pub(crate) fn log_earlier(&self) -> &'static str {
        self.pick("更早", "Earlier")
    }

    pub(crate) fn log_unverified(&self) -> &'static str {
        self.pick("未验证", "unverified")
    }

    pub(crate) fn log_by(&self) -> &'static str {
        self.pick("由", "By")
    }

    pub(crate) fn log_at(&self) -> &'static str {
        self.pick("时间", "When")
    }

    pub(crate) fn log_from(&self) -> &'static str {
        self.pick("来自", "From")
    }

    pub(crate) fn log_outcome(&self) -> &'static str {
        self.pick("结果", "Outcome")
    }

    pub(crate) fn log_done(&self) -> &'static str {
        self.pick("已完成", "Done")
    }

    pub(crate) fn log_refused(&self, reason: &str) -> String {
        match self.lang {
            Lang::Zh => format!("被拒：{reason}"),
            Lang::En => format!("Refused: {reason}"),
        }
    }

    pub(crate) fn log_account(&self) -> &'static str {
        self.pick("账号", "Account")
    }

    /// What a change was, in a line; none for the kinds the record keeps
    /// but does not show.
    pub(crate) fn log_said(&self, action: &Action) -> Option<String> {
        if self.lang == Lang::Zh { self.log_said_zh(action) } else { self.log_said_en(action) }
    }

    fn log_said_zh(&self, action: &Action) -> Option<String> {
        Some(match action {
            Action::Share { machine, to, shared: true, .. } => format!("把 {machine} 共享给 {to}"),
            Action::Share { machine, to, .. } => format!("收回 {machine} 对 {to} 的共享"),
            Action::Assist { machine, to, agent, assisting: false, .. } => {
                format!("结束 {machine} 上的 {} 对 {to} 的协助", self.agent(agent.as_str()))
            }
            Action::Assist { machine, to, agent, until, weekly, daily, five_hour, .. } => {
                let mut said = format!("安排 {machine} 上的 {} 协助 {to}", self.agent(agent.as_str()));
                if let Some(until) = until {
                    said.push_str(&format!("，到 {}", until.strftime("%Y-%m-%d %H:%M")));
                }
                if let Some(daily) = daily {
                    said.push_str(&format!("，每天 约 {}", dollars(daily)));
                }
                if let Some(weekly) = weekly {
                    said.push_str(&format!("，每周 约 {}", dollars(weekly)));
                }
                if let Some(five) = five_hour {
                    said.push_str(&format!("，5 小时额度达 {five}% 时暂停"));
                }
                said
            }
            Action::AssistEnded { to, agent, .. } => format!("{} 对 {to} 的协助已到期", self.agent(agent.as_str())),
            Action::Plan { machine, agent, plan: Some(plan), .. } => {
                format!("将 {machine} 上 {} 的套餐设为 {plan:?}", self.agent(agent.as_str()))
            }
            Action::Plan { machine, agent, .. } => {
                format!("清除 {machine} 上 {} 的套餐设置", self.agent(agent.as_str()))
            }
            Action::StopActing { machine } => format!("撤销 {machine} 访问的权限"),
            Action::Relays { machine, .. } => format!("更改 {machine} 连接中枢服务器的方式"),
            Action::RelayAt { machine, addresses } if !addresses.is_empty() => {
                format!("让 {machine} 替局域网里的机器连中枢")
            }
            Action::RelayAt { machine, .. } => format!("{machine} 不再替局域网里的机器连中枢"),
            Action::Direct { machine, at } if !at.is_empty() => format!("允许直接连到 {machine}"),
            Action::Direct { machine, .. } => format!("不再允许直接连到 {machine}"),
            Action::Remove { name, then: Some(Then::Everything), .. } => format!("移除 {name} 并彻底卸载"),
            Action::Remove { name, then: Some(Then::Uninstall), .. } => format!("移除 {name} 并卸载，保留数据"),
            Action::Remove { name, .. } => format!("移除 {name}"),
            Action::UninstallLeft { name, left, .. } => format!("{name} 没卸完：{left}"),
            Action::UpdateDue { machine, version: Some(version) } => format!("{machine} 上线就更新到 {version}"),
            Action::UpdateDue { machine, .. } => format!("撤销 {machine} 上线就更新"),
            Action::Updated { machine, from, to, by } => format!("{by} 把 {machine} 从 {from} 更新到 {to}"),
            Action::Rename { machine, to } => format!("把 {machine} 改名为 {to}"),
            Action::Group { machine, group: Some(group) } => format!("把 {machine} 放进「{group}」"),
            Action::Group { machine, .. } => format!("让 {machine} 不再分组"),
            Action::RenameGroup { owner, from, to: Some(to) } => format!("把 {owner} 的「{from}」改叫「{to}」"),
            Action::RenameGroup { owner, from, .. } => format!("解散 {owner} 的「{from}」"),
            Action::Token { register, name, kind, managed, label, uses, way, .. } => {
                let named = label.clone().or_else(|| name.as_ref().map(ToString::to_string));
                let many = match uses {
                    Some(0) => "，不限台数".to_string(),
                    Some(uses) if *uses > 1 => format!("，{uses} 台"),
                    _ => String::new(),
                };
                let line = *way == Some(TokenWay::Line) || (way.is_none() && *register && !managed);
                let what = match (line, *managed, *register, kind) {
                    (true, true, _, _) => "受管 Linux 一行命令",
                    (true, false, _, _) => "Linux 一行命令",
                    (false, true, _, _) => "受管机器的入网码",
                    (false, false, true, _) => "电脑入网码",
                    (false, false, false, MemberKind::Web) => "网页入口",
                    (false, false, false, _) => "手机二维码",
                };
                format!("生成{what}{}{many}", named.map(|named| format!("「{named}」")).unwrap_or_default())
            }
            Action::RevokeToken { label, way, managed } => {
                let what = match (way, managed) {
                    (Some(TokenWay::Scan), _) => "手机二维码",
                    (Some(TokenWay::Line), _) => "Linux 一行命令",
                    (_, true) => "受管机器的入网码",
                    _ => "入网码",
                };
                format!("作废{what}{}", label.as_ref().map(|label| format!("「{label}」")).unwrap_or_default())
            }
            Action::Joined { name, managed: true, .. } => format!("{name} 作为受管机器加入"),
            Action::Joined { name, registered: true, .. } => format!("{name} 加入"),
            Action::Joined { name, .. } => format!("{name} 登录"),
            Action::Left { name, .. } => format!("{name} 离开"),
            Action::AllowActing { machine, agent, .. } => {
                format!("{machine} 上的 {} 获准访问", self.agent(agent.as_str()))
            }
            Action::MachineUpdates { machine, auto, relays } => {
                let parts: Vec<&str> = [
                    auto.map(|auto| if auto { "自动更新" } else { "不自动更新" }),
                    relays.map(|relays| if relays { "替别的机器取安装包" } else { "不替别的机器取安装包" }),
                ]
                .into_iter()
                .flatten()
                .collect();
                format!("把 {machine} 的更新设为{}", parts.join("、"))
            }
            Action::AllowSentinelHome { machine } => format!("{machine} 上的观测获准访问"),
            Action::ActingStopped { machine, account } => format!("{machine} 不再能替 {account} 访问"),
            Action::Forget { conversation } => {
                format!("删除 {} 上的对话 {}", conversation.machine, conversation.resident)
            }
            Action::Forgotten { conversation, on } => format!("{on} 上删除 {}", conversation.resident),
            Action::Dissolve { name } => format!("解散网络 {name}"),
            Action::AssetSeal { at_start: true } => "中枢每次启动先封住资产".into(),
            Action::AssetSeal { .. } => "中枢启动时不再封住资产".into(),
            Action::Settings { background_rate: Some(rate), .. } if *rate > 0 => {
                format!("后台同步限速为每秒 {} MB", megabytes(*rate))
            }
            Action::Settings { background_rate: Some(_), .. } => "后台同步不再限速".into(),
            Action::Settings { self_registration: true, .. } => "开放注册".into(),
            Action::Settings { .. } => "关闭注册".into(),
            Action::OpenAssets => "放开中枢启动时封住的资产".into(),
            Action::History { on: true } => "开启笔记".into(),
            Action::History { .. } => "关闭笔记".into(),
            Action::Updates { intake: Some(intake), .. } => format!("中枢取新版本每秒至多 {} MB", megabytes(*intake)),
            Action::Updates { channel, minimum, managed_auto: None, .. } => {
                let line =
                    if matches!(channel, fastctx_types::update::Channel::Beta) { "测试版" } else { "正式版" };
                let least = minimum.as_ref().map(|minimum| format!("，至少 {minimum}")).unwrap_or_default();
                format!("网络的更新改为{line}{least}")
            }
            Action::Updates { minimum, managed_auto: Some(auto), .. } => {
                let least = minimum
                    .as_ref()
                    .map_or_else(|| "已关闭版本提醒".to_string(), |minimum| format!("提醒低于 {minimum} 的设备更新"));
                format!("{least}，受管机器{}", if *auto { "自动更新" } else { "不自动更新" })
            }
            _ => return None,
        })
    }

    fn log_said_en(&self, action: &Action) -> Option<String> {
        Some(match action {
            Action::Share { machine, to, shared: true, .. } => format!("Shared {machine} with {to}"),
            Action::Share { machine, to, .. } => format!("Stopped sharing {machine} with {to}"),
            Action::Assist { machine, to, agent, assisting: false, .. } => {
                format!("Ended the assistance of {} on {machine} to {to}", self.agent(agent.as_str()))
            }
            Action::Assist { machine, to, agent, until, weekly, daily, five_hour, .. } => {
                let mut said = format!("Let {} on {machine} assist {to}", self.agent(agent.as_str()));
                if let Some(until) = until {
                    said.push_str(&format!(" until {}", until.strftime("%Y-%m-%d %H:%M")));
                }
                if let Some(daily) = daily {
                    said.push_str(&format!(", ≈ {} a day", dollars(daily)));
                }
                if let Some(weekly) = weekly {
                    said.push_str(&format!(", ≈ {} a week", dollars(weekly)));
                }
                if let Some(five) = five_hour {
                    said.push_str(&format!(", stopping at {five}% of the 5-hour limit"));
                }
                said
            }
            Action::AssistEnded { to, agent, .. } => {
                format!("The assistance of {} to {to} reached its end", self.agent(agent.as_str()))
            }
            Action::Plan { machine, agent, plan: Some(plan), .. } => {
                format!("Marked {} on {machine} as {plan:?}", self.agent(agent.as_str()))
            }
            Action::Plan { machine, agent, .. } => {
                format!("Cleared the plan of {} on {machine}", self.agent(agent.as_str()))
            }
            Action::StopActing { machine } => format!("Revoked {machine}'s access"),
            Action::Relays { machine, .. } => format!("Changed how {machine} reaches the hub"),
            Action::RelayAt { machine, addresses } if !addresses.is_empty() => {
                format!("Let {machine} relay for machines on its network")
            }
            Action::RelayAt { machine, .. } => format!("{machine} no longer relays for machines on its network"),
            Action::Direct { machine, at } if !at.is_empty() => format!("Allowed direct connections to {machine}"),
            Action::Direct { machine, .. } => format!("No more direct connections to {machine}"),
            Action::Remove { name, then: Some(Then::Everything), .. } => {
                format!("Removed {name} and everything Fastctx wrote there")
            }
            Action::Remove { name, then: Some(Then::Uninstall), .. } => {
                format!("Removed {name} and uninstalled Fastctx, keeping its data")
            }
            Action::Remove { name, .. } => format!("Removed {name}"),
            Action::UninstallLeft { name, left, .. } => format!("{name} did not finish uninstalling: {left}"),
            Action::UpdateDue { machine, version: Some(version) } => {
                format!("{machine} updates to {version} once it is back")
            }
            Action::UpdateDue { machine, .. } => format!("{machine} no longer updates once it is back"),
            Action::Updated { machine, from, to, by } => format!("{by} updated {machine} from {from} to {to}"),
            Action::Rename { machine, to } => format!("Renamed {machine} to {to}"),
            Action::Group { machine, group: Some(group) } => format!("Put {machine} in “{group}”"),
            Action::Group { machine, .. } => format!("Took {machine} out of its group"),
            Action::RenameGroup { owner, from, to: Some(to) } => format!("Renamed {owner}'s “{from}” to “{to}”"),
            Action::RenameGroup { owner, from, .. } => format!("Ungrouped {owner}'s “{from}”"),
            Action::Token { register, name, kind, managed, label, uses, way, .. } => {
                let named = label.clone().or_else(|| name.as_ref().map(ToString::to_string));
                let many = match uses {
                    Some(0) => ", any number".to_string(),
                    Some(uses) if *uses > 1 => format!(", {uses} devices"),
                    _ => String::new(),
                };
                let line = *way == Some(TokenWay::Line) || (way.is_none() && *register && !managed);
                let what = match (line, *managed, *register, kind) {
                    (true, true, _, _) => "a managed Linux command",
                    (true, false, _, _) => "a Linux command",
                    (false, true, _, _) => "a code for managed machines",
                    (false, false, true, _) => "a computer code",
                    (false, false, false, MemberKind::Web) => "a web entrance",
                    (false, false, false, _) => "a sign-in QR code",
                };
                format!("Made {what}{}{many}", named.map(|named| format!(" “{named}”")).unwrap_or_default())
            }
            Action::RevokeToken { label, way, managed } => {
                let what = match (way, managed) {
                    (Some(TokenWay::Scan), _) => "a sign-in QR code",
                    (Some(TokenWay::Line), _) => "a Linux command",
                    (_, true) => "a code for managed machines",
                    _ => "a code",
                };
                format!("Revoked {what}{}", label.as_ref().map(|label| format!(" “{label}”")).unwrap_or_default())
            }
            Action::Joined { name, managed: true, .. } => format!("{name} joined as a managed machine"),
            Action::Joined { name, registered: true, .. } => format!("{name} joined"),
            Action::Joined { name, .. } => format!("{name} signed in"),
            Action::Left { name, .. } => format!("{name} left"),
            Action::AllowActing { machine, agent, .. } => {
                format!("{} on {machine} was allowed access", self.agent(agent.as_str()))
            }
            Action::MachineUpdates { machine, auto, relays } => {
                let parts: Vec<&str> = [
                    auto.map(|auto| if auto { "updates by itself" } else { "does not update by itself" }),
                    relays.map(
                        |relays| if relays { "fetches packages for others" } else { "fetches no packages for others" },
                    ),
                ]
                .into_iter()
                .flatten()
                .collect();
                format!("Set {machine} so it {}", parts.join(" and "))
            }
            Action::AllowSentinelHome { machine } => format!("Watchers on {machine} were allowed access"),
            Action::ActingStopped { machine, account } => format!("{machine} no longer acts for {account}"),
            Action::Forget { conversation } => {
                format!("Deleted conversation {} on {}", conversation.resident, conversation.machine)
            }
            Action::Forgotten { conversation, on } => format!("{} deleted on {on}", conversation.resident),
            Action::Dissolve { name } => format!("Dissolved the network {name}"),
            Action::AssetSeal { at_start: true } => "The hub seals assets at every start".into(),
            Action::AssetSeal { .. } => "The hub no longer seals assets at start".into(),
            Action::Settings { background_rate: Some(rate), .. } if *rate > 0 => {
                format!("Background sync limited to {} MB a second", megabytes(*rate))
            }
            Action::Settings { background_rate: Some(_), .. } => "Background sync no longer limited".into(),
            Action::Settings { self_registration: true, .. } => "Opened sign-up".into(),
            Action::Settings { .. } => "Closed sign-up".into(),
            Action::OpenAssets => "Opened the assets the hub sealed as it started".into(),
            Action::History { on: true } => "Turned notes on".into(),
            Action::History { .. } => "Turned notes off".into(),
            Action::Updates { intake: Some(intake), .. } => {
                format!("The hub takes new releases in at {} MB a second at most", megabytes(*intake))
            }
            Action::Updates { channel, minimum, managed_auto: None, .. } => {
                let line = if matches!(channel, fastctx_types::update::Channel::Beta) { "beta" } else { "stable" };
                let least = minimum.as_ref().map(|minimum| format!(", at least {minimum}")).unwrap_or_default();
                format!("Network updates set to {line}{least}")
            }
            Action::Updates { minimum, managed_auto: Some(auto), .. } => {
                let least = minimum.as_ref().map_or_else(
                    || "Update reminder cleared".to_string(),
                    |minimum| format!("Update reminder set for devices below {minimum}"),
                );
                let managed = if *auto { "update by themselves" } else { "do not update by themselves" };
                format!("{least}. Managed machines {managed}")
            }
            _ => return None,
        })
    }
}
