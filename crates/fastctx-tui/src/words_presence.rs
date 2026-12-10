//! The words the terminal tells with while it may not be in front
//! (`presence.rs`), as the graphical interface's presence says them
//! (`gui/src/app/words.ts`, `PresenceWords`).

use fastctx_types::sharing::{Change, Notice};
use fastctx_types::uninstall::Then;

use crate::words::{Lang, Words};

impl Words {
    pub(crate) fn presence_arrived(&self, name: &str, device: bool, login: &str) -> String {
        match (self.lang, device) {
            (Lang::Zh, true) => format!("新设备 {name} 加入 {login}"),
            (Lang::Zh, false) => format!("新机器 {name} 加入 {login}"),
            (Lang::En, true) => format!("New device {name} joined {login}"),
            (Lang::En, false) => format!("New machine {name} joined {login}"),
        }
    }

    pub(crate) fn presence_arrived_managed(&self, login: &str) -> String {
        match self.lang {
            Lang::Zh => format!("有受管机器用入网码加入 {login}"),
            Lang::En => format!("Managed machines joined {login} by a code"),
        }
    }

    pub(crate) fn presence_arrived_body(&self) -> &'static str {
        self.pick("如非本人添加，请在「我」中移除", "Not added by you? Remove it under Me")
    }

    /// What someone did to a machine an account here holds.
    pub(crate) fn presence_machine(&self, notice: &Notice) -> String {
        let zh = self.lang == Lang::Zh;
        let machine = notice.machine.as_str();
        let who =
            notice.by.as_ref().map(ToString::to_string).unwrap_or_else(|| self.pick("中枢", "The hub").to_string());
        match &notice.action {
            Change::Rename { to } if zh => format!("{who} 把 {machine} 改名为 {to}"),
            Change::Rename { to } => format!("{who} renamed {machine} to {to}"),
            Change::Updated { to, .. } if zh => format!("{who} 把 {machine} 更新到 {to}"),
            Change::Updated { to, .. } => format!("{who} updated {machine} to {to}"),
            Change::Remove { then } => {
                let then = match (zh, then) {
                    (true, Some(Then::Uninstall)) => "并卸载了 Fastctx",
                    (true, Some(Then::Everything)) => "并彻底移除了 Fastctx",
                    (false, Some(Then::Uninstall)) => " and uninstalled Fastctx",
                    (false, Some(Then::Everything)) => " and removed Fastctx entirely",
                    (_, None) => "",
                };
                if zh {
                    format!("{who} 把 {machine} 移出了网络{then}")
                } else {
                    format!("{who} took {machine} off the network{then}")
                }
            }
            Change::Share { to, shared: false } if *to == notice.account => match (&notice.by, zh) {
                (Some(by), true) => format!("{by} 已收回 {machine} 的共享"),
                (Some(by), false) => format!("{by} took back {machine}'s share with you"),
                (None, true) => format!("{machine} 运行中枢，已不再共享"),
                (None, false) => format!("{machine} runs the hub and is no longer shared with you"),
            },
            Change::Share { to, shared: true } if zh => format!("{who} 把 {machine} 共享给了 {to}"),
            Change::Share { to, shared: true } => format!("{who} shared {machine} with {to}"),
            Change::Share { to, .. } if zh => format!("{who} 收回了 {machine} 给 {to} 的共享"),
            Change::Share { to, .. } => format!("{who} took back {machine}'s share with {to}"),
            Change::Assist { to, agent, assisting, .. } => {
                let agent = self.agent(agent.as_str());
                match (zh, assisting) {
                    (true, true) => format!("{who} 安排 {machine} 上的 {agent} 协助 {to}"),
                    (true, false) => format!("{who} 结束了 {machine} 上的 {agent} 对 {to} 的协助"),
                    (false, true) => format!("{who} let {agent} on {machine} assist {to}"),
                    (false, false) => format!("{who} stopped {agent} on {machine} assisting {to}"),
                }
            }
        }
    }
}
